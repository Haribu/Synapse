use crate::cleaner::clean_url;
use crate::feed_parser::ParsedItem;
use chrono::{DateTime, Utc};
use rusqlite::{params, params_from_iter, Connection, OpenFlags, OptionalExtension, ToSql};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use thiserror::Error;
use uuid::Uuid;

const HYGIENE_CACHE_TTL: Duration = Duration::from_secs(600);

fn epoch_to_iso(ts: i64) -> String {
    let secs = if ts > 10_000_000_000 { ts / 1000 } else { ts };
    DateTime::<Utc>::from_timestamp(secs, 0)
        .unwrap_or_else(Utc::now)
        .to_rfc3339()
}

fn serialize_ts_iso<S>(ts: &i64, s: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    s.serialize_str(&epoch_to_iso(*ts))
}

fn serialize_opt_ts_iso<S>(ts: &Option<i64>, s: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match ts {
        Some(v) => s.serialize_some(&epoch_to_iso(*v)),
        None => s.serialize_none(),
    }
}

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Mutex poisoned")]
    LockPoisoned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedRecord {
    pub id: String,
    pub title: String,
    pub feed_url: String,
    pub site_url: Option<String>,
    pub category: String,
    pub feed_type: String,
    pub editorial_type: String,
    pub auto_full_fetch: bool,
    pub is_muted: bool,
    pub is_audit_whitelisted: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub error_count: i64,
    pub last_error: Option<String>,
    pub last_fetched_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedWithCounts {
    pub id: String,
    pub title: String,
    pub feed_url: String,
    pub site_url: Option<String>,
    pub category: String,
    pub feed_type: String,
    pub editorial_type: String,
    pub auto_full_fetch: bool,
    pub is_muted: bool,
    pub is_audit_whitelisted: bool,
    pub error_count: i64,
    pub last_error: Option<String>,
    #[serde(serialize_with = "serialize_opt_ts_iso")]
    pub last_fetched_at: Option<i64>,
    #[serde(serialize_with = "serialize_ts_iso")]
    pub created_at: i64,
    pub total_articles: i64,
    pub unread_count: i64,
    pub engaged_count: i64,
    pub last_post_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedItemDto {
    pub id: String,
    pub feed_id: Option<String>,
    pub feed_title: Option<String>,
    pub feed_category: Option<String>,
    pub feed_editorial_type: Option<String>,
    pub guid: String,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub snippet: Option<String>,
    pub full_content_html: Option<String>,
    pub full_content_markdown: Option<String>,
    pub is_full_fetched: bool,
    pub media_type: String,
    pub video_id: Option<String>,
    pub thumbnail_url: Option<String>,
    pub is_read: bool,
    pub is_starred: bool,
    pub is_work: bool,
    #[serde(serialize_with = "serialize_opt_ts_iso")]
    pub work_dispatched_at: Option<i64>,
    pub user_notes: Option<String>,
    pub tags: Option<String>,
    pub cluster_id: Option<String>,
    #[serde(serialize_with = "serialize_opt_ts_iso")]
    pub published_at: Option<i64>,
    #[serde(serialize_with = "serialize_ts_iso")]
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingListItemDto {
    pub id: String,
    pub url: String,
    pub title: String,
    pub source_feed_item_id: Option<String>,
    pub source_context: Option<String>,
    pub full_content_html: Option<String>,
    pub full_content_markdown: Option<String>,
    pub is_read: bool,
    pub is_starred: bool,
    pub is_work: bool,
    pub user_notes: Option<String>,
    pub tags: Option<String>,
    #[serde(serialize_with = "serialize_ts_iso")]
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HygieneMetrics {
    pub referrer_leaks: i64,
    pub css_snippet_leaks: i64,
    pub open_feedback_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStat {
    pub category: String,
    pub total: i64,
    pub read: i64,
    pub engaged: i64,
    pub engaged_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WrittenVsVideoStats {
    pub total_articles: i64,
    pub read_articles: i64,
    pub engaged_articles: i64,
    pub total_videos: i64,
    pub triaged_videos: i64,
    pub watched_videos: i64,
    pub watched_seconds: i64,
    pub watch_later_videos: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsResponse {
    pub total_items: i64,
    pub triaged_items: i64,
    pub engaged_items: i64,
    pub starred_items: i64,
    pub hydrated_items: i64,
    pub reading_list_total: i64,
    pub reading_list_read: i64,
    pub boards_total: i64,
    pub total_engaged_seconds: i64,
    pub total_words_read: i64,
    pub obsidian_saved: i64,
    pub category_stats: Vec<CategoryStat>,
    pub written_vs_video: WrittenVsVideoStats,
}

#[derive(Debug, Clone, Default)]
pub struct ItemFilter {
    pub feed_id: Option<String>,
    pub category: Option<String>,
    pub unread_only: bool,
    pub starred_only: bool,
    pub work_only: bool,
    pub video_only: bool,
    pub text_only: bool,
    pub q: Option<String>,
    pub limit: i64,
    pub offset: i64,
    pub summary: bool,
}

#[derive(Clone)]
pub struct SynapseDb {
    conn: Arc<Mutex<Connection>>,
    read_conn: Arc<Mutex<Connection>>,
    hygiene_cache: Arc<Mutex<Option<(Instant, i64, i64)>>>,
    db_path: Option<String>,
}

impl SynapseDb {
    pub fn open(path: &str) -> Result<Self, DbError> {
        let conn = Connection::open(path)?;
        Self::configure_and_migrate(&conn)?;
        let read_conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Self::configure_read_conn(&read_conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            read_conn: Arc::new(Mutex::new(read_conn)),
            hygiene_cache: Arc::new(Mutex::new(None)),
            db_path: Some(path.to_string()),
        })
    }

    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        Self::configure_and_migrate(&conn)?;
        let shared = Arc::new(Mutex::new(conn));
        Ok(Self {
            conn: shared.clone(),
            read_conn: shared,
            hygiene_cache: Arc::new(Mutex::new(None)),
            db_path: None,
        })
    }

    fn configure_read_conn(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute_batch(
            r#"
            PRAGMA query_only = ON;
            PRAGMA busy_timeout = 5000;
            PRAGMA temp_store = MEMORY;
            PRAGMA cache_size = -64000;
            PRAGMA mmap_size = 268435456;
            "#,
        )?;
        Ok(())
    }

    pub fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DbError> {
        self.conn.lock().map_err(|_| DbError::LockPoisoned)
    }

    fn configure_and_migrate(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;
            PRAGMA temp_store = MEMORY;
            PRAGMA cache_size = -64000;
            PRAGMA mmap_size = 268435456;
            PRAGMA wal_autocheckpoint = 1000;

            CREATE TABLE IF NOT EXISTS feeds (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                feed_url TEXT NOT NULL UNIQUE,
                site_url TEXT,
                category TEXT DEFAULT 'General',
                feed_type TEXT DEFAULT 'rss',
                editorial_type TEXT DEFAULT 'independent',
                auto_full_fetch INTEGER DEFAULT 0,
                is_muted INTEGER DEFAULT 0,
                is_audit_whitelisted INTEGER DEFAULT 0,
                icon_url TEXT,
                last_fetched_at INTEGER,
                etag TEXT,
                last_modified TEXT,
                error_count INTEGER DEFAULT 0,
                last_error TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS feeds_category_idx ON feeds(category);

            CREATE TABLE IF NOT EXISTS feed_items (
                id TEXT PRIMARY KEY,
                feed_id TEXT REFERENCES feeds(id) ON DELETE CASCADE,
                guid TEXT NOT NULL,
                title TEXT NOT NULL,
                url TEXT NOT NULL,
                author TEXT,
                snippet TEXT,
                full_content_html TEXT,
                full_content_markdown TEXT,
                is_full_fetched INTEGER DEFAULT 0,
                media_type TEXT DEFAULT 'article',
                video_id TEXT,
                thumbnail_url TEXT,
                is_read INTEGER DEFAULT 0,
                is_starred INTEGER DEFAULT 0,
                is_work INTEGER DEFAULT 0,
                work_dispatched_at INTEGER,
                is_engaged_read INTEGER DEFAULT 0,
                read_duration_seconds INTEGER DEFAULT 0,
                user_notes TEXT,
                tags TEXT,
                ai_summary TEXT,
                cluster_id TEXT,
                published_at INTEGER,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS feed_items_feed_id_idx ON feed_items(feed_id);
            CREATE INDEX IF NOT EXISTS feed_items_published_at_idx ON feed_items(published_at);
            CREATE INDEX IF NOT EXISTS feed_items_is_read_idx ON feed_items(is_read);
            CREATE INDEX IF NOT EXISTS feed_items_is_starred_idx ON feed_items(is_starred);
            CREATE INDEX IF NOT EXISTS feed_items_read_pub_idx ON feed_items(is_read, published_at DESC);
            CREATE INDEX IF NOT EXISTS feed_items_starred_pub_idx ON feed_items(is_starred, published_at DESC);
            CREATE INDEX IF NOT EXISTS feed_items_work_pub_idx ON feed_items(is_work, published_at DESC);
            CREATE INDEX IF NOT EXISTS feed_items_feed_stats_idx ON feed_items(feed_id, is_read, is_engaged_read, published_at);

            CREATE TABLE IF NOT EXISTS reading_list (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                source_feed_item_id TEXT REFERENCES feed_items(id) ON DELETE SET NULL,
                source_context TEXT,
                full_content_html TEXT,
                full_content_markdown TEXT,
                is_read INTEGER DEFAULT 0,
                is_starred INTEGER DEFAULT 0,
                is_work INTEGER DEFAULT 0,
                work_dispatched_at INTEGER,
                user_notes TEXT,
                tags TEXT,
                ai_summary TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS reading_list_created_at_idx ON reading_list(created_at);
            CREATE INDEX IF NOT EXISTS reading_list_is_read_idx ON reading_list(is_read);

            CREATE TABLE IF NOT EXISTS boards (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                description TEXT,
                color TEXT DEFAULT '#3B82F6',
                icon TEXT DEFAULT 'bookmark',
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS board_items (
                id TEXT PRIMARY KEY,
                board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
                item_type TEXT NOT NULL,
                target_id TEXT NOT NULL,
                user_notes TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS board_items_board_idx ON board_items(board_id);
            CREATE INDEX IF NOT EXISTS board_items_target_idx ON board_items(target_id);

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS reading_sessions (
                id TEXT PRIMARY KEY,
                target_type TEXT NOT NULL,
                target_id TEXT NOT NULL,
                feed_id TEXT REFERENCES feeds(id) ON DELETE CASCADE,
                duration_seconds INTEGER DEFAULT 0,
                word_count INTEGER DEFAULT 0,
                action TEXT NOT NULL,
                timestamp INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS reading_sessions_timestamp_idx ON reading_sessions(timestamp);
            CREATE INDEX IF NOT EXISTS reading_sessions_action_idx ON reading_sessions(action);
            CREATE INDEX IF NOT EXISTS reading_sessions_action_ts_idx ON reading_sessions(action, timestamp DESC);
            CREATE INDEX IF NOT EXISTS reading_sessions_feed_id_idx ON reading_sessions(feed_id);

            CREATE TABLE IF NOT EXISTS feedback (
                id TEXT PRIMARY KEY,
                category TEXT DEFAULT 'General',
                comment TEXT NOT NULL,
                article_id TEXT,
                article_title TEXT,
                current_view TEXT,
                device_info TEXT,
                status TEXT DEFAULT 'open',
                resolved_at INTEGER,
                resolution_notes TEXT,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS user_profiles (
                id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL DEFAULT 'Reader',
                bio TEXT,
                reading_speed_wpm INTEGER DEFAULT 230,
                default_category TEXT DEFAULT 'All',
                obsidian_vault_subfolder TEXT DEFAULT '01 - Inbox/Synapse',
                obsidian_save_mode TEXT DEFAULT 'markdown_with_assets',
                work_digest_name TEXT DEFAULT 'Work',
                work_digest_email TEXT,
                theme_preference TEXT DEFAULT 'system',
                summary_style TEXT DEFAULT 'concise',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS system_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                level TEXT NOT NULL,
                tag TEXT NOT NULL,
                message TEXT NOT NULL,
                details TEXT,
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            CREATE INDEX IF NOT EXISTS system_logs_created_idx ON system_logs(created_at DESC);

            CREATE TABLE IF NOT EXISTS app_migrations (
                key TEXT PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );

            DROP TRIGGER IF EXISTS feed_items_fts_ai;
            DROP TRIGGER IF EXISTS feed_items_fts_au;
            DROP TRIGGER IF EXISTS feed_items_fts_ad;

            CREATE VIRTUAL TABLE IF NOT EXISTS items_fts USING fts5(
                item_id UNINDEXED,
                title,
                snippet,
                content_markdown,
                tokenize = 'porter unicode61'
            );

            CREATE TRIGGER IF NOT EXISTS feed_items_ai AFTER INSERT ON feed_items BEGIN
                INSERT INTO items_fts(item_id, title, snippet, content_markdown)
                VALUES (new.id, coalesce(new.title, ''), coalesce(new.snippet, ''), coalesce(new.full_content_markdown, ''));
            END;

            CREATE TRIGGER IF NOT EXISTS feed_items_au AFTER UPDATE OF title, snippet, full_content_markdown ON feed_items BEGIN
                DELETE FROM items_fts WHERE item_id = old.id;
                INSERT INTO items_fts(item_id, title, snippet, content_markdown)
                VALUES (new.id, coalesce(new.title, ''), coalesce(new.snippet, ''), coalesce(new.full_content_markdown, ''));
            END;

            CREATE TRIGGER IF NOT EXISTS feed_items_ad AFTER DELETE ON feed_items BEGIN
                DELETE FROM items_fts WHERE item_id = old.id;
            END;
            "#,
        )?;
        Ok(())
    }

    pub fn health_check(&self) -> Result<HygieneMetrics, DbError> {
        let conn = self.read_conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let ok: i64 = conn.query_row("SELECT 1", [], |r| r.get(0))?;
        if ok != 1 {
            return Err(DbError::Sqlite(rusqlite::Error::InvalidQuery));
        }

        let open_feedback_count: i64 = conn.query_row(
            "SELECT count(*) FROM feedback WHERE status = 'open'",
            [],
            |r| r.get(0),
        )?;

        let cached = self
            .hygiene_cache
            .lock()
            .ok()
            .and_then(|guard| *guard)
            .filter(|(ts, _, _)| ts.elapsed() < HYGIENE_CACHE_TTL);

        let (referrer_leaks, css_snippet_leaks) = if let Some((_, rl, css)) = cached {
            (rl, css)
        } else {
            let (rl, css): (i64, i64) = conn.query_row(
                r#"
                SELECT
                    (SELECT count(*) FROM feed_items WHERE full_content_html LIKE '%> referrerpolicy=%' OR full_content_html LIKE '%referrerpolicy=">%') AS referrer_leaks,
                    (SELECT count(*) FROM feed_items WHERE snippet LIKE '%{padding%' OR snippet LIKE '%.kadence-%') AS css_snippet_leaks
                "#,
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if let Ok(mut guard) = self.hygiene_cache.lock() {
                *guard = Some((Instant::now(), rl, css));
            }
            (rl, css)
        };

        Ok(HygieneMetrics {
            referrer_leaks,
            css_snippet_leaks,
            open_feedback_count,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_feed(
        &self,
        title: &str,
        feed_url: &str,
        site_url: Option<&str>,
        category: &str,
        feed_type: &str,
        editorial_type: &str,
        auto_full_fetch: bool,
        is_muted: bool,
    ) -> Result<FeedRecord, DbError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        conn.execute(
            r#"
            INSERT INTO feeds (id, title, feed_url, site_url, category, feed_type, editorial_type, auto_full_fetch, is_muted, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            "#,
            params![
                id,
                title,
                feed_url,
                site_url,
                category,
                feed_type,
                editorial_type,
                auto_full_fetch as i64,
                is_muted as i64,
                now
            ],
        )?;
        Ok(FeedRecord {
            id,
            title: title.to_string(),
            feed_url: feed_url.to_string(),
            site_url: site_url.map(|s| s.to_string()),
            category: category.to_string(),
            feed_type: feed_type.to_string(),
            editorial_type: editorial_type.to_string(),
            auto_full_fetch,
            is_muted,
            is_audit_whitelisted: false,
            etag: None,
            last_modified: None,
            error_count: 0,
            last_error: None,
            last_fetched_at: None,
            created_at: now,
        })
    }

    pub fn find_feed_by_url(&self, url: &str) -> Result<Option<FeedRecord>, DbError> {
        let conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        conn.query_row(
            r#"
            SELECT id, title, feed_url, site_url, coalesce(category, 'General'), coalesce(feed_type, 'rss'),
                   coalesce(editorial_type, 'independent'), coalesce(auto_full_fetch, 0), coalesce(is_muted, 0),
                   coalesce(is_audit_whitelisted, 0), etag, last_modified, coalesce(error_count, 0), last_error,
                   last_fetched_at, created_at
            FROM feeds
            WHERE feed_url = ?1 OR site_url = ?1
            LIMIT 1
            "#,
            params![url],
            Self::map_feed_record,
        )
        .optional()
        .map_err(DbError::from)
    }

    pub fn get_feed_by_id(&self, feed_id: &str) -> Result<Option<FeedRecord>, DbError> {
        let conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        conn.query_row(
            r#"
            SELECT id, title, feed_url, site_url, coalesce(category, 'General'), coalesce(feed_type, 'rss'),
                   coalesce(editorial_type, 'independent'), coalesce(auto_full_fetch, 0), coalesce(is_muted, 0),
                   coalesce(is_audit_whitelisted, 0), etag, last_modified, coalesce(error_count, 0), last_error,
                   last_fetched_at, created_at
            FROM feeds
            WHERE id = ?1
            "#,
            params![feed_id],
            Self::map_feed_record,
        )
        .optional()
        .map_err(DbError::from)
    }

    pub fn get_all_feed_records(&self) -> Result<Vec<FeedRecord>, DbError> {
        let conn = self.read_conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            r#"
            SELECT id, title, feed_url, site_url, coalesce(category, 'General'), coalesce(feed_type, 'rss'),
                   coalesce(editorial_type, 'independent'), coalesce(auto_full_fetch, 0), coalesce(is_muted, 0),
                   coalesce(is_audit_whitelisted, 0), etag, last_modified, coalesce(error_count, 0), last_error,
                   last_fetched_at, created_at
            FROM feeds
            ORDER BY created_at DESC
            "#,
        )?;
        let rows = stmt
            .query_map([], Self::map_feed_record)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn map_feed_record(r: &rusqlite::Row<'_>) -> Result<FeedRecord, rusqlite::Error> {
        Ok(FeedRecord {
            id: r.get(0)?,
            title: r.get(1)?,
            feed_url: r.get(2)?,
            site_url: r.get(3)?,
            category: r.get(4)?,
            feed_type: r.get(5)?,
            editorial_type: r.get(6)?,
            auto_full_fetch: r.get::<_, i64>(7)? != 0,
            is_muted: r.get::<_, i64>(8)? != 0,
            is_audit_whitelisted: r.get::<_, i64>(9)? != 0,
            etag: r.get(10)?,
            last_modified: r.get(11)?,
            error_count: r.get(12)?,
            last_error: r.get(13)?,
            last_fetched_at: r.get(14)?,
            created_at: r.get(15)?,
        })
    }

    pub fn list_feeds(&self) -> Result<Vec<FeedWithCounts>, DbError> {
        let conn = self.read_conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let mut stmt = conn.prepare(
            r#"
            SELECT
                f.id, f.title, f.feed_url, f.site_url, coalesce(f.category, 'General'),
                coalesce(f.feed_type, 'rss'), coalesce(f.editorial_type, 'independent'),
                coalesce(f.auto_full_fetch, 0), coalesce(f.is_muted, 0), coalesce(f.is_audit_whitelisted, 0),
                coalesce(f.error_count, 0), f.last_error, f.last_fetched_at, f.created_at,
                count(i.id) AS total_articles,
                count(case when i.id is not null and i.is_read = 0 then 1 else null end) AS unread_count,
                count(case when i.is_engaged_read = 1 then 1 else null end) AS engaged_count,
                max(i.published_at) AS last_post_at
            FROM feeds f
            LEFT JOIN feed_items i ON f.id = i.feed_id
            GROUP BY f.id
            ORDER BY f.created_at DESC
            "#,
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(FeedWithCounts {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    feed_url: r.get(2)?,
                    site_url: r.get(3)?,
                    category: r.get(4)?,
                    feed_type: r.get(5)?,
                    editorial_type: r.get(6)?,
                    auto_full_fetch: r.get::<_, i64>(7)? != 0,
                    is_muted: r.get::<_, i64>(8)? != 0,
                    is_audit_whitelisted: r.get::<_, i64>(9)? != 0,
                    error_count: r.get(10)?,
                    last_error: r.get(11)?,
                    last_fetched_at: r.get(12)?,
                    created_at: r.get(13)?,
                    total_articles: r.get(14)?,
                    unread_count: r.get(15)?,
                    engaged_count: r.get(16)?,
                    last_post_at: r.get(17)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn update_feed_sync_state(
        &self,
        feed_id: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        last_error: Option<&str>,
        increment_error: bool,
    ) -> Result<(), DbError> {
        let now = Utc::now().timestamp();
        let conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        if increment_error {
            conn.execute(
                r#"
                UPDATE feeds
                SET last_fetched_at = ?1,
                    error_count = coalesce(error_count, 0) + 1,
                    last_error = ?2
                WHERE id = ?3
                "#,
                params![now, last_error, feed_id],
            )?;
        } else {
            conn.execute(
                r#"
                UPDATE feeds
                SET last_fetched_at = ?1,
                    etag = coalesce(?2, etag),
                    last_modified = coalesce(?3, last_modified),
                    error_count = 0,
                    last_error = ?4
                WHERE id = ?5
                "#,
                params![now, etag, last_modified, last_error, feed_id],
            )?;
        }
        Ok(())
    }

    /// Inserts parsed feed items, skipping existing `(feed_id, guid)` or cleaned `url` duplicates.
    /// Returns the count of newly inserted items.
    pub fn ingest_parsed_items(
        &self,
        feed_id: &str,
        items: &[ParsedItem],
        hydrated_html_md: Option<&HashMap<String, (String, String)>>,
    ) -> Result<usize, DbError> {
        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let auto_full_fetch: bool = conn
            .query_row(
                "SELECT auto_full_fetch FROM feeds WHERE id = ?1",
                params![feed_id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0)
            != 0;
        let tx = conn.transaction()?;
        let now = Utc::now().timestamp();
        let mut inserted = 0;

        for item in items {
            if crate::cleaner::is_non_english_title(&item.title) {
                continue;
            }
            let cleaned = clean_url(&item.url);
            let exists: Option<String> = tx
                .query_row(
                    "SELECT id FROM feed_items WHERE (feed_id = ?1 AND guid = ?2) OR url = ?3 LIMIT 1",
                    params![feed_id, item.guid, cleaned],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_some() {
                continue;
            }

            let id = Uuid::new_v4().to_string();
            let (full_html, full_md, is_full) = if let Some((h, m)) =
                hydrated_html_md.and_then(|map| map.get(&item.guid))
            {
                (Some(h.clone()), Some(m.clone()), 1_i64)
            } else if let Some(ref raw_content) = item.content {
                let cleaned_html = crate::cleaner::clean_article_html(raw_content);
                let cleaned_md = crate::extractor::html_to_gfm_markdown(&cleaned_html);
                let lower_md = cleaned_md.to_ascii_lowercase();
                let looks_truncated = cleaned_md.chars().count() < 1200
                    || lower_md.contains("appeared first on")
                    || lower_md.contains("continue reading")
                    || lower_md.contains("read the full")
                    || lower_md.ends_with("[...]")
                    || lower_md.ends_with("[…]");
                let mark_full = if !auto_full_fetch && !looks_truncated {
                    1_i64
                } else {
                    0_i64
                };
                let md_opt = if cleaned_md.trim().is_empty() {
                    None
                } else {
                    Some(cleaned_md)
                };
                (Some(cleaned_html), md_opt, mark_full)
            } else {
                (None, None, 0_i64)
            };

            tx.execute(
                r#"
                INSERT INTO feed_items (
                    id, feed_id, guid, title, url, author, snippet,
                    full_content_html, full_content_markdown, is_full_fetched,
                    media_type, video_id, thumbnail_url, published_at, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                "#,
                params![
                    id,
                    feed_id,
                    item.guid,
                    item.title,
                    cleaned,
                    item.author,
                    item.snippet,
                    full_html,
                    full_md,
                    is_full,
                    item.media_type,
                    item.video_id,
                    item.thumbnail_url,
                    item.published_at.unwrap_or(now),
                    now
                ],
            )?;
            inserted += 1;
        }

        tx.commit()?;
        Ok(inserted)
    }

    /// Purges unstarred, non-work feed items whose titles are predominantly non-Latin script.
    pub fn purge_non_english_items(&self) -> Result<usize, DbError> {
        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let ids: Vec<String> = {
            let mut stmt = conn.prepare(
                "SELECT id, title FROM feed_items WHERE coalesce(is_starred, 0) = 0 AND coalesce(is_work, 0) = 0",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })?;
            rows.filter_map(Result::ok)
                .filter(|(_, title)| {
                    title
                        .as_deref()
                        .map(crate::cleaner::is_non_english_title)
                        .unwrap_or(false)
                })
                .map(|(id, _)| id)
                .collect()
        };
        if ids.is_empty() {
            return Ok(0);
        }
        let tx = conn.transaction()?;
        let mut deleted = 0;
        for id in &ids {
            deleted += tx.execute("DELETE FROM feed_items WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(deleted)
    }

    /// One-time idempotent migration: enables `auto_full_fetch = 1` on existing non-YouTube RSS feeds
    /// so full-article extraction runs by default while preserving any subsequent user opt-outs.
    pub fn enable_auto_full_fetch_for_rss_feeds(&self) -> Result<usize, DbError> {
        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let already_done: Option<String> = conn
            .query_row(
                "SELECT key FROM app_migrations WHERE key = 'auto_full_fetch_rss_default_v1'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if already_done.is_some() {
            return Ok(0);
        }
        let tx = conn.transaction()?;
        let updated = tx.execute(
            "UPDATE feeds SET auto_full_fetch = 1 WHERE coalesce(feed_type, 'rss') != 'youtube' AND coalesce(auto_full_fetch, 0) = 0",
            [],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO app_migrations (key, applied_at) VALUES ('auto_full_fetch_rss_default_v1', ?1)",
            params![Utc::now().timestamp()],
        )?;
        tx.commit()?;
        Ok(updated)
    }

    /// Quotes every whitespace token as `"token"*` so FTS5 operators (`OR`, `AND`, `NOT`, `-`, `:`)
    /// never trigger SQLite FTS5 syntax errors.
    pub fn build_safe_fts5_query(raw_q: &str) -> Option<String> {
        let terms: Vec<String> = raw_q
            .chars()
            .map(|c| {
                if c == '"' || c == '*' || c == '\'' || c.is_control() {
                    ' '
                } else {
                    c
                }
            })
            .collect::<String>()
            .split_whitespace()
            .filter(|t| !t.is_empty())
            .map(|t| format!("\"{t}\"*"))
            .collect();

        if terms.is_empty() {
            None
        } else {
            Some(terms.join(" "))
        }
    }

    pub fn query_items(&self, filter: &ItemFilter) -> Result<Vec<FeedItemDto>, DbError> {
        let limit = if filter.limit <= 0 { 50 } else { filter.limit.min(500) };
        let offset = filter.offset.max(0);
        let conn = self.read_conn.lock().map_err(|_| DbError::LockPoisoned)?;

        let content_cols = if filter.summary {
            "i.full_content_html, NULL"
        } else {
            "i.full_content_html, i.full_content_markdown"
        };
        let mut sql = format!(
            r#"
            SELECT
                i.id, i.feed_id, f.title, f.category, f.editorial_type,
                i.guid, i.title, i.url, i.author, i.snippet,
                {content_cols}, coalesce(i.is_full_fetched, 0),
                coalesce(i.media_type, 'article'), i.video_id, i.thumbnail_url,
                coalesce(i.is_read, 0), coalesce(i.is_starred, 0), coalesce(i.is_work, 0),
                i.work_dispatched_at, i.user_notes, i.tags, i.cluster_id, i.published_at, i.created_at
            FROM feed_items i
            LEFT JOIN feeds f ON i.feed_id = f.id
            WHERE NOT (
                (lower(i.url) LIKE '%youtube.com%' OR lower(i.url) LIKE '%youtu.be%')
                AND (lower(i.url) LIKE '%/shorts/%' OR lower(i.title) LIKE '%#shorts%' OR lower(i.title) LIKE '%#ytshorts%')
            )
            "#
        );

        let mut bind_vals: Vec<Box<dyn ToSql>> = Vec::new();

        if let Some(ref raw_q) = filter.q {
            if !raw_q.trim().is_empty() {
                let Some(fts_match) = Self::build_safe_fts5_query(raw_q) else {
                    return Ok(Vec::new());
                };
                sql.push_str(" AND i.id IN (SELECT item_id FROM items_fts WHERE items_fts MATCH ?) ");
                bind_vals.push(Box::new(fts_match));
            }
        }
        if let Some(ref fid) = filter.feed_id {
            sql.push_str(" AND i.feed_id = ? ");
            bind_vals.push(Box::new(fid.clone()));
        }
        if let Some(ref cat) = filter.category {
            sql.push_str(" AND f.category = ? ");
            bind_vals.push(Box::new(cat.clone()));
        }
        if filter.unread_only {
            sql.push_str(" AND i.is_read = 0 ");
        }
        if filter.starred_only {
            sql.push_str(" AND i.is_starred = 1 ");
        }
        if filter.work_only {
            sql.push_str(" AND i.is_work = 1 ");
        }
        if filter.video_only {
            sql.push_str(" AND (i.media_type = 'video' OR i.video_id IS NOT NULL OR lower(i.url) LIKE '%youtube.com%' OR lower(i.url) LIKE '%youtu.be%') ");
        }
        if filter.text_only {
            sql.push_str(" AND (coalesce(i.media_type, 'article') != 'video' AND i.video_id IS NULL AND lower(i.url) NOT LIKE '%youtube.com%' AND lower(i.url) NOT LIKE '%youtu.be%') ");
        }

        let merge_rl_work = filter.work_only && filter.q.as_deref().map(str::trim).unwrap_or("").is_empty();
        let merge_rl_starred = filter.starred_only
            && !filter.video_only
            && filter.feed_id.is_none()
            && filter.category.is_none()
            && filter.q.as_deref().map(str::trim).unwrap_or("").is_empty();

        if merge_rl_work || merge_rl_starred {
            sql.push_str(" ORDER BY i.published_at DESC ");
        } else {
            sql.push_str(" ORDER BY i.published_at DESC LIMIT ? OFFSET ? ");
            bind_vals.push(Box::new(limit));
            bind_vals.push(Box::new(offset));
        }

        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt
            .query_map(params_from_iter(bind_vals.iter().map(|b| b.as_ref())), |r| {
                Ok(FeedItemDto {
                    id: r.get(0)?,
                    feed_id: r.get(1)?,
                    feed_title: r.get(2)?,
                    feed_category: r.get(3)?,
                    feed_editorial_type: r.get(4)?,
                    guid: r.get(5)?,
                    title: r.get(6)?,
                    url: r.get(7)?,
                    author: r.get(8)?,
                    snippet: r.get(9)?,
                    full_content_html: r.get(10)?,
                    full_content_markdown: r.get(11)?,
                    is_full_fetched: r.get::<_, i64>(12)? != 0,
                    media_type: r.get(13)?,
                    video_id: r.get(14)?,
                    thumbnail_url: r.get(15)?,
                    is_read: r.get::<_, i64>(16)? != 0,
                    is_starred: r.get::<_, i64>(17)? != 0,
                    is_work: r.get::<_, i64>(18)? != 0,
                    work_dispatched_at: r.get(19)?,
                    user_notes: r.get(20)?,
                    tags: r.get(21)?,
                    cluster_id: r.get(22)?,
                    published_at: r.get(23)?,
                    created_at: r.get(24)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        if merge_rl_work || merge_rl_starred {
            let seen_urls: HashSet<String> = rows.iter().map(|it| it.url.clone()).collect();
            let rl_content_cols = if filter.summary {
                "full_content_html, NULL"
            } else {
                "full_content_html, full_content_markdown"
            };
            let rl_where = if merge_rl_work {
                "coalesce(is_work, 0) = 1"
            } else {
                "coalesce(is_starred, 0) = 1"
            };
            let rl_sql = format!(
                r#"
                SELECT id, url, title, source_context, ai_summary,
                       {rl_content_cols},
                       coalesce(is_read, 0), coalesce(is_starred, 0), coalesce(is_work, 0),
                       work_dispatched_at, user_notes, tags, created_at
                FROM reading_list
                WHERE {rl_where}
                ORDER BY created_at DESC
                "#
            );
            let mut rl_stmt = conn.prepare(&rl_sql)?;
            let rl_rows = rl_stmt
                .query_map([], |r| {
                    let source_ctx: Option<String> = r.get(3)?;
                    let feed_title = if merge_rl_work {
                        match source_ctx.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                            Some(s) => format!("Research: {s}"),
                            None => "Research Inbox".to_string(),
                        }
                    } else {
                        match source_ctx.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                            Some(s) => format!("Imported: {s}"),
                            None => "Read Later".to_string(),
                        }
                    };
                    let created_at: i64 = r.get(13)?;
                    Ok(FeedItemDto {
                        id: r.get(0)?,
                        feed_id: None,
                        feed_title: Some(feed_title),
                        feed_category: Some(if merge_rl_work { "Research" } else { "Read Later" }.to_string()),
                        feed_editorial_type: Some("independent".to_string()),
                        guid: r.get(1)?,
                        title: r.get(2)?,
                        url: r.get(1)?,
                        author: source_ctx,
                        snippet: r.get(4)?,
                        full_content_html: r.get(5)?,
                        full_content_markdown: r.get(6)?,
                        is_full_fetched: true,
                        media_type: "article".to_string(),
                        video_id: None,
                        thumbnail_url: None,
                        is_read: r.get::<_, i64>(7)? != 0,
                        is_starred: r.get::<_, i64>(8)? != 0,
                        is_work: r.get::<_, i64>(9)? != 0,
                        work_dispatched_at: r.get(10)?,
                        user_notes: r.get(11)?,
                        tags: r.get(12)?,
                        cluster_id: None,
                        published_at: Some(created_at),
                        created_at,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;

            for rl in rl_rows {
                if merge_rl_work || !seen_urls.contains(&rl.url) {
                    rows.push(rl);
                }
            }
            rows.sort_by_key(|it| {
                let ts = it.published_at.unwrap_or(it.created_at);
                let secs = if ts > 10_000_000_000 { ts / 1000 } else { ts };
                std::cmp::Reverse(secs)
            });
            let start = (offset as usize).min(rows.len());
            let end = (start + limit as usize).min(rows.len());
            rows = rows[start..end].to_vec();
        }

        Ok(rows)
    }

    /// Fetches a single item (with full HTML/Markdown body) by ID from `feed_items`,
    /// falling back to `reading_list`. Used for fast lazy-loading when opening an article.
    pub fn get_item_by_id(&self, id: &str) -> Result<Option<FeedItemDto>, DbError> {
        let conn = self.read_conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let fi = conn
            .query_row(
                r#"
                SELECT
                    i.id, i.feed_id, f.title, f.category, f.editorial_type,
                    i.guid, i.title, i.url, i.author, i.snippet,
                    i.full_content_html, i.full_content_markdown, coalesce(i.is_full_fetched, 0),
                    coalesce(i.media_type, 'article'), i.video_id, i.thumbnail_url,
                    coalesce(i.is_read, 0), coalesce(i.is_starred, 0), coalesce(i.is_work, 0),
                    i.work_dispatched_at, i.user_notes, i.tags, i.cluster_id, i.published_at, i.created_at
                FROM feed_items i
                LEFT JOIN feeds f ON i.feed_id = f.id
                WHERE i.id = ?1
                "#,
                params![id],
                |r| {
                    Ok(FeedItemDto {
                        id: r.get(0)?,
                        feed_id: r.get(1)?,
                        feed_title: r.get(2)?,
                        feed_category: r.get(3)?,
                        feed_editorial_type: r.get(4)?,
                        guid: r.get(5)?,
                        title: r.get(6)?,
                        url: r.get(7)?,
                        author: r.get(8)?,
                        snippet: r.get(9)?,
                        full_content_html: r.get(10)?,
                        full_content_markdown: r.get(11)?,
                        is_full_fetched: r.get::<_, i64>(12)? != 0,
                        media_type: r.get(13)?,
                        video_id: r.get(14)?,
                        thumbnail_url: r.get(15)?,
                        is_read: r.get::<_, i64>(16)? != 0,
                        is_starred: r.get::<_, i64>(17)? != 0,
                        is_work: r.get::<_, i64>(18)? != 0,
                        work_dispatched_at: r.get(19)?,
                        user_notes: r.get(20)?,
                        tags: r.get(21)?,
                        cluster_id: r.get(22)?,
                        published_at: r.get(23)?,
                        created_at: r.get(24)?,
                    })
                },
            )
            .optional()?;
        if fi.is_some() {
            return Ok(fi);
        }

        let rl = conn
            .query_row(
                r#"
                SELECT id, url, title, source_context, ai_summary,
                       full_content_html, full_content_markdown,
                       coalesce(is_read, 0), coalesce(is_starred, 0), coalesce(is_work, 0),
                       work_dispatched_at, user_notes, tags, created_at
                FROM reading_list
                WHERE id = ?1
                "#,
                params![id],
                |r| {
                    let source_ctx: Option<String> = r.get(3)?;
                    let feed_title = match source_ctx.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        Some(s) => format!("Newsletter: {s}"),
                        None => "Deep Research".to_string(),
                    };
                    let created_at: i64 = r.get(13)?;
                    Ok(FeedItemDto {
                        id: r.get(0)?,
                        feed_id: None,
                        feed_title: Some(feed_title),
                        feed_category: Some("Research".to_string()),
                        feed_editorial_type: Some("independent".to_string()),
                        guid: r.get(1)?,
                        title: r.get(2)?,
                        url: r.get(1)?,
                        author: source_ctx,
                        snippet: r.get(4)?,
                        full_content_html: r.get(5)?,
                        full_content_markdown: r.get(6)?,
                        is_full_fetched: true,
                        media_type: "article".to_string(),
                        video_id: None,
                        thumbnail_url: None,
                        is_read: r.get::<_, i64>(7)? != 0,
                        is_starred: r.get::<_, i64>(8)? != 0,
                        is_work: r.get::<_, i64>(9)? != 0,
                        work_dispatched_at: r.get(10)?,
                        user_notes: r.get(11)?,
                        tags: r.get(12)?,
                        cluster_id: None,
                        published_at: Some(created_at),
                        created_at,
                    })
                },
            )
            .optional()?;
        Ok(rl)
    }

    /// Updates `is_read`, `is_starred`, and/or `is_work` on `feed_items`, AND atomically synchronizes
    /// `is_starred` across `reading_list` by ID, cleaned URL, and title (Synapse v1.4.10 ISC-3 invariant).
    pub fn update_item_flags(
        &self,
        id: &str,
        is_read: Option<bool>,
        is_starred: Option<bool>,
        is_work: Option<bool>,
    ) -> Result<bool, DbError> {
        let updated = self.update_items_batch(
            &[id.to_string()],
            is_read,
            is_starred,
            is_work,
            None,
            None,
            None,
        )?;
        Ok(updated > 0)
    }

    /// Batch-updates `feed_items` and `reading_list` for one or more item IDs, matching Next.js
    /// `PATCH /api/items` parity (`ids` or `id`, `isRead`, `isStarred`, `isWork`, `workDispatchedAt`,
    /// `userNotes`, `tags`) plus cross-table `is_starred` synchronization by URL and title.
    #[allow(clippy::too_many_arguments)]
    pub fn update_items_batch(
        &self,
        ids: &[String],
        is_read: Option<bool>,
        is_starred: Option<bool>,
        is_work: Option<bool>,
        work_dispatched_at: Option<Option<i64>>,
        user_notes: Option<&str>,
        tags: Option<&str>,
    ) -> Result<usize, DbError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let mut touched_total = 0usize;
        let mut matched_urls: HashSet<String> = HashSet::new();
        let mut matched_titles: HashSet<String> = HashSet::new();

        for id in ids {
            let fi_target: Option<(String, String)> = tx
                .query_row(
                    "SELECT url, title FROM feed_items WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            if let Some((raw_url, title)) = fi_target {
                touched_total += 1;
                matched_urls.insert(raw_url.clone());
                matched_urls.insert(clean_url(&raw_url));
                if !title.trim().is_empty() {
                    matched_titles.insert(title.trim().to_string());
                }

                if let Some(read) = is_read {
                    tx.execute(
                        "UPDATE feed_items SET is_read = ?1 WHERE id = ?2",
                        params![read as i64, id],
                    )?;
                }
                if let Some(work) = is_work {
                    if work {
                        let dispatched = Utc::now().timestamp();
                        tx.execute(
                            "UPDATE feed_items SET is_work = 1, work_dispatched_at = coalesce(work_dispatched_at, ?1) WHERE id = ?2",
                            params![dispatched, id],
                        )?;
                    } else {
                        tx.execute(
                            "UPDATE feed_items SET is_work = 0, work_dispatched_at = NULL WHERE id = ?1",
                            params![id],
                        )?;
                    }
                }
                if let Some(explicit_dispatched) = work_dispatched_at {
                    tx.execute(
                        "UPDATE feed_items SET work_dispatched_at = ?1 WHERE id = ?2",
                        params![explicit_dispatched, id],
                    )?;
                }
                if let Some(notes) = user_notes {
                    tx.execute(
                        "UPDATE feed_items SET user_notes = ?1 WHERE id = ?2",
                        params![notes, id],
                    )?;
                }
                if let Some(tag_str) = tags {
                    tx.execute(
                        "UPDATE feed_items SET tags = ?1 WHERE id = ?2",
                        params![tag_str, id],
                    )?;
                }
                if let Some(starred) = is_starred {
                    tx.execute(
                        "UPDATE feed_items SET is_starred = ?1 WHERE id = ?2",
                        params![starred as i64, id],
                    )?;
                }
            }

            let rl_target: Option<(String, String)> = tx
                .query_row(
                    "SELECT url, title FROM reading_list WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            if let Some((raw_url, title)) = rl_target {
                touched_total += 1;
                matched_urls.insert(raw_url.clone());
                matched_urls.insert(clean_url(&raw_url));
                if !title.trim().is_empty() {
                    matched_titles.insert(title.trim().to_string());
                }

                if let Some(read) = is_read {
                    tx.execute(
                        "UPDATE reading_list SET is_read = ?1 WHERE id = ?2",
                        params![read as i64, id],
                    )?;
                }
                if let Some(work) = is_work {
                    if work {
                        tx.execute(
                            "UPDATE reading_list SET is_work = 1 WHERE id = ?1",
                            params![id],
                        )?;
                    } else {
                        tx.execute(
                            "UPDATE reading_list SET is_work = 0, work_dispatched_at = NULL WHERE id = ?1",
                            params![id],
                        )?;
                    }
                }
                if let Some(explicit_dispatched) = work_dispatched_at {
                    tx.execute(
                        "UPDATE reading_list SET work_dispatched_at = ?1 WHERE id = ?2",
                        params![explicit_dispatched, id],
                    )?;
                }
                if let Some(notes) = user_notes {
                    tx.execute(
                        "UPDATE reading_list SET user_notes = ?1 WHERE id = ?2",
                        params![notes, id],
                    )?;
                }
                if let Some(tag_str) = tags {
                    tx.execute(
                        "UPDATE reading_list SET tags = ?1 WHERE id = ?2",
                        params![tag_str, id],
                    )?;
                }
                if let Some(starred) = is_starred {
                    if !starred {
                        let deleted = tx.execute(
                            "DELETE FROM reading_list WHERE id = ?1 AND coalesce(is_starred, 0) = 1 AND coalesce(is_work, 0) = 0 AND coalesce(source_context, '') LIKE 'Imported:%'",
                            params![id],
                        )?;
                        if deleted == 0 {
                            tx.execute(
                                "UPDATE reading_list SET is_starred = 0 WHERE id = ?1",
                                params![id],
                            )?;
                        }
                    } else {
                        tx.execute(
                            "UPDATE reading_list SET is_starred = 1 WHERE id = ?1",
                            params![id],
                        )?;
                    }
                }
            }
        }

        if let Some(starred) = is_starred {
            let flag = starred as i64;
            for url in &matched_urls {
                tx.execute(
                    "UPDATE feed_items SET is_starred = ?1 WHERE url = ?2",
                    params![flag, url],
                )?;
                tx.execute(
                    "UPDATE reading_list SET is_starred = ?1 WHERE url = ?2",
                    params![flag, url],
                )?;
            }
            for title in &matched_titles {
                tx.execute(
                    "UPDATE feed_items SET is_starred = ?1 WHERE title = ?2",
                    params![flag, title],
                )?;
                tx.execute(
                    "UPDATE reading_list SET is_starred = ?1 WHERE title = ?2",
                    params![flag, title],
                )?;
            }
            for id in ids {
                tx.execute(
                    "UPDATE reading_list SET is_starred = ?1 WHERE source_feed_item_id = ?2",
                    params![flag, id],
                )?;
            }
        }

        tx.commit()?;
        Ok(touched_total)
    }

    pub fn record_reading_session(
        &self,
        target_type: &str,
        target_id: &str,
        feed_id: Option<&str>,
        duration_seconds: i64,
        word_count: i64,
        action: &str,
    ) -> Result<(), DbError> {
        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();

        tx.execute(
            r#"
            INSERT INTO reading_sessions (id, target_type, target_id, feed_id, duration_seconds, word_count, action, timestamp)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
            params![id, target_type, target_id, feed_id, duration_seconds, word_count, action, now],
        )?;

        let is_engaged = action == "read" || duration_seconds >= 30;
        if target_type == "feed_item" {
            if is_engaged {
                tx.execute(
                    "UPDATE feed_items SET is_engaged_read = 1, read_duration_seconds = coalesce(read_duration_seconds, 0) + ?1 WHERE id = ?2",
                    params![duration_seconds, target_id],
                )?;
            } else {
                tx.execute(
                    "UPDATE feed_items SET read_duration_seconds = coalesce(read_duration_seconds, 0) + ?1 WHERE id = ?2",
                    params![duration_seconds, target_id],
                )?;
            }
        } else if target_type == "reading_list" && is_engaged {
            tx.execute(
                "UPDATE reading_list SET is_read = 1 WHERE id = ?1",
                params![target_id],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    pub fn list_reading_list(&self) -> Result<Vec<ReadingListItemDto>, DbError> {
        self.list_reading_list_with_mode(false)
    }

    pub fn list_reading_list_with_mode(&self, summary: bool) -> Result<Vec<ReadingListItemDto>, DbError> {
        if summary {
            let conn = self.read_conn.lock().map_err(|_| DbError::LockPoisoned)?;
            let mut stmt = conn.prepare(
                r#"
                SELECT id, url, title, source_feed_item_id, source_context,
                       full_content_html, NULL,
                       coalesce(is_read, 0), coalesce(is_starred, 0), coalesce(is_work, 0),
                       user_notes, tags, created_at
                FROM reading_list
                WHERE coalesce(is_starred, 0) = 0
                ORDER BY created_at DESC
                "#,
            )?;
            let mapped = stmt
                .query_map([], |r| {
                    Ok(ReadingListItemDto {
                        id: r.get(0)?,
                        url: r.get(1)?,
                        title: r.get(2)?,
                        source_feed_item_id: r.get(3)?,
                        source_context: r.get(4)?,
                        full_content_html: r.get(5)?,
                        full_content_markdown: r.get(6)?,
                        is_read: r.get::<_, i64>(7)? != 0,
                        is_starred: r.get::<_, i64>(8)? != 0,
                        is_work: r.get::<_, i64>(9)? != 0,
                        user_notes: r.get(10)?,
                        tags: r.get(11)?,
                        created_at: r.get(12)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(mapped);
        }

        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let tx = conn.transaction()?;

        // Self-heal missing reading_list content from matching source_feed_item_id
        tx.execute(
            r#"
            UPDATE reading_list
            SET full_content_html = coalesce(
                    (SELECT full_content_html FROM feed_items fi WHERE fi.id = reading_list.source_feed_item_id AND fi.url = reading_list.url),
                    reading_list.full_content_html
                ),
                full_content_markdown = coalesce(
                    (SELECT full_content_markdown FROM feed_items fi WHERE fi.id = reading_list.source_feed_item_id AND fi.url = reading_list.url),
                    reading_list.full_content_markdown
                )
            WHERE (full_content_html IS NULL OR length(full_content_html) < 50)
              AND source_feed_item_id IS NOT NULL
            "#,
            [],
        )?;

        let items = {
            let mut stmt = tx.prepare(
                r#"
                SELECT id, url, title, source_feed_item_id, source_context,
                       full_content_html, full_content_markdown,
                       coalesce(is_read, 0), coalesce(is_starred, 0), coalesce(is_work, 0),
                       user_notes, tags, created_at
                FROM reading_list
                WHERE coalesce(is_starred, 0) = 0
                ORDER BY created_at DESC
                "#,
            )?;
            let mapped = stmt
                .query_map([], |r| {
                    Ok(ReadingListItemDto {
                        id: r.get(0)?,
                        url: r.get(1)?,
                        title: r.get(2)?,
                        source_feed_item_id: r.get(3)?,
                        source_context: r.get(4)?,
                        full_content_html: r.get(5)?,
                        full_content_markdown: r.get(6)?,
                        is_read: r.get::<_, i64>(7)? != 0,
                        is_starred: r.get::<_, i64>(8)? != 0,
                        is_work: r.get::<_, i64>(9)? != 0,
                        user_notes: r.get(10)?,
                        tags: r.get(11)?,
                        created_at: r.get(12)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            mapped
        };

        tx.commit()?;
        Ok(items)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_reading_list_item(
        &self,
        url: &str,
        title: &str,
        source_feed_item_id: Option<&str>,
        source_context: Option<&str>,
        full_content_html: Option<&str>,
        full_content_markdown: Option<&str>,
        is_work: bool,
    ) -> Result<(ReadingListItemDto, bool), DbError> {
        let cleaned = clean_url(url);
        let now = Utc::now().timestamp();
        let conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;

        let existing_id: Option<String> = conn
            .query_row(
                "SELECT id FROM reading_list WHERE url = ?1",
                params![cleaned],
                |r| r.get(0),
            )
            .optional()?;

        let (id, existed) = if let Some(eid) = existing_id {
            conn.execute(
                r#"
                UPDATE reading_list
                SET title = coalesce(?1, title),
                    full_content_html = coalesce(?2, full_content_html),
                    full_content_markdown = coalesce(?3, full_content_markdown),
                    is_work = ?4
                WHERE id = ?5
                "#,
                params![
                    if title.is_empty() { None } else { Some(title) },
                    full_content_html,
                    full_content_markdown,
                    is_work as i64,
                    eid
                ],
            )?;
            (eid, true)
        } else {
            let new_id = Uuid::new_v4().to_string();
            conn.execute(
                r#"
                INSERT INTO reading_list (
                    id, url, title, source_feed_item_id, source_context,
                    full_content_html, full_content_markdown, is_work, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                "#,
                params![
                    new_id,
                    cleaned,
                    title,
                    source_feed_item_id,
                    source_context,
                    full_content_html,
                    full_content_markdown,
                    is_work as i64,
                    now
                ],
            )?;
            (new_id, false)
        };

        let dto = conn.query_row(
            r#"
            SELECT id, url, title, source_feed_item_id, source_context,
                   full_content_html, full_content_markdown,
                   coalesce(is_read, 0), coalesce(is_starred, 0), coalesce(is_work, 0),
                   user_notes, tags, created_at
            FROM reading_list WHERE id = ?1
            "#,
            params![id],
            |r| {
                Ok(ReadingListItemDto {
                    id: r.get(0)?,
                    url: r.get(1)?,
                    title: r.get(2)?,
                    source_feed_item_id: r.get(3)?,
                    source_context: r.get(4)?,
                    full_content_html: r.get(5)?,
                    full_content_markdown: r.get(6)?,
                    is_read: r.get::<_, i64>(7)? != 0,
                    is_starred: r.get::<_, i64>(8)? != 0,
                    is_work: r.get::<_, i64>(9)? != 0,
                    user_notes: r.get(10)?,
                    tags: r.get(11)?,
                    created_at: r.get(12)?,
                })
            },
        )?;

        Ok((dto, existed))
    }

    pub fn update_reading_list_flags(
        &self,
        id: &str,
        is_read: Option<bool>,
        is_starred: Option<bool>,
        is_work: Option<bool>,
    ) -> Result<bool, DbError> {
        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let row: Option<(String, String, Option<String>)> = tx
            .query_row(
                "SELECT url, title, source_feed_item_id FROM reading_list WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((url, title, source_id)) = row else {
            return Ok(false);
        };

        if let Some(r) = is_read {
            tx.execute("UPDATE reading_list SET is_read = ?1 WHERE id = ?2", params![r as i64, id])?;
        }
        if let Some(w) = is_work {
            tx.execute("UPDATE reading_list SET is_work = ?1 WHERE id = ?2", params![w as i64, id])?;
        }
        if let Some(s) = is_starred {
            let flag = s as i64;
            if !s {
                let deleted = tx.execute(
                    "DELETE FROM reading_list WHERE id = ?1 AND coalesce(is_starred, 0) = 1 AND coalesce(is_work, 0) = 0 AND coalesce(source_context, '') LIKE 'Imported:%'",
                    params![id],
                )?;
                if deleted == 0 {
                    tx.execute("UPDATE reading_list SET is_starred = 0 WHERE id = ?1", params![id])?;
                }
            } else {
                tx.execute("UPDATE reading_list SET is_starred = 1 WHERE id = ?1", params![id])?;
            }
            tx.execute(
                "UPDATE feed_items SET is_starred = ?1 WHERE url = ?2 OR title = ?3 OR (?4 IS NOT NULL AND id = ?4)",
                params![flag, url, title, source_id],
            )?;
        }

        tx.commit()?;
        Ok(true)
    }

    pub fn delete_reading_list_item(&self, id: &str) -> Result<bool, DbError> {
        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let row: Option<(String, String, Option<String>)> = tx
            .query_row(
                "SELECT url, title, source_feed_item_id FROM reading_list WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((url, title, source_id)) = row else {
            return Ok(false);
        };

        tx.execute("DELETE FROM reading_list WHERE id = ?1", params![id])?;
        // Cross-table sync: unstarring/dropping from reading_list also clears star on feed_items
        tx.execute(
            "UPDATE feed_items SET is_starred = 0 WHERE url = ?1 OR title = ?2 OR (?3 IS NOT NULL AND id = ?3)",
            params![url, title, source_id],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn compute_stats(&self) -> Result<StatsResponse, DbError> {
        let conn = self.read_conn.lock().map_err(|_| DbError::LockPoisoned)?;

        let (total_items, triaged_items, engaged_items, starred_items, hydrated_items): (i64, i64, i64, i64, i64) =
            conn.query_row(
                r#"
                SELECT
                    count(*),
                    count(case when is_read = 1 then 1 else null end),
                    count(case when is_engaged_read = 1 then 1 else null end),
                    count(case when is_starred = 1 then 1 else null end),
                    count(case when is_full_fetched = 1 then 1 else null end)
                FROM feed_items
                "#,
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;

        let (reading_list_total, reading_list_read): (i64, i64) = conn.query_row(
            "SELECT count(*), count(case when is_read = 1 then 1 else null end) FROM reading_list",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

        let boards_total: i64 =
            conn.query_row("SELECT count(*) FROM boards", [], |r| r.get(0))?;

        let (obsidian_saved, total_engaged_seconds, total_words_read): (i64, i64, i64) = conn
            .query_row(
                r#"
                SELECT
                    count(case when action = 'obsidian' then 1 else null end),
                    coalesce(sum(case when action = 'read' then min(duration_seconds, 1800) else 0 end), 0),
                    coalesce(sum(case when action = 'read' then word_count else 0 end), 0)
                FROM reading_sessions
                "#,
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;

        let mut cat_stmt = conn.prepare(
            r#"
            SELECT
                coalesce(f.category, 'General') AS cat,
                count(i.id) AS total,
                count(case when i.is_read = 1 then 1 else null end) AS read_cnt,
                (SELECT count(distinct rs.target_id)
                 FROM reading_sessions rs
                 LEFT JOIN feeds f2 ON f2.id = rs.feed_id
                 WHERE rs.action = 'read' AND coalesce(f2.category, 'General') = coalesce(f.category, 'General')) AS engaged,
                (SELECT coalesce(sum(min(rs.duration_seconds, 1800)), 0)
                 FROM reading_sessions rs
                 LEFT JOIN feeds f2 ON f2.id = rs.feed_id
                 WHERE rs.action = 'read' AND coalesce(f2.category, 'General') = coalesce(f.category, 'General')) AS engaged_secs
            FROM feeds f
            LEFT JOIN feed_items i ON f.id = i.feed_id
            GROUP BY coalesce(f.category, 'General')
            ORDER BY total DESC
            "#,
        )?;
        let category_stats = cat_stmt
            .query_map([], |r| {
                Ok(CategoryStat {
                    category: r.get(0)?,
                    total: r.get(1)?,
                    read: r.get(2)?,
                    engaged: r.get(3)?,
                    engaged_seconds: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let written_vs_video = conn.query_row(
            r#"
            SELECT
                count(case when (coalesce(media_type, 'article') != 'video') and video_id is null and lower(url) not like '%youtube%' then 1 else null end),
                count(case when (coalesce(media_type, 'article') != 'video') and video_id is null and lower(url) not like '%youtube%' and is_read = 1 then 1 else null end),
                count(case when media_type = 'video' or video_id is not null or lower(url) like '%youtube%' then 1 else null end),
                count(case when (media_type = 'video' or video_id is not null or lower(url) like '%youtube%') and is_read = 1 then 1 else null end),
                count(case when (media_type = 'video' or video_id is not null or lower(url) like '%youtube%') and is_starred = 1 then 1 else null end)
            FROM feed_items
            "#,
            [],
            |r| {
                Ok(WrittenVsVideoStats {
                    total_articles: r.get(0)?,
                    read_articles: r.get(1)?,
                    engaged_articles: 0,
                    total_videos: r.get(2)?,
                    triaged_videos: r.get(3)?,
                    watched_videos: 0,
                    watched_seconds: 0,
                    watch_later_videos: r.get(4)?,
                })
            },
        )?;

        Ok(StatsResponse {
            total_items,
            triaged_items,
            engaged_items,
            starred_items,
            hydrated_items,
            reading_list_total,
            reading_list_read,
            boards_total,
            total_engaged_seconds,
            total_words_read,
            obsidian_saved,
            category_stats,
            written_vs_video,
        })
    }

    /// Computes the full `StatsData` JSON payload expected by `StatsView.tsx`,
    /// preserving `stats` and `lastSync` keys for backward compatibility.
    pub fn compute_full_stats_json(
        &self,
        last_sync: Option<&crate::sync::SyncTelemetry>,
    ) -> Result<serde_json::Value, DbError> {
        let base = self.compute_stats()?;
        let conn = self.read_conn.lock().map_err(|_| DbError::LockPoisoned)?;

        let (gdocs_saved, logged_seconds, flicked_count, skimmed_count, engaged_sessions): (
            i64,
            i64,
            i64,
            i64,
            i64,
        ) = conn.query_row(
            r#"
            SELECT
                count(case when action = 'google_docs' then 1 else null end),
                coalesce(sum(min(duration_seconds, 1800)), 0),
                count(case when action = 'flick' then 1 else null end),
                count(case when action = 'skim' then 1 else null end),
                count(case when action = 'read' then 1 else null end)
            FROM reading_sessions
            "#,
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;

        let (engaged_articles, watched_videos, watched_seconds): (i64, i64, i64) = conn.query_row(
            r#"
            SELECT
                count(distinct case when rs.action = 'read' and coalesce(f.feed_type, 'rss') != 'youtube' then rs.target_id else null end),
                count(distinct case when rs.action = 'read' and f.feed_type = 'youtube' then rs.target_id else null end),
                coalesce(sum(case when rs.action = 'read' and f.feed_type = 'youtube' then min(rs.duration_seconds, 1800) else 0 end), 0)
            FROM reading_sessions rs
            LEFT JOIN feeds f ON f.id = rs.feed_id
            "#,
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

        let (starred_read, starred_engaged): (i64, i64) = conn.query_row(
            r#"
            SELECT
                count(case when is_read = 1 then 1 else null end),
                count(case when is_engaged_read = 1 then 1 else null end)
            FROM feed_items
            WHERE is_starred = 1
            "#,
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

        let mut media_stmt = conn.prepare(
            "SELECT coalesce(media_type, 'article'), count(*) FROM feed_items GROUP BY coalesce(media_type, 'article')",
        )?;
        let media_breakdown: Vec<serde_json::Value> = media_stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "type": r.get::<_, String>(0)?,
                    "count": r.get::<_, i64>(1)?,
                }))
            })?
            .filter_map(Result::ok)
            .collect();

        // 14-day daily velocity + reading streak from reading_sessions
        let mut day_map: HashMap<String, (i64, i64, i64, i64)> = HashMap::new();
        let mut active_days: HashSet<String> = HashSet::new();
        let mut sess_stmt = conn.prepare(
            "SELECT timestamp, action FROM reading_sessions ORDER BY timestamp DESC LIMIT 5000",
        )?;
        let sess_rows = sess_stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(Result::ok);
        for (raw_ts, action) in sess_rows {
            let secs = if raw_ts > 10_000_000_000 { raw_ts / 1000 } else { raw_ts };
            if let Some(dt) = DateTime::<Utc>::from_timestamp(secs, 0) {
                let day = dt.format("%Y-%m-%d").to_string();
                active_days.insert(day.clone());
                let entry = day_map.entry(day).or_insert((0, 0, 0, 0));
                entry.0 += 1;
                match action.as_str() {
                    "read" => entry.1 += 1,
                    "skim" => entry.2 += 1,
                    "flick" => entry.3 += 1,
                    _ => {}
                }
            }
        }

        let today = Utc::now().date_naive();
        let today_str = today.format("%Y-%m-%d").to_string();
        let is_streak_active_today = active_days.contains(&today_str);
        let mut streak_days: i64 = 0;
        let mut cursor = if is_streak_active_today {
            today
        } else {
            today.pred_opt().unwrap_or(today)
        };
        while active_days.contains(&cursor.format("%Y-%m-%d").to_string()) {
            streak_days += 1;
            let Some(prev) = cursor.pred_opt() else { break };
            cursor = prev;
        }

        let mut daily_velocity: Vec<serde_json::Value> = Vec::with_capacity(14);
        for days_ago in (0..14).rev() {
            let d = today - chrono::Duration::days(days_ago);
            let key = d.format("%Y-%m-%d").to_string();
            let (cnt, eng, skm, flk) = day_map.get(&key).copied().unwrap_or((0, 0, 0, 0));
            daily_velocity.push(serde_json::json!({
                "date": key,
                "count": cnt,
                "engaged": eng,
                "skimmed": skm,
                "flicked": flk,
            }));
        }

        // Feed counts & nerdStats
        let (feeds_count, muted_count, whitelisted_count, vendor_count): (i64, i64, i64, i64) =
            conn.query_row(
                r#"
                SELECT
                    count(*),
                    count(case when is_muted = 1 then 1 else null end),
                    count(case when is_audit_whitelisted = 1 then 1 else null end),
                    count(case when editorial_type = 'vendor' then 1 else null end)
                FROM feeds
                "#,
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
        let feedback_count: i64 = conn.query_row("SELECT count(*) FROM feedback", [], |r| r.get(0))?;
        let sessions_count: i64 =
            conn.query_row("SELECT count(*) FROM reading_sessions", [], |r| r.get(0))?;
        let fts_count: i64 = conn
            .query_row("SELECT count(*) FROM items_fts", [], |r| r.get(0))
            .unwrap_or(0);

        let page_size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap_or(4096);
        let page_count: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap_or(0);
        let freelist_count: i64 =
            conn.query_row("PRAGMA freelist_count", [], |r| r.get(0)).unwrap_or(0);

        let (db_size_bytes, wal_size_bytes) = if let Some(ref p) = self.db_path {
            let db_sz = std::fs::metadata(p).map(|m| m.len() as i64).unwrap_or(page_size * page_count);
            let wal_sz = std::fs::metadata(format!("{p}-wal"))
                .map(|m| m.len() as i64)
                .unwrap_or(0);
            (db_sz, wal_sz)
        } else {
            (page_size * page_count, 0)
        };
        let total_disk_mb = format!("{:.2}", (db_size_bytes + wal_size_bytes) as f64 / (1024.0 * 1024.0));

        let mut top_stmt = conn.prepare(
            r#"
            SELECT f.title, f.category, f.editorial_type, count(i.id) AS item_count
            FROM feeds f
            LEFT JOIN feed_items i ON i.feed_id = f.id
            GROUP BY f.id
            ORDER BY item_count DESC
            LIMIT 10
            "#,
        )?;
        let top_feeds: Vec<serde_json::Value> = top_stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "title": r.get::<_, String>(0)?,
                    "category": r.get::<_, Option<String>>(1)?,
                    "editorialType": r.get::<_, Option<String>>(2)?,
                    "itemCount": r.get::<_, i64>(3)?,
                }))
            })?
            .filter_map(Result::ok)
            .collect();

        let mut most_read_stmt = conn.prepare(
            r#"
            SELECT
                f.title, f.category, f.editorial_type,
                count(case when i.is_read = 1 then 1 else null end) AS read_cnt,
                count(i.id) AS total_cnt,
                count(case when i.is_engaged_read = 1 then 1 else null end) AS eng_cnt,
                coalesce(sum(i.read_duration_seconds), 0) AS eng_secs
            FROM feeds f
            LEFT JOIN feed_items i ON i.feed_id = f.id
            GROUP BY f.id
            HAVING read_cnt > 0 OR eng_cnt > 0
            ORDER BY eng_secs DESC, eng_cnt DESC, read_cnt DESC
            LIMIT 10
            "#,
        )?;
        let most_read_feeds: Vec<serde_json::Value> = most_read_stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "title": r.get::<_, String>(0)?,
                    "category": r.get::<_, Option<String>>(1)?,
                    "editorialType": r.get::<_, Option<String>>(2)?,
                    "readCount": r.get::<_, i64>(3)?,
                    "totalCount": r.get::<_, i64>(4)?,
                    "engagedCount": r.get::<_, i64>(5)?,
                    "engagedSeconds": r.get::<_, i64>(6)?,
                }))
            })?
            .filter_map(Result::ok)
            .collect();

        let estimated_minutes_read = if base.total_engaged_seconds > 0 {
            (base.total_engaged_seconds as f64 / 60.0).round() as i64
        } else {
            0
        };
        let engaged_total = base.engaged_items.max(engaged_sessions);
        let engagement_ratio = if base.triaged_items > 0 {
            ((engaged_total as f64 / base.triaged_items as f64) * 100.0).round() as i64
        } else {
            0
        };

        let sync_tel = last_sync.map(|t| {
            serde_json::json!({
                "lastSyncAt": t.last_sync_at,
                "durationMs": t.duration_ms,
                "totalFeeds": t.total_feeds,
                "standardFeedsChecked": t.total_feeds,
                "youtubeFeedsChecked": 0,
                "adaptiveSkippedCount": 0,
                "healthyCount": t.healthy_count,
                "errorCount": t.error_count,
                "newArticlesTotal": t.new_articles_total,
                "nextScheduledAt": null,
            })
        });

        // Compute real Noise Reduction stats (sponsored + roundup + vendor)
        let sponsored_count: i64 = conn
            .query_row(
                r#"SELECT count(*) FROM feed_items WHERE
                    lower(title) LIKE '%(sponsored)%'
                    OR lower(title) LIKE 'sponsored:%'
                    OR lower(title) LIKE '%sponsored feature%'
                    OR lower(title) LIKE '%partner content%'
                    OR lower(title) LIKE '%paid post%'
                    OR lower(coalesce(snippet, '')) LIKE '%sponsored feature%'
                    OR lower(coalesce(snippet, '')) LIKE '%brought to you by%'"#,
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let roundup_count: i64 = conn
            .query_row(
                r#"SELECT count(*) FROM feed_items WHERE
                    lower(title) LIKE '%weekly roundup%'
                    OR lower(title) LIKE '%assorted links%'
                    OR lower(title) LIKE '%link dump%'
                    OR lower(title) LIKE '%daily digest%'
                    OR lower(title) LIKE '%weekly digest%'
                    OR lower(title) LIKE '%week in review%'
                    OR lower(title) LIKE '%morning brief%'
                    OR lower(title) LIKE '%friday links%'
                    OR lower(title) LIKE '%sunday links%'"#,
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let total_suppressed = sponsored_count + roundup_count + vendor_count;

        // Compute real Feed Signal vs. Noise Audit summary matching /api/feeds/audit
        let ninety_days_ago = Utc::now().timestamp() - 90 * 86400;
        let mut audit_recommended_count: i64 = 0;
        let mut audit_loud_exhaustion_count: i64 = 0;
        let mut audit_dormant_count: i64 = 0;
        let mut audit_total_wasted_articles: i64 = 0;
        let audit_duplicate_count: i64 = conn
            .query_row(
                r#"SELECT count(DISTINCT feed_id) FROM feed_items
                   WHERE cluster_id IS NOT NULL AND cluster_id IN (
                       SELECT cluster_id FROM feed_items
                       WHERE cluster_id IS NOT NULL
                       GROUP BY cluster_id HAVING count(DISTINCT feed_id) > 1
                   )"#,
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        if let Ok(mut stmt) = conn.prepare(
            r#"
            SELECT
                coalesce(f.is_audit_whitelisted, 0),
                coalesce(f.error_count, 0),
                count(fi.id) AS total_articles,
                count(CASE WHEN fi.published_at >= ?1 OR (fi.published_at IS NULL AND fi.created_at >= ?1) THEN 1 END) AS recent_articles,
                count(CASE WHEN fi.is_read = 1 THEN 1 END) AS read_count,
                count(CASE WHEN fi.is_engaged_read = 1 OR fi.read_duration_seconds >= 30 THEN 1 END) AS engaged_count,
                count(CASE WHEN fi.is_starred = 1 THEN 1 END) AS starred_count,
                coalesce(sum(fi.read_duration_seconds), 0) AS total_dwell_seconds
            FROM feeds f
            LEFT JOIN feed_items fi ON f.id = fi.feed_id
            WHERE f.id != 'synapse-welcome'
            GROUP BY f.id
            "#,
        ) {
            if let Ok(rows) = stmt.query_map(params![ninety_days_ago], |r| {
                Ok((
                    r.get::<_, i64>(0)? != 0,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                ))
            }) {
                for (whitelisted, err_cnt, total_art, recent_art, read_cnt, engaged_cnt, starred_cnt, total_dwell) in rows.flatten() {
                    if whitelisted || (recent_art < 15 && err_cnt < 10) {
                        continue;
                    }
                    let low_eng_rate = if total_art > 0 { engaged_cnt as f64 / total_art as f64 } else { 0.0 };
                    let zero_or_near_zero = engaged_cnt == 0 || (total_art >= 20 && low_eng_rate <= 0.07);
                    let avg_dwell = if read_cnt > 0 { (total_dwell as f64 / read_cnt as f64).round() as i64 } else { 0 };
                    let read_eng_rate = if read_cnt > 0 { engaged_cnt as f64 / read_cnt as f64 } else { 0.0 };

                    let key = if recent_art >= 25 && zero_or_near_zero && starred_cnt == 0 {
                        Some("loud_exhaustion")
                    } else if recent_art >= 20 && read_cnt >= 15 && avg_dwell < 10 && read_eng_rate <= 0.08 && starred_cnt == 0 {
                        Some("skim_only")
                    } else if err_cnt >= 10 {
                        Some("dormant_broken")
                    } else {
                        None
                    };

                    if let Some(k) = key {
                        audit_recommended_count += 1;
                        if k == "loud_exhaustion" {
                            audit_loud_exhaustion_count += 1;
                        } else if k == "dormant_broken" {
                            audit_dormant_count += 1;
                        }
                        audit_total_wasted_articles += if recent_art > 0 { recent_art } else { total_art };
                    }
                }
            }
        }

        Ok(serde_json::json!({
            "summary": {
                "totalArticles": base.total_items,
                "readArticles": base.triaged_items,
                "engagedArticles": engaged_total,
                "flickedArticles": flicked_count,
                "skimmedArticles": skimmed_count,
                "engagementRatio": engagement_ratio,
                "unreadArticles": (base.total_items - base.triaged_items).max(0),
                "starredArticles": base.starred_items,
                "hydratedArticles": base.hydrated_items,
                "researchInboxCount": base.reading_list_total,
                "boardsCount": base.boards_total,
                "obsidianSaved": base.obsidian_saved,
                "gdocsSaved": gdocs_saved,
                "totalWordsRead": base.total_words_read,
                "estimatedMinutesRead": estimated_minutes_read,
                "loggedSeconds": logged_seconds,
                "streakDays": streak_days,
                "isStreakActiveToday": is_streak_active_today,
            },
            "queueClearance": {
                "starred": {
                    "total": base.starred_items,
                    "read": starred_read,
                    "engaged": starred_engaged,
                    "pending": (base.starred_items - starred_read).max(0),
                },
                "research": {
                    "total": base.reading_list_total,
                    "read": base.reading_list_read,
                    "pending": (base.reading_list_total - base.reading_list_read).max(0),
                },
                "obsidianNotesSaved": base.obsidian_saved,
                "gdocsNotesSaved": gdocs_saved,
            },
            "categories": base.category_stats,
            "mediaBreakdown": media_breakdown,
            "contentSplit": {
                "written": {
                    "total": base.written_vs_video.total_articles,
                    "read": base.written_vs_video.read_articles,
                    "engaged": engaged_articles,
                    "wordsRead": base.total_words_read,
                    "minutesRead": estimated_minutes_read,
                },
                "video": {
                    "total": base.written_vs_video.total_videos,
                    "triaged": base.written_vs_video.triaged_videos,
                    "watched": watched_videos,
                    "watchHours": ((watched_seconds as f64 / 3600.0) * 10.0).round() / 10.0,
                    "watchMinutes": (watched_seconds as f64 / 60.0).round() as i64,
                    "watchLater": base.written_vs_video.watch_later_videos,
                },
            },
            "noiseStats": {
                "sponsoredCount": sponsored_count,
                "roundupCount": roundup_count,
                "vendorCount": vendor_count,
                "readCount": base.triaged_items,
                "totalSuppressed": total_suppressed,
            },
            "feedAudit": {
                "totalAudited": feeds_count,
                "recommendedCount": audit_recommended_count,
                "loudExhaustionCount": audit_loud_exhaustion_count,
                "duplicateCount": audit_duplicate_count,
                "dormantCount": audit_dormant_count,
                "mutedCount": muted_count,
                "whitelistedCount": whitelisted_count,
                "totalWastedArticles": audit_total_wasted_articles,
            },
            "dailyVelocity": daily_velocity,
            "nerdStats": {
                "dbSizeBytes": db_size_bytes,
                "walSizeBytes": wal_size_bytes,
                "totalDiskMb": total_disk_mb,
                "pageSize": page_size,
                "pageCount": page_count,
                "freelistCount": freelist_count,
                "mostReadFeeds": most_read_feeds,
                "highestVolumeFeeds": top_feeds,
                "topFeeds": top_feeds,
                "tableCounts": {
                    "feeds": feeds_count,
                    "feedItems": base.total_items,
                    "readingList": base.reading_list_total,
                    "readingSessions": sessions_count,
                    "feedback": feedback_count,
                    "ftsIndexed": fts_count,
                },
                "syncTelemetry": sync_tel,
            },
            "stats": base,
            "lastSync": last_sync,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts5_operator_safe_search_and_cross_table_star_sync() {
        let db = SynapseDb::open_in_memory().unwrap();
        let feed = db
            .insert_feed(
                "Systems Blog",
                "https://systems.example.org/rss.xml",
                Some("https://systems.example.org"),
                "Security",
                "rss",
                "independent",
                false,
                false,
            )
            .unwrap();

        let items = vec![
            ParsedItem {
                guid: "g1".to_string(),
                title: "C++ Memory Bugs vs Rust Zero-Day Prevention".to_string(),
                url: "https://systems.example.org/posts/rust-vs-cpp".to_string(),
                author: Some("Harry".to_string()),
                snippet: Some("Deep dive into borrow checking and memory safety.".to_string()),
                content: Some("<p>Full body</p>".to_string()),
                published_at: Some(1_765_660_000),
                media_type: "article".to_string(),
                video_id: None,
                thumbnail_url: None,
            },
            ParsedItem {
                guid: "short1".to_string(),
                title: "Viral Clip #shorts".to_string(),
                url: "https://www.youtube.com/shorts/12345678901".to_string(),
                author: None,
                snippet: None,
                content: None,
                published_at: Some(1_765_660_010),
                media_type: "video".to_string(),
                video_id: None,
                thumbnail_url: None,
            },
        ];
        assert_eq!(db.ingest_parsed_items(&feed.id, &items, None).unwrap(), 2);

        // 1. YouTube Shorts excluded automatically from listing
        let listed = db.query_items(&ItemFilter::default()).unwrap();
        assert_eq!(listed.len(), 1);
        let item_id = listed[0].id.clone();

        // 2. Hostile FTS5 query with operators (OR / - / : / quotes) never throws SQLite syntax error
        let hostile_ok = db.query_items(&ItemFilter {
            q: Some("Zero-Day OR \"borrow\" -draft".to_string()),
            ..Default::default()
        });
        assert!(hostile_ok.is_ok());

        // 2b. Literal multi-term prefix FTS5 search matches title + snippet
        let fts_hits = db
            .query_items(&ItemFilter {
                q: Some("Zero-Day borrow".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(fts_hits.len(), 1);

        // 3. Cross-table star/unstar sync across feed_items and reading_list
        let (rl_item, _) = db
            .upsert_reading_list_item(
                "https://systems.example.org/posts/rust-vs-cpp",
                "C++ Memory Bugs vs Rust Zero-Day Prevention",
                Some(&item_id),
                None,
                Some("<p>Full body content over fifty characters long for reading list.</p>"),
                Some("Full body content"),
                false,
            )
            .unwrap();

        db.update_item_flags(&item_id, None, Some(true), None).unwrap();
        let starred = db
            .query_items(&ItemFilter {
                starred_only: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(starred.len(), 1);

        // Deleting from reading_list also clears star on matching feed_items
        db.delete_reading_list_item(&rl_item.id).unwrap();
        let after_del = db
            .query_items(&ItemFilter {
                starred_only: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(after_del.len(), 0);
    }

    #[test]
    fn hot_queries_use_composite_indexes_and_health_caches_hygiene() {
        let db = SynapseDb::open_in_memory().unwrap();
        let conn = db.lock_conn().unwrap();

        let mut stmt = conn
            .prepare(
                "EXPLAIN QUERY PLAN SELECT i.id FROM feed_items i LEFT JOIN feeds f ON i.feed_id = f.id WHERE i.is_read = 0 ORDER BY i.published_at DESC LIMIT 50",
            )
            .unwrap();
        let plan: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        let joined = plan.join(" | ");
        assert!(
            joined.contains("feed_items_read_pub_idx"),
            "Expected feed_items_read_pub_idx in plan, got: {joined}"
        );
        assert!(
            !joined.contains("TEMP B-TREE"),
            "Unexpected temp B-tree sort in plan: {joined}"
        );
        drop(stmt);
        drop(conn);

        // First call populates hygiene cache, second call hits cache
        let h1 = db.health_check().unwrap();
        let h2 = db.health_check().unwrap();
        assert_eq!(h1.referrer_leaks, h2.referrer_leaks);
        assert_eq!(h1.css_snippet_leaks, h2.css_snippet_leaks);
    }

    #[test]
    fn unstar_imported_reading_list_deletes_instead_of_resurrecting() {
        let db = SynapseDb::open_in_memory().unwrap();
        let (imported, _) = db
            .upsert_reading_list_item(
                "https://example.org/legacy-feedly-post",
                "Legacy Feedly Saved Article",
                None,
                Some("Imported: Example Blog"),
                Some("<p>Legacy imported article body text long enough to store cleanly.</p>"),
                Some("Legacy imported article body text."),
                false,
            )
            .unwrap();
        db.update_reading_list_flags(&imported.id, None, Some(true), None).unwrap();

        let (native, _) = db
            .upsert_reading_list_item(
                "https://example.org/deep-research-post",
                "Native Deep Research Article",
                None,
                Some("Research Inbox"),
                Some("<p>Deep research article body text long enough to store cleanly.</p>"),
                Some("Deep research article body text."),
                false,
            )
            .unwrap();
        db.update_reading_list_flags(&native.id, None, Some(true), None).unwrap();

        db.update_items_batch(&[imported.id.clone(), native.id.clone()], None, Some(false), None, None, None, None)
            .unwrap();

        let starred = db
            .query_items(&ItemFilter {
                starred_only: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(starred.len(), 0);

        let rl = db.list_reading_list_with_mode(false).unwrap();
        assert_eq!(rl.len(), 1);
        assert_eq!(rl[0].id, native.id);
    }
}

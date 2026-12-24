use crate::api::AppState;
use crate::cleaner::clean_article_markdown;
use crate::extractor::{extract_from_html, fetch_and_extract_article, html_to_gfm_markdown};
use crate::ssrf::safe_fetch;
use crate::sync::{sync_all_feeds, sync_single_feed};
use axum::{
    extract::{Path as AxumPath, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use once_cell::sync::Lazy;
use regex::Regex;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use url::Url;

static BATCH_SYNC_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static SAFE_FILENAME_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"[/\\?%*:|"<>#^]"#).unwrap());
static MULTI_WS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
static NON_ALNUM_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^a-z0-9]").unwrap());

pub fn feeds_items_routes() -> Router<AppState> {
    Router::new()
        .route("/api/feeds/sync-all", get(get_feeds_sync_all).post(post_feeds_sync_all))
        .route("/api/feeds/audit", get(get_feeds_audit))
        .route(
            "/api/feeds/duplicates",
            get(get_feeds_duplicates).post(post_feeds_duplicates),
        )
        .route(
            "/api/feeds/starter-packs",
            get(get_starter_packs).post(post_starter_packs),
        )
        .route(
            "/api/feeds/batch-hydrate",
            get(get_batch_hydrate).post(post_batch_hydrate),
        )
        .route(
            "/api/feeds/:id",
            get(get_feed_by_id)
                .patch(patch_feed_by_id)
                .delete(delete_feed_by_id),
        )
        .route("/api/feeds/:id/check", post(post_feed_check))
        .route("/api/items/mark-all-read", post(post_items_mark_all_read))
        .route("/api/items/:id", get(get_item_by_id))
        .route("/api/items/:id/hydrate", post(post_item_hydrate))
        .route("/api/items/:id/markdown", get(get_item_markdown))
        .route("/api/items/:id/obsidian", post(post_item_obsidian))
        .route("/api/items/:id/google-docs", post(post_item_google_docs))
}

fn err_500(msg: impl ToString) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": msg.to_string() })),
    )
        .into_response()
}

fn sanitize_filename(name: &str) -> String {
    let replaced = SAFE_FILENAME_RE.replace_all(name, "-");
    let collapsed = MULTI_WS_RE.replace_all(&replaced, " ");
    collapsed.trim().chars().take(100).collect()
}

fn iso_from_ts(ts: i64) -> String {
    let secs = if ts > 10_000_000_000 { ts / 1000 } else { ts };
    DateTime::<Utc>::from_timestamp(secs, 0)
        .unwrap_or_else(Utc::now)
        .to_rfc3339()
}

// ---------------------------------------------------------------------------
// /api/feeds/:id & /api/feeds/:id/check
// ---------------------------------------------------------------------------

async fn get_feed_by_id(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let feed = match state.db.get_feed_by_id(&id) {
        Ok(Some(f)) => f,
        Ok(None) => {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "Feed not found" })))
                .into_response()
        }
        Err(e) => return err_500(e),
    };

    let items = state
        .db
        .query_items(&crate::db::ItemFilter {
            feed_id: Some(id),
            limit: 20,
            offset: 0,
            ..Default::default()
        })
        .unwrap_or_default();

    (StatusCode::OK, Json(json!({ "feed": feed, "items": items }))).into_response()
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PatchFeedRequest {
    pub title: Option<String>,
    pub category: Option<String>,
    pub editorial_type: Option<String>,
    pub auto_full_fetch: Option<bool>,
    pub feed_url: Option<String>,
    pub is_muted: Option<bool>,
    pub is_audit_whitelisted: Option<bool>,
}

async fn patch_feed_by_id(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<PatchFeedRequest>,
) -> Response {
    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    if let Some(ref v) = body.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let _ = conn.execute("UPDATE feeds SET title = ?1 WHERE id = ?2", params![v, id]);
    }
    if let Some(ref v) = body.category.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let _ = conn.execute("UPDATE feeds SET category = ?1 WHERE id = ?2", params![v, id]);
    }
    if let Some(ref v) = body
        .editorial_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = conn.execute(
            "UPDATE feeds SET editorial_type = ?1 WHERE id = ?2",
            params![v, id],
        );
    }
    if let Some(v) = body.auto_full_fetch {
        let _ = conn.execute(
            "UPDATE feeds SET auto_full_fetch = ?1 WHERE id = ?2",
            params![i32::from(v), id],
        );
    }
    if let Some(v) = body.is_muted {
        let _ = conn.execute(
            "UPDATE feeds SET is_muted = ?1 WHERE id = ?2",
            params![i32::from(v), id],
        );
    }
    if let Some(v) = body.is_audit_whitelisted {
        let _ = conn.execute(
            "UPDATE feeds SET is_audit_whitelisted = ?1 WHERE id = ?2",
            params![i32::from(v), id],
        );
    }
    if let Some(ref v) = body.feed_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let _ = conn.execute("UPDATE feeds SET feed_url = ?1 WHERE id = ?2", params![v, id]);
    }

    (StatusCode::OK, Json(json!({ "success": true }))).into_response()
}

async fn delete_feed_by_id(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    if let Err(e) = conn.execute("DELETE FROM feed_items WHERE feed_id = ?1", params![id]) {
        return err_500(e);
    }
    if let Err(e) = conn.execute("DELETE FROM feeds WHERE id = ?1", params![id]) {
        return err_500(e);
    }

    (StatusCode::OK, Json(json!({ "success": true }))).into_response()
}

async fn post_feed_check(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let result = sync_single_feed(state.db.clone(), id).await;
    let message = if result.healthy {
        format!(
            "Feed is healthy. Fetched {} new items ({}ms).",
            result.new_items_count, result.duration_ms
        )
    } else {
        format!(
            "Check failed: {}",
            result.error.as_deref().unwrap_or("Unknown error")
        )
    };

    (
        StatusCode::OK,
        Json(json!({
            "healthy": result.healthy,
            "status": result.status,
            "newItemsCount": result.new_items_count,
            "durationMs": result.duration_ms,
            "error": result.error,
            "message": message,
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/feeds/sync-all
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Default)]
pub struct SyncAllQuery {
    #[serde(rename = "async")]
    pub async_mode: Option<String>,
}

async fn get_feeds_sync_all() -> Response {
    (
        StatusCode::OK,
        Json(json!({ "inProgress": BATCH_SYNC_IN_PROGRESS.load(Ordering::SeqCst) })),
    )
        .into_response()
}

async fn post_feeds_sync_all(
    State(state): State<AppState>,
    Query(q): Query<SyncAllQuery>,
) -> Response {
    if BATCH_SYNC_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return (
            StatusCode::CONFLICT,
            Json(json!({ "message": "Sync batch is already in progress", "inProgress": true })),
        )
            .into_response();
    }

    if q.async_mode.as_deref() == Some("true") {
        let db = state.db.clone();
        let tel = state.sync_telemetry.clone();
        tokio::spawn(async move {
            let _ = sync_all_feeds(db, tel, 10).await;
            BATCH_SYNC_IN_PROGRESS.store(false, Ordering::SeqCst);
        });
        return (
            StatusCode::OK,
            Json(json!({
                "message": "Full feed sync started in background",
                "inProgress": true,
            })),
        )
            .into_response();
    }

    let summary = sync_all_feeds(state.db.clone(), state.sync_telemetry.clone(), 10).await;
    BATCH_SYNC_IN_PROGRESS.store(false, Ordering::SeqCst);
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "summary": summary,
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/feeds/audit
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FeedAuditRecommendation {
    feed_id: String,
    feed_title: String,
    feed_url: String,
    site_url: Option<String>,
    category: String,
    editorial_type: String,
    is_muted: bool,
    is_audit_whitelisted: bool,
    total_articles: i64,
    recent_articles: i64,
    read_count: i64,
    engaged_count: i64,
    flicked_count: i64,
    starred_count: i64,
    total_dwell_seconds: i64,
    avg_dwell_seconds: i64,
    last_post_at: Option<i64>,
    fatigue_score: i64,
    reason_key: String,
    reason_label: String,
    reason_description: String,
    duplicate_story_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AuditFeedBrief {
    id: String,
    title: String,
    category: String,
    feed_url: String,
    total_articles: i64,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_feed_noise(
    total_articles: i64,
    recent_articles: i64,
    read_count: i64,
    engaged_count: i64,
    starred_count: i64,
    avg_dwell_seconds: i64,
    error_count: i64,
    last_error: Option<&str>,
) -> Option<(i64, &'static str, &'static str, String)> {
    if recent_articles < 15 && error_count < 10 {
        return None;
    }

    let low_engaged_rate = if total_articles > 0 {
        engaged_count as f64 / total_articles as f64
    } else {
        0.0
    };
    let zero_or_near_zero_engaged =
        engaged_count == 0 || (total_articles >= 20 && low_engaged_rate <= 0.07);

    if recent_articles >= 25 && zero_or_near_zero_engaged && starred_count == 0 {
        let volume_bonus = ((recent_articles as f64 * 0.5).round() as i64).min(35);
        let score = (65 + volume_bonus).min(100);
        let plural = if engaged_count != 1 { "s" } else { "" };
        return Some((
            score,
            "loud_exhaustion",
            "Loud Exhaustion",
            format!(
                "{recent_articles} articles in 90 days with only {engaged_count} engaged read{plural} ({:.1}%) and 0 saves. High triage burden with minimal reading payoff.",
                low_engaged_rate * 100.0
            ),
        ));
    }

    let read_eng_rate = if read_count > 0 {
        engaged_count as f64 / read_count as f64
    } else {
        0.0
    };
    if recent_articles >= 20
        && read_count >= 15
        && avg_dwell_seconds < 10
        && read_eng_rate <= 0.08
        && starred_count == 0
    {
        let score = (55 + (recent_articles / 4).min(25)).min(85);
        return Some((
            score,
            "skim_only",
            "Skim & Flick Only",
            format!(
                "Average reading dwell is only {avg_dwell_seconds}s across {read_count} triaged items ({:.1}% engaged). Stories are flicked away without detailed reading.",
                read_eng_rate * 100.0
            ),
        ));
    }

    if error_count >= 10 {
        return Some((
            75,
            "dormant_broken",
            "Failing Feed",
            format!(
                "Feed has encountered {error_count} consecutive fetch errors: {}.",
                last_error.unwrap_or("Persistent network failure")
            ),
        ));
    }

    None
}

async fn get_feeds_audit(State(state): State<AppState>) -> Response {
    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    let ninety_days_ago = Utc::now().timestamp() - 90 * 86400;

    let mut flick_map: HashMap<String, i64> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT feed_id, count(CASE WHEN action = 'flick' OR duration_seconds < 10 THEN 1 END) FROM reading_sessions WHERE feed_id IS NOT NULL GROUP BY feed_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            for (fid, cnt) in rows.flatten() {
                flick_map.insert(fid, cnt);
            }
        }
    }

    let sql = r#"
        SELECT
            f.id, f.title, f.feed_url, f.site_url,
            coalesce(f.category, 'General'),
            coalesce(f.editorial_type, 'independent'),
            coalesce(f.is_muted, 0),
            coalesce(f.is_audit_whitelisted, 0),
            coalesce(f.error_count, 0),
            f.last_error,
            count(fi.id) AS total_articles,
            count(CASE WHEN fi.published_at >= ?1 OR (fi.published_at IS NULL AND fi.created_at >= ?1) THEN 1 END) AS recent_articles,
            count(CASE WHEN fi.is_read = 1 THEN 1 END) AS read_count,
            count(CASE WHEN fi.is_engaged_read = 1 OR fi.read_duration_seconds >= 30 THEN 1 END) AS engaged_count,
            count(CASE WHEN fi.is_starred = 1 THEN 1 END) AS starred_count,
            coalesce(sum(fi.read_duration_seconds), 0) AS total_dwell_seconds,
            max(fi.published_at) AS last_post_at
        FROM feeds f
        LEFT JOIN feed_items fi ON f.id = fi.feed_id
        WHERE f.id != 'synapse-welcome'
        GROUP BY f.id
    "#;

    let mut stmt = match conn.prepare(sql) {
        Ok(s) => s,
        Err(e) => return err_500(e),
    };

    struct FeedAuditRow {
        id: String,
        title: String,
        feed_url: String,
        site_url: Option<String>,
        category: String,
        editorial_type: String,
        is_muted: bool,
        is_whitelisted: bool,
        error_count: i64,
        last_error: Option<String>,
        total_articles: i64,
        recent_articles: i64,
        read_count: i64,
        engaged_count: i64,
        starred_count: i64,
        total_dwell: i64,
        last_post_at: Option<i64>,
    }

    let feed_rows: Vec<FeedAuditRow> = match stmt.query_map(params![ninety_days_ago], |r| {
        Ok(FeedAuditRow {
            id: r.get(0)?,
            title: r.get(1)?,
            feed_url: r.get(2)?,
            site_url: r.get(3)?,
            category: r.get(4)?,
            editorial_type: r.get(5)?,
            is_muted: r.get::<_, i64>(6)? != 0,
            is_whitelisted: r.get::<_, i64>(7)? != 0,
            error_count: r.get(8)?,
            last_error: r.get(9)?,
            total_articles: r.get(10)?,
            recent_articles: r.get(11)?,
            read_count: r.get(12)?,
            engaged_count: r.get(13)?,
            starred_count: r.get(14)?,
            total_dwell: r.get(15)?,
            last_post_at: r.get(16)?,
        })
    }) {
        Ok(rows) => rows.filter_map(Result::ok).collect(),
        Err(e) => return err_500(e),
    };

    let total_audited = feed_rows.len();
    let mut recommendations = Vec::new();
    let mut muted_feeds = Vec::new();
    let mut whitelisted_feeds = Vec::new();
    let mut loud_exhaustion_count = 0usize;
    let mut dormant_count = 0usize;
    let mut total_wasted_articles = 0i64;

    for row in feed_rows {
        if row.is_muted {
            muted_feeds.push(AuditFeedBrief {
                id: row.id.clone(),
                title: row.title.clone(),
                category: row.category.clone(),
                feed_url: row.feed_url.clone(),
                total_articles: row.total_articles,
            });
        }
        if row.is_whitelisted {
            whitelisted_feeds.push(AuditFeedBrief {
                id: row.id.clone(),
                title: row.title.clone(),
                category: row.category.clone(),
                feed_url: row.feed_url.clone(),
                total_articles: row.total_articles,
            });
            continue;
        }

        let avg_dwell = if row.read_count > 0 {
            (row.total_dwell as f64 / row.read_count as f64).round() as i64
        } else {
            0
        };
        let flicked = *flick_map.get(&row.id).unwrap_or(&0);

        if let Some((score, key, label, desc)) = evaluate_feed_noise(
            row.total_articles,
            row.recent_articles,
            row.read_count,
            row.engaged_count,
            row.starred_count,
            avg_dwell,
            row.error_count,
            row.last_error.as_deref(),
        ) {
            if key == "loud_exhaustion" {
                loud_exhaustion_count += 1;
            } else if key == "dormant_broken" {
                dormant_count += 1;
            }
            total_wasted_articles += if row.recent_articles > 0 {
                row.recent_articles
            } else {
                row.total_articles
            };

            recommendations.push(FeedAuditRecommendation {
                feed_id: row.id,
                feed_title: row.title,
                feed_url: row.feed_url,
                site_url: row.site_url,
                category: row.category,
                editorial_type: row.editorial_type,
                is_muted: row.is_muted,
                is_audit_whitelisted: row.is_whitelisted,
                total_articles: row.total_articles,
                recent_articles: row.recent_articles,
                read_count: row.read_count,
                engaged_count: row.engaged_count,
                flicked_count: flicked,
                starred_count: row.starred_count,
                total_dwell_seconds: row.total_dwell,
                avg_dwell_seconds: avg_dwell,
                last_post_at: row.last_post_at,
                fatigue_score: score,
                reason_key: key.to_string(),
                reason_label: label.to_string(),
                reason_description: desc,
                duplicate_story_count: 0,
            });
        }
    }

    recommendations.sort_by_key(|a| std::cmp::Reverse(a.fatigue_score));

    (
        StatusCode::OK,
        Json(json!({
            "recommendations": recommendations,
            "summary": {
                "totalAudited": total_audited,
                "recommendedCount": recommendations.len(),
                "loudExhaustionCount": loud_exhaustion_count,
                "duplicateCount": 0,
                "dormantCount": dormant_count,
                "mutedCount": muted_feeds.len(),
                "whitelistedCount": whitelisted_feeds.len(),
                "totalWastedArticles": total_wasted_articles,
            },
            "mutedFeeds": muted_feeds,
            "whitelistedFeeds": whitelisted_feeds,
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/feeds/duplicates
// ---------------------------------------------------------------------------

fn normalize_feed_url(raw: &str) -> String {
    let Ok(mut parsed) = Url::parse(raw.trim()) else {
        return raw.trim().to_lowercase().trim_end_matches('/').to_string();
    };
    let clean_path = parsed.path().trim_end_matches('/').to_string();
    let path_str = if clean_path.is_empty() {
        "/"
    } else {
        &clean_path
    };
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| !k.starts_with("utm_") && k != "format" && k != "view")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    parsed.set_query(None);
    if !kept.is_empty() {
        let mut qp = parsed.query_pairs_mut();
        for (k, v) in kept {
            qp.append_pair(&k, &v);
        }
    }
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    let search = parsed
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    format!("{}://{host}{port}{path_str}{search}", parsed.scheme())
}

async fn get_feeds_duplicates(State(state): State<AppState>) -> Response {
    let all_feeds = match state.db.list_feeds() {
        Ok(f) => f,
        Err(e) => return err_500(e),
    };

    let mut by_url: HashMap<String, Vec<crate::db::FeedWithCounts>> = HashMap::new();
    let mut by_domain_title: HashMap<String, Vec<crate::db::FeedWithCounts>> = HashMap::new();

    for feed in all_feeds {
        let norm = normalize_feed_url(&feed.feed_url);
        by_url.entry(norm).or_default().push(feed.clone());

        if let Ok(u) = Url::parse(&feed.feed_url) {
            if let Some(host) = u.host_str() {
                let clean_host = host.trim_start_matches("www.").to_lowercase();
                let key = format!("{clean_host}:::{}", feed.title.trim().to_lowercase());
                by_domain_title.entry(key).or_default().push(feed);
            }
        }
    }

    let mut duplicates: Vec<Value> = Vec::new();
    let mut processed: HashSet<String> = HashSet::new();

    for (norm_key, mut list) in by_url {
        if list.len() > 1 {
            list.sort_by_key(|a| std::cmp::Reverse(a.total_articles));
            for f in &list {
                processed.insert(f.id.clone());
            }
            let primary = list.remove(0);
            duplicates.push(json!({
                "normalizedKey": norm_key,
                "reason": "same_url",
                "primaryFeed": primary,
                "duplicateFeeds": list,
            }));
        }
    }

    for (key, list) in by_domain_title {
        let mut unhandled: Vec<_> = list
            .into_iter()
            .filter(|f| !processed.contains(&f.id))
            .collect();
        if unhandled.len() > 1 {
            unhandled.sort_by_key(|a| std::cmp::Reverse(a.total_articles));
            for f in &unhandled {
                processed.insert(f.id.clone());
            }
            let primary = unhandled.remove(0);
            duplicates.push(json!({
                "normalizedKey": key,
                "reason": "same_title_domain",
                "primaryFeed": primary,
                "duplicateFeeds": unhandled,
            }));
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "totalDuplicates": duplicates.len(),
            "duplicates": duplicates,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeDuplicatesRequest {
    pub primary_feed_id: Option<String>,
    pub duplicate_feed_ids: Option<Vec<String>>,
}

async fn post_feeds_duplicates(
    State(state): State<AppState>,
    Json(body): Json<MergeDuplicatesRequest>,
) -> Response {
    let Some(primary_id) = body.primary_feed_id.filter(|s| !s.trim().is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "primaryFeedId and duplicateFeedIds array are required" })),
        )
            .into_response();
    };
    let dupes = body.duplicate_feed_ids.unwrap_or_default();
    if dupes.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "primaryFeedId and duplicateFeedIds array are required" })),
        )
            .into_response();
    }

    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    let mut merged_items_count = 0usize;
    for dupe_id in &dupes {
        if dupe_id == &primary_id {
            continue;
        }
        match conn.execute(
            "UPDATE feed_items SET feed_id = ?1 WHERE feed_id = ?2",
            params![primary_id, dupe_id],
        ) {
            Ok(n) => merged_items_count += n,
            Err(_) => {
                let _ = conn.execute("DELETE FROM feed_items WHERE feed_id = ?1", params![dupe_id]);
            }
        }
        let _ = conn.execute("DELETE FROM feeds WHERE id = ?1", params![dupe_id]);
    }

    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "primaryFeedId": primary_id,
            "deletedFeedIds": dupes,
            "mergedItemsCount": merged_items_count,
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/feeds/starter-packs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StarterFeed {
    title: &'static str,
    feed_url: &'static str,
    site_url: &'static str,
    description: &'static str,
    editorial_type: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StarterPack {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    category: &'static str,
    icon: &'static str,
    feeds: Vec<StarterFeed>,
}

fn starter_packs() -> Vec<StarterPack> {
    vec![
        StarterPack {
            id: "tech-engineering",
            name: "Technology & Engineering",
            description: "Deep technical essays, systems architecture, and computing culture.",
            category: "Technology",
            icon: "Cpu",
            feeds: vec![
                StarterFeed {
                    title: "Ars Technica",
                    feed_url: "https://feeds.arstechnica.com/arstechnica/index",
                    site_url: "https://arstechnica.com",
                    description: "Original news and reviews, analysis of tech trends, and expert advice.",
                    editorial_type: "news",
                },
                StarterFeed {
                    title: "Simon Willison's Weblog",
                    feed_url: "https://simonwillison.net/atom/entries/",
                    site_url: "https://simonwillison.net",
                    description: "Notes, links, and essays on software engineering, LLMs, and open source.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "tonsky.me",
                    feed_url: "https://tonsky.me/blog/atom.xml",
                    site_url: "https://tonsky.me",
                    description: "Nikita Prokopov on UI, typography, Clojure, and software craftsmanship.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "The Verge",
                    feed_url: "https://www.theverge.com/rss/index.xml",
                    site_url: "https://www.theverge.com",
                    description: "Technology news, reviews, and cultural reporting.",
                    editorial_type: "news",
                },
                StarterFeed {
                    title: "Hacker News (Frontpage)",
                    feed_url: "https://news.ycombinator.com/rss",
                    site_url: "https://news.ycombinator.com",
                    description: "Top community-voted technology discussions and breaking computer science links.",
                    editorial_type: "community",
                },
            ],
        },
        StarterPack {
            id: "ai-machine-learning",
            name: "AI & Machine Learning",
            description: "Frontier model architectures, alignment, research synthesis, and autonomous agents.",
            category: "Technology",
            icon: "Sparkles",
            feeds: vec![
                StarterFeed {
                    title: "Lil'Log (Lilian Weng)",
                    feed_url: "https://lilianweng.github.io/index.xml",
                    site_url: "https://lilianweng.github.io",
                    description: "Exhaustive, rigorous deep dives into neural network architectures and agents.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "Chip Huyen",
                    feed_url: "https://huyenchip.com/feed.xml",
                    site_url: "https://huyenchip.com",
                    description: "Production machine learning systems, evaluation, and AI engineering.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "Sebastian Raschka (Ahead of AI)",
                    feed_url: "https://magazine.sebastianraschka.com/feed",
                    site_url: "https://magazine.sebastianraschka.com",
                    description: "Hands-on machine learning research breakdown and architecture analysis.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "Import AI (Jack Clark)",
                    feed_url: "https://importai.substack.com/feed",
                    site_url: "https://importai.substack.com",
                    description: "Weekly newsletter on the technical frontiers and geopolitical policy of AI.",
                    editorial_type: "independent",
                },
            ],
        },
        StarterPack {
            id: "cybersecurity-cti",
            name: "Cybersecurity & CTI",
            description: "Threat intelligence, vulnerability analysis, offensive security, and privacy.",
            category: "Cybersecurity",
            icon: "ShieldAlert",
            feeds: vec![
                StarterFeed {
                    title: "Krebs on Security",
                    feed_url: "https://krebsonsecurity.com/feed/",
                    site_url: "https://krebsonsecurity.com",
                    description: "In-depth investigative reporting on cybercrime and national security.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "Schneier on Security",
                    feed_url: "https://www.schneier.com/feed/atom/",
                    site_url: "https://www.schneier.com",
                    description: "Bruce Schneier's essays on cryptography, policy, and computer security.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "BleepingComputer",
                    feed_url: "https://www.bleepingcomputer.com/feed/",
                    site_url: "https://www.bleepingcomputer.com",
                    description: "Fast-breaking cybersecurity news, ransomware telemetry, and vulnerability bulletins.",
                    editorial_type: "news",
                },
                StarterFeed {
                    title: "Unsupervised Learning (Daniel Miessler)",
                    feed_url: "https://danielmiessler.com/feed",
                    site_url: "https://danielmiessler.com",
                    description: "Security, AI, and technology analysis curated for modern practitioners.",
                    editorial_type: "independent",
                },
            ],
        },
        StarterPack {
            id: "world-economy",
            name: "World & Economy",
            description: "Global business, macroeconomics, tech strategy, and geopolitics.",
            category: "World & Economy",
            icon: "Globe",
            feeds: vec![
                StarterFeed {
                    title: "Stratechery (Ben Thompson)",
                    feed_url: "https://stratechery.com/feed/",
                    site_url: "https://stratechery.com",
                    description: "Analysis of the business, strategy, and impact of technology and media.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "Marginal Revolution",
                    feed_url: "https://marginalrevolution.com/feed",
                    site_url: "https://marginalrevolution.com",
                    description: "Tyler Cowen and Alex Tabarrok on economics, books, markets, and ideas.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "Financial Times Alphaville",
                    feed_url: "https://www.ft.com/alphaville?format=rss",
                    site_url: "https://www.ft.com/alphaville",
                    description: "Sharp commentary and irreverent market intelligence on global finance.",
                    editorial_type: "news",
                },
            ],
        },
        StarterPack {
            id: "design-culture",
            name: "Design & Indie Web",
            description: "Art, typography, product design, and independent curation.",
            category: "Culture",
            icon: "Palette",
            feeds: vec![
                StarterFeed {
                    title: "kottke.org",
                    feed_url: "https://feeds.kottke.org/main",
                    site_url: "https://kottke.org",
                    description: "One of the oldest blogs on the web, covering design, science, and visual art.",
                    editorial_type: "independent",
                },
                StarterFeed {
                    title: "Smashing Magazine",
                    feed_url: "https://www.smashingmagazine.com/feed/",
                    site_url: "https://www.smashingmagazine.com",
                    description: "Practical editorial for web designers and frontend engineers.",
                    editorial_type: "news",
                },
                StarterFeed {
                    title: "Dense Discovery",
                    feed_url: "https://www.densediscovery.com/feed.xml",
                    site_url: "https://www.densediscovery.com",
                    description: "Curated inspiration at the intersection of design, sustainability, and tech.",
                    editorial_type: "independent",
                },
            ],
        },
    ]
}

async fn get_starter_packs() -> Response {
    (
        StatusCode::OK,
        Json(json!({ "success": true, "packs": starter_packs() })),
    )
        .into_response()
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StarterPackPostRequest {
    pub pack_ids: Option<Vec<String>>,
}

async fn post_starter_packs(
    State(state): State<AppState>,
    Json(body): Json<StarterPackPostRequest>,
) -> Response {
    let pack_ids = body.pack_ids.unwrap_or_default();
    if pack_ids.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "packIds array is required" })),
        )
            .into_response();
    }

    let selected: Vec<StarterPack> = starter_packs()
        .into_iter()
        .filter(|p| pack_ids.iter().any(|id| id == p.id))
        .collect();

    if selected.is_empty() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "No matching starter packs found" })),
        )
            .into_response();
    }

    let mut added_count = 0usize;
    let mut skipped_count = 0usize;
    let mut added_feeds: Vec<Value> = Vec::new();

    for pack in selected {
        for item in pack.feeds {
            if let Ok(Some(_)) = state.db.find_feed_by_url(item.feed_url) {
                skipped_count += 1;
                continue;
            }
            if let Ok(feed) = state.db.insert_feed(
                item.title,
                item.feed_url,
                Some(item.site_url),
                pack.category,
                "rss",
                item.editorial_type,
                false,
                false,
            ) {
                added_count += 1;
                added_feeds.push(json!({ "id": feed.id, "title": feed.title }));
            }
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "addedCount": added_count,
            "skippedCount": skipped_count,
            "addedFeeds": added_feeds,
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/feeds/batch-hydrate
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BatchHydrateQuery {
    pub feed_id: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BatchHydrateBody {
    pub feed_id: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub unread_only: Option<bool>,
}

async fn get_batch_hydrate(
    State(state): State<AppState>,
    Query(q): Query<BatchHydrateQuery>,
) -> Response {
    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    let count: i64 = if let Some(ref fid) = q.feed_id {
        conn.query_row(
            "SELECT count(*) FROM feed_items fi INNER JOIN feeds f ON fi.feed_id = f.id WHERE fi.is_full_fetched = 0 AND (fi.media_type != 'video' OR fi.media_type IS NULL) AND fi.feed_id = ?1",
            params![fid],
            |r| r.get(0),
        )
        .unwrap_or(0)
    } else {
        conn.query_row(
            "SELECT count(*) FROM feed_items fi INNER JOIN feeds f ON fi.feed_id = f.id WHERE fi.is_full_fetched = 0 AND (fi.media_type != 'video' OR fi.media_type IS NULL) AND f.auto_full_fetch = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
    };

    (StatusCode::OK, Json(json!({ "pendingCount": count }))).into_response()
}

async fn post_batch_hydrate(
    State(state): State<AppState>,
    body: Option<Json<BatchHydrateBody>>,
) -> Response {
    let req = body.map(|b| b.0).unwrap_or_default();
    let limit = req.limit.unwrap_or(50).clamp(1, 100);
    let offset = req.offset.unwrap_or(0).max(0);
    let unread_only = req.unread_only.unwrap_or(false);

    let targets: Vec<(String, String)> = {
        let conn = match state.db.lock_conn() {
            Ok(c) => c,
            Err(e) => return err_500(e),
        };
        if let Some(ref fid) = req.feed_id {
            let sql = if unread_only {
                "SELECT fi.id, fi.url FROM feed_items fi WHERE fi.is_full_fetched = 0 AND fi.is_read = 0 AND (fi.media_type != 'video' OR fi.media_type IS NULL) AND fi.feed_id = ?1 ORDER BY fi.published_at DESC LIMIT ?2 OFFSET ?3"
            } else {
                "SELECT fi.id, fi.url FROM feed_items fi WHERE fi.is_full_fetched = 0 AND (fi.media_type != 'video' OR fi.media_type IS NULL) AND fi.feed_id = ?1 ORDER BY fi.is_read ASC, fi.published_at DESC LIMIT ?2 OFFSET ?3"
            };
            conn.prepare(sql)
                .and_then(|mut s| {
                    let m = s.query_map(params![fid, limit, offset], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?;
                    Ok(m.filter_map(Result::ok).collect())
                })
                .unwrap_or_default()
        } else {
            let sql = if unread_only {
                "SELECT fi.id, fi.url FROM feed_items fi INNER JOIN feeds f ON fi.feed_id = f.id WHERE fi.is_full_fetched = 0 AND fi.is_read = 0 AND (fi.media_type != 'video' OR fi.media_type IS NULL) AND f.auto_full_fetch = 1 ORDER BY fi.published_at DESC LIMIT ?1 OFFSET ?2"
            } else {
                "SELECT fi.id, fi.url FROM feed_items fi INNER JOIN feeds f ON fi.feed_id = f.id WHERE fi.is_full_fetched = 0 AND (fi.media_type != 'video' OR fi.media_type IS NULL) AND f.auto_full_fetch = 1 ORDER BY fi.is_read ASC, fi.published_at DESC LIMIT ?1 OFFSET ?2"
            };
            conn.prepare(sql)
                .and_then(|mut s| {
                    let m = s.query_map(params![limit, offset], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?;
                    Ok(m.filter_map(Result::ok).collect())
                })
                .unwrap_or_default()
        }
    };

    let attempted = targets.len();
    let mut hydrated = 0usize;
    let mut failed = 0usize;

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
    let mut join_set = tokio::task::JoinSet::new();

    for (id, url) in targets {
        let permit_sem = sem.clone();
        join_set.spawn(async move {
            let _permit = match permit_sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return (id, None),
            };
            let extracted = fetch_and_extract_article(&url).await;
            (id, extracted)
        });
    }

    while let Some(res) = join_set.join_next().await {
        match res {
            Ok((id, Some(ext))) => {
                if let Ok(conn) = state.db.lock_conn() {
                    if conn
                        .execute(
                            "UPDATE feed_items SET full_content_html = ?1, full_content_markdown = ?2, is_full_fetched = 1 WHERE id = ?3",
                            params![ext.content_html, ext.content_markdown, id],
                        )
                        .is_ok()
                    {
                        hydrated += 1;
                    } else {
                        failed += 1;
                    }
                } else {
                    failed += 1;
                }
            }
            _ => failed += 1,
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "attempted": attempted,
            "hydrated": hydrated,
            "failed": failed,
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/items/mark-all-read
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarkAllReadRequest {
    pub feed_id: Option<String>,
    pub category: Option<String>,
}

async fn post_items_mark_all_read(
    State(state): State<AppState>,
    body: Option<Json<MarkAllReadRequest>>,
) -> Response {
    let req = body.map(|b| b.0).unwrap_or_default();
    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    let res = if let Some(ref fid) = req.feed_id.filter(|s| !s.trim().is_empty()) {
        conn.execute(
            "UPDATE feed_items SET is_read = 1 WHERE is_read = 0 AND feed_id = ?1",
            params![fid],
        )
    } else if let Some(ref cat) = req.category.filter(|s| !s.trim().is_empty()) {
        conn.execute(
            "UPDATE feed_items SET is_read = 1 WHERE is_read = 0 AND feed_id IN (SELECT id FROM feeds WHERE category = ?1)",
            params![cat],
        )
    } else {
        conn.execute("UPDATE feed_items SET is_read = 1 WHERE is_read = 0", [])
    };

    match res {
        Ok(marked) => (
            StatusCode::OK,
            Json(json!({ "success": true, "marked": marked })),
        )
            .into_response(),
        Err(e) => err_500(e),
    }
}

// ---------------------------------------------------------------------------
// /api/items/:id & /api/items/:id/google-docs
// ---------------------------------------------------------------------------

async fn get_item_by_id(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match state.db.get_item_by_id(&id) {
        Ok(Some(item)) => (StatusCode::OK, Json(json!({ "item": item }))).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Item not found" })),
        )
            .into_response(),
        Err(e) => err_500(e),
    }
}

async fn post_item_google_docs(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let item = match state.db.get_item_by_id(&id) {
        Ok(Some(it)) => it,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "Item not found" })),
            )
                .into_response()
        }
        Err(e) => return err_500(e),
    };

    let oauth_token = std::env::var("GOOGLE_OAUTH_ACCESS_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let Some(token) = oauth_token else {
        let encoded_title: String = url::form_urlencoded::byte_serialize(item.title.as_bytes()).collect();
        return (
            StatusCode::OK,
            Json(json!({
                "success": true,
                "docId": "draft-pending-auth",
                "docUrl": format!("https://docs.google.com/document/create?title={encoded_title}"),
            })),
        )
            .into_response();
    };

    let client = reqwest::Client::new();
    let create_res = match client
        .post("https://docs.googleapis.com/v1/documents")
        .bearer_auth(&token)
        .json(&json!({ "title": item.title }))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => return err_500(format!("Google Docs create failed: HTTP {}", r.status())),
        Err(e) => return err_500(format!("Google Docs network error: {e}")),
    };

    let created: Value = match create_res.json().await {
        Ok(v) => v,
        Err(e) => return err_500(format!("Invalid Google Docs response: {e}")),
    };
    let Some(doc_id) = created.get("documentId").and_then(|v| v.as_str()) else {
        return err_500("Google Docs response missing documentId");
    };

    let body_md = item
        .full_content_markdown
        .as_deref()
        .or(item.snippet.as_deref())
        .unwrap_or("No content");
    let text_body = format!(
        "Title: {}\nSource: {}\nAuthor: {}\nDate: {}\n\n---\n\n{}",
        item.title,
        item.url,
        item.author.as_deref().unwrap_or("Unknown"),
        Utc::now().format("%Y-%m-%d"),
        body_md
    );

    let _ = client
        .post(format!(
            "https://docs.googleapis.com/v1/documents/{doc_id}:batchUpdate"
        ))
        .bearer_auth(&token)
        .json(&json!({
            "requests": [{
                "insertText": {
                    "location": { "index": 1 },
                    "text": text_body
                }
            }]
        }))
        .send()
        .await;

    let _ = state.db.record_reading_session(
        if item.feed_id.is_some() { "feed_item" } else { "reading_list" },
        &item.id,
        item.feed_id.as_deref(),
        0,
        body_md.split_whitespace().count() as i64,
        "google_docs",
    );

    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "docId": doc_id,
            "docUrl": format!("https://docs.google.com/document/d/{doc_id}/edit"),
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/items/:id/hydrate
// ---------------------------------------------------------------------------

async fn post_item_hydrate(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    type FeedItemTarget = (String, String, Option<String>, Option<String>, Option<String>);
    let fi_opt: Option<FeedItemTarget> = {
        let conn = match state.db.lock_conn() {
            Ok(c) => c,
            Err(e) => return err_500(e),
        };
        conn.query_row(
            "SELECT title, url, feed_id, full_content_markdown, video_id FROM feed_items WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .ok()
        .flatten()
    };

    if let Some((title, url, feed_id, existing_md, _video_id)) = fi_opt {
        let extracted = fetch_and_extract_article(&url).await;

        let Some(ext) = extracted else {
            if let Some(md) = existing_md.filter(|m| m.trim().len() >= 100) {
                let html = format!("<p>{}</p>", md.replace('\n', "</p><p>"));
                return (
                    StatusCode::OK,
                    Json(json!({
                        "success": true,
                        "title": title,
                        "contentMarkdown": md,
                        "contentHtml": html,
                        "feedId": feed_id,
                    })),
                )
                    .into_response();
            }
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "error": "Could not extract readable article content",
                    "details": "Origin returned insufficient body text or blocked automated extraction.",
                })),
            )
                .into_response();
        };

        let (feed_title, auto_full) = {
            let conn = match state.db.lock_conn() {
                Ok(c) => c,
                Err(e) => return err_500(e),
            };
            let _ = conn.execute(
                "UPDATE feed_items SET full_content_html = ?1, full_content_markdown = ?2, is_full_fetched = 1 WHERE id = ?3",
                params![ext.content_html, ext.content_markdown, id],
            );
            if let Some(ref fid) = feed_id {
                conn.query_row(
                    "SELECT title, coalesce(auto_full_fetch, 0) FROM feeds WHERE id = ?1",
                    params![fid],
                    |r| Ok((r.get::<_, String>(0).ok(), r.get::<_, i64>(1).unwrap_or(0) != 0)),
                )
                .unwrap_or((None, false))
            } else {
                (None, false)
            }
        };

        return (
            StatusCode::OK,
            Json(json!({
                "success": true,
                "title": ext.title,
                "contentMarkdown": ext.content_markdown,
                "contentHtml": ext.content_html,
                "feedId": feed_id,
                "feedTitle": feed_title,
                "autoFullFetch": auto_full,
            })),
        )
            .into_response();
    }

    let rl_opt: Option<(String, Option<String>)> = {
        let conn = match state.db.lock_conn() {
            Ok(c) => c,
            Err(e) => return err_500(e),
        };
        conn.query_row(
            "SELECT url, source_context FROM reading_list WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten()
    };

    if let Some((url, source_context)) = rl_opt {
        let extracted = match safe_fetch(&url, None, 5, Duration::from_secs(12)).await {
            Ok(resp) if (200..300).contains(&resp.status) => {
                let html = String::from_utf8_lossy(&resp.body);
                extract_from_html(&html, Some(&resp.final_url))
            }
            _ => None,
        };

        let Some(ext) = extracted else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({ "error": "Could not extract readable article content" })),
            )
                .into_response();
        };

        if let Ok(conn) = state.db.lock_conn() {
            let _ = conn.execute(
                "UPDATE reading_list SET full_content_html = ?1, full_content_markdown = ?2 WHERE id = ?3",
                params![ext.content_html, ext.content_markdown, id],
            );
        }

        return (
            StatusCode::OK,
            Json(json!({
                "success": true,
                "title": ext.title,
                "contentMarkdown": ext.content_markdown,
                "contentHtml": ext.content_html,
                "feedId": null,
                "feedTitle": source_context.unwrap_or_else(|| "Research Inbox".to_string()),
                "autoFullFetch": false,
            })),
        )
            .into_response();
    }

    (StatusCode::NOT_FOUND, Json(json!({ "error": "Item not found" }))).into_response()
}

// ---------------------------------------------------------------------------
// /api/items/:id/markdown & /api/items/:id/obsidian
// ---------------------------------------------------------------------------

struct ExportItemData {
    title: String,
    url: String,
    author: Option<String>,
    published_at: Option<i64>,
    feed_title: Option<String>,
    feed_category: Option<String>,
    editorial_type: String,
    origin_type: String,
    markdown: String,
    user_notes: Option<String>,
    tags_raw: Option<String>,
}

fn load_export_item(state: &AppState, id: &str) -> Option<ExportItemData> {
    let conn = state.db.lock_conn().ok()?;

    let fi = conn
        .query_row(
            r#"
            SELECT fi.title, fi.url, fi.author, fi.published_at,
                   f.title, f.category, coalesce(f.editorial_type, 'independent'),
                   coalesce(fi.media_type, 'article'),
                   fi.full_content_markdown, fi.full_content_html, fi.snippet,
                   fi.user_notes, fi.tags
            FROM feed_items fi
            LEFT JOIN feeds f ON fi.feed_id = f.id
            WHERE fi.id = ?1
            "#,
            params![id],
            |r| {
                let md: Option<String> = r.get(8)?;
                let html: Option<String> = r.get(9)?;
                let snippet: Option<String> = r.get(10)?;
                let media_type: String = r.get(7)?;
                let resolved_md = md
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| html.as_deref().map(html_to_gfm_markdown))
                    .or(snippet)
                    .unwrap_or_else(|| "No content extracted.".to_string());
                Ok(ExportItemData {
                    title: r.get(0)?,
                    url: r.get(1)?,
                    author: r.get(2)?,
                    published_at: r.get(3)?,
                    feed_title: r.get(4)?,
                    feed_category: r.get(5)?,
                    editorial_type: r.get(6)?,
                    origin_type: if media_type == "video" {
                        "youtube".to_string()
                    } else {
                        "rss".to_string()
                    },
                    markdown: resolved_md,
                    user_notes: r.get(11)?,
                    tags_raw: r.get(12)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten();

    if fi.is_some() {
        return fi;
    }

    conn.query_row(
        "SELECT title, url, created_at, source_context, full_content_markdown, full_content_html, user_notes, tags FROM reading_list WHERE id = ?1",
        params![id],
        |r| {
            let md: Option<String> = r.get(4)?;
            let html: Option<String> = r.get(5)?;
            let resolved_md = md
                .filter(|s| !s.trim().is_empty())
                .or_else(|| html.as_deref().map(html_to_gfm_markdown))
                .unwrap_or_else(|| "No content extracted.".to_string());
            Ok(ExportItemData {
                title: r.get(0)?,
                url: r.get(1)?,
                author: None,
                published_at: r.get(2)?,
                feed_title: r.get(3)?,
                feed_category: None,
                editorial_type: "independent".to_string(),
                origin_type: "newsletter_link".to_string(),
                markdown: resolved_md,
                user_notes: r.get(6)?,
                tags_raw: r.get(7)?,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

fn render_obsidian_markdown(
    item: &ExportItemData,
    override_notes: Option<&str>,
    override_tags: Option<&[String]>,
) -> String {
    let mut tags = vec!["literature-note".to_string(), item.origin_type.clone()];
    if let Some(ref cat) = item.feed_category {
        let slug = NON_ALNUM_RE
            .replace_all(&cat.to_lowercase(), "-")
            .into_owned();
        if !slug.is_empty() {
            tags.push(slug);
        }
    }
    if let Some(ref raw) = item.tags_raw {
        for t in raw.split(',').map(|s| s.trim().to_lowercase()) {
            if !t.is_empty() {
                tags.push(t);
            }
        }
    }
    if let Some(extra) = override_tags {
        for t in extra {
            let trimmed = t.trim().to_lowercase();
            if !trimmed.is_empty() {
                tags.push(trimmed);
            }
        }
    }

    let mut fm = vec![
        "---".to_string(),
        format!("title: \"{}\"", item.title.replace('"', "\\\"")),
        format!("source: \"{}\"", item.url),
        format!(
            "author: \"{}\"",
            item.author.as_deref().unwrap_or("Unknown").replace('"', "\\\"")
        ),
        format!("date_saved: \"{}\"", Utc::now().to_rfc3339()),
    ];
    if let Some(ts) = item.published_at {
        fm.push(format!("date_published: \"{}\"", iso_from_ts(ts)));
    }
    if let Some(ref ft) = item.feed_title {
        fm.push(format!("feed: \"{}\"", ft.replace('"', "\\\"")));
    }
    fm.push(format!("origin_type: \"{}\"", item.origin_type));
    fm.push(format!("editorial_type: \"{}\"", item.editorial_type));
    fm.push("tags:".to_string());
    for t in &tags {
        fm.push(format!("  - {t}"));
    }
    fm.push("status: \"to-review\"".to_string());
    fm.push("---".to_string());
    fm.push(String::new());

    let notes = override_notes.or(item.user_notes.as_deref());
    let notes_callout = match notes.map(str::trim).filter(|s| !s.is_empty()) {
        Some(n) => {
            let quoted = n
                .lines()
                .map(|l| format!("> {l}"))
                .collect::<Vec<_>>()
                .join("\n");
            format!("> [!NOTE] 🧠 Personal Synthesis & Takeaways\n{quoted}\n\n")
        }
        None => String::new(),
    };

    let clean_md = clean_article_markdown(&item.markdown);
    format!(
        "{}# {}\n\n{}**Source:** [{}]({})\n\n{}\n",
        fm.join("\n"),
        item.title,
        notes_callout,
        item.url,
        item.url,
        clean_md
    )
}

async fn get_item_markdown(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let Some(item) = load_export_item(&state, &id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "Item not found" }))).into_response();
    };

    let safe_title = sanitize_filename(&item.title);
    let content = render_obsidian_markdown(&item, None, None);

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/markdown; charset=utf-8".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{safe_title}.md\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        content,
    )
        .into_response()
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianExportRequest {
    pub subfolder: Option<String>,
    pub user_notes: Option<String>,
    pub tags: Option<Vec<String>>,
}

async fn post_item_obsidian(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<ObsidianExportRequest>>,
) -> Response {
    let Some(item) = load_export_item(&state, &id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "Item not found" }))).into_response();
    };

    let vault_path = std::env::var("OBSIDIAN_VAULT_PATH")
        .ok()
        .filter(|p| !p.trim().is_empty() && Path::new(p).exists());

    let Some(vault_root) = vault_path else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "OBSIDIAN_VAULT_NOT_MOUNTED: Configure OBSIDIAN_VAULT_PATH or download Markdown directly.",
                "code": "VAULT_NOT_MOUNTED",
            })),
        )
            .into_response();
    };

    let req = body.map(|b| b.0).unwrap_or_default();
    let subfolder = req
        .subfolder
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "01 - Inbox/Synapse".to_string());

    let target_dir = Path::new(&vault_root).join(&subfolder);
    if let Err(e) = std::fs::create_dir_all(&target_dir) {
        return err_500(e);
    }

    let safe_title = sanitize_filename(&item.title);
    let file_path = target_dir.join(format!("{safe_title}.md"));
    let content = render_obsidian_markdown(
        &item,
        req.user_notes.as_deref(),
        req.tags.as_deref(),
    );

    if let Err(e) = std::fs::write(&file_path, content) {
        return err_500(e);
    }

    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "filePath": file_path.to_string_lossy(),
            "imagesSaved": 0,
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::build_router;
    use crate::db::SynapseDb;
    use std::sync::Arc;
    use std::time::Instant;
    use tokio::net::TcpListener;
    use tokio::sync::RwLock;

    #[tokio::test]
    async fn feeds_and_items_subroutes_full_parity_test() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");

        let db = SynapseDb::open_in_memory().unwrap();
        let state = AppState {
            db,
            started_at: Instant::now(),
            version: "0.1.0".to_string(),
            sync_telemetry: Arc::new(RwLock::new(None)),
        };

        let app = build_router(state);
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = reqwest::Client::new();

        // 1. Starter packs GET & POST
        let sp: Value = client
            .get(format!("{base}/api/feeds/starter-packs"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(sp["packs"].as_array().unwrap().len(), 5);

        let sp_post: Value = client
            .post(format!("{base}/api/feeds/starter-packs"))
            .json(&json!({ "packIds": ["world-economy"] }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(sp_post["addedCount"], 3);

        // 2. Seed a feed with 1 item via POST /api/feeds
        let rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>SubRoute Feed</title><item><guid>sr-1</guid><title>Rust Parity Test</title><link>https://parity.example.org/p1</link><description>Detailed body text for markdown export.</description></item></channel></rss>"#;
        let created: Value = client
            .post(format!("{base}/api/feeds"))
            .json(&json!({
                "feedUrl": "https://parity.example.org/rss.xml",
                "category": "Tech",
                "rawXml": rss
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let feed_id = created["feed"]["id"].as_str().unwrap().to_string();

        // 3. GET / PATCH /api/feeds/:id
        let f_get: Value = client
            .get(format!("{base}/api/feeds/{feed_id}"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(f_get["items"].as_array().unwrap().len(), 1);
        let item_id = f_get["items"][0]["id"].as_str().unwrap().to_string();

        let f_patch: Value = client
            .patch(format!("{base}/api/feeds/{feed_id}"))
            .json(&json!({ "isMuted": true, "category": "Engineering" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(f_patch["success"], true);

        // 4. POST /api/feeds/:id/check on muted feed
        let f_check: Value = client
            .post(format!("{base}/api/feeds/{feed_id}/check"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(f_check["healthy"], true);

        // 5. GET /api/items/:id/markdown
        let md = client
            .get(format!("{base}/api/items/{item_id}/markdown"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(md.contains("title: \"Rust Parity Test\""));
        assert!(md.contains("origin_type: \"rss\""));

        // 6. POST /api/items/mark-all-read
        let mar: Value = client
            .post(format!("{base}/api/items/mark-all-read"))
            .json(&json!({ "feedId": feed_id }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(mar["marked"], 1);

        // 7. GET /api/feeds/audit, /api/feeds/duplicates, /api/feeds/batch-hydrate, /api/feeds/sync-all
        let audit: Value = client
            .get(format!("{base}/api/feeds/audit"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(audit["summary"]["mutedCount"], 1);

        let dupes: Value = client
            .get(format!("{base}/api/feeds/duplicates"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(dupes["totalDuplicates"], 0);

        let bh: Value = client
            .get(format!("{base}/api/feeds/batch-hydrate"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(bh["pendingCount"].as_i64().is_some());

        let sa: Value = client
            .get(format!("{base}/api/feeds/sync-all"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(sa["inProgress"], false);

        // 8. DELETE /api/feeds/:id
        let del: Value = client
            .delete(format!("{base}/api/feeds/{feed_id}"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(del["success"], true);
    }
}

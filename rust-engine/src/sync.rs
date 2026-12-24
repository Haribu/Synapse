use crate::db::SynapseDb;
use crate::extractor::fetch_and_extract_article;
use crate::feed_parser::{classify_http_feed_response, FeedFetchOutcome};
use crate::logger::write_log;
use crate::ssrf::{safe_fetch, SafeFetchResponse, SsrfError};
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, IF_MODIFIED_SINCE, IF_NONE_MATCH};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{RwLock, Semaphore};

const RSS_CADENCE_SECS: i64 = 25 * 60;
const YOUTUBE_CADENCE_SECS: i64 = 2 * 60 * 60;
const YOUTUBE_POOL_CONCURRENCY: usize = 1;
const YOUTUBE_POLITE_DELAY_MS: u64 = 750;
const MAX_YOUTUBE_PER_TICK: usize = 18;
const FEED_FETCH_TIMEOUT: Duration = Duration::from_secs(20);
const FEED_RETRY_BACKOFFS_MS: [u64; 2] = [1200, 3000];

pub fn is_retryable_http_status(status: u16) -> bool {
    matches!(status, 502 | 503 | 504)
}

pub fn is_retryable_ssrf_error(err: &SsrfError) -> bool {
    matches!(err, SsrfError::HttpError(_) | SsrfError::DnsFailed(_, _))
}

async fn fetch_feed_with_retry(
    target_url: &str,
    headers: &HeaderMap,
) -> Result<SafeFetchResponse, SsrfError> {
    let max_attempts = FEED_RETRY_BACKOFFS_MS.len() + 1;
    for attempt in 0..max_attempts {
        match safe_fetch(target_url, Some(headers.clone()), 5, FEED_FETCH_TIMEOUT).await {
            Ok(resp) => {
                if is_retryable_http_status(resp.status) && attempt < FEED_RETRY_BACKOFFS_MS.len() {
                    let jitter = (attempt as u64 + 1) * 173 % 400;
                    tokio::time::sleep(Duration::from_millis(
                        FEED_RETRY_BACKOFFS_MS[attempt] + jitter,
                    ))
                    .await;
                    continue;
                }
                return Ok(resp);
            }
            Err(err) => {
                if is_retryable_ssrf_error(&err) && attempt < FEED_RETRY_BACKOFFS_MS.len() {
                    let jitter = (attempt as u64 + 1) * 211 % 400;
                    tokio::time::sleep(Duration::from_millis(
                        FEED_RETRY_BACKOFFS_MS[attempt] + jitter,
                    ))
                    .await;
                    continue;
                }
                return Err(err);
            }
        }
    }
    unreachable!("loop always returns on final attempt")
}

/// Selects at most `max_per_tick` due YouTube feeds, prioritizing never-fetched and oldest-fetched
/// feeds first so polling spreads smoothly across ticks instead of bursting all 90 feeds at once.
pub fn select_youtube_feeds_for_tick(
    mut due_yt: Vec<crate::db::FeedRecord>,
    max_per_tick: usize,
) -> (Vec<crate::db::FeedRecord>, usize) {
    due_yt.sort_by_key(|f| f.last_fetched_at.unwrap_or(i64::MIN));
    if due_yt.len() <= max_per_tick {
        return (due_yt, 0);
    }
    let deferred = due_yt.len() - max_per_tick;
    due_yt.truncate(max_per_tick);
    (due_yt, deferred)
}

pub fn is_youtube_feed(feed_type: &str, feed_url: &str) -> bool {
    feed_type.eq_ignore_ascii_case("youtube")
        || feed_url.contains("youtube.com/feeds/videos.xml")
        || feed_url.contains("youtu.be/")
}

pub fn is_feed_due(is_youtube: bool, last_fetched_at: Option<i64>, now_ts: i64) -> bool {
    let Some(raw_ts) = last_fetched_at else {
        return true;
    };
    let ts_secs = if raw_ts > 10_000_000_000 {
        raw_ts / 1000
    } else {
        raw_ts
    };
    let cadence = if is_youtube {
        YOUTUBE_CADENCE_SECS
    } else {
        RSS_CADENCE_SECS
    };
    now_ts.saturating_sub(ts_secs) >= cadence
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncFeedResult {
    pub feed_id: String,
    pub title: String,
    pub healthy: bool,
    pub status: String,
    pub new_items_count: usize,
    pub duration_ms: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBatchSummary {
    pub total_feeds: usize,
    pub healthy_count: usize,
    pub error_count: usize,
    pub new_articles_total: usize,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTelemetry {
    pub last_sync_at: String,
    pub duration_ms: u64,
    pub total_feeds: usize,
    pub healthy_count: usize,
    pub error_count: usize,
    pub new_articles_total: usize,
}

pub fn rewrite_legacy_feed_url(url: &str) -> String {
    match url.trim() {
        "http://www.marginalrevolution.com/marginalrevolution/index.rdf" => {
            "https://marginalrevolution.com/feed".to_string()
        }
        "http://feeds.trendmicro.com/TrendMicroSimplySecurity" => {
            "https://feeds.feedburner.com/TrendMicroSimplySecurity".to_string()
        }
        "http://feeds.feedburner.com/feed" => "https://grahamcluley.com/feed/".to_string(),
        other => other.to_string(),
    }
}

pub async fn sync_single_feed(db: SynapseDb, feed_id: String) -> SyncFeedResult {
    let started = Instant::now();
    let feed = match db.get_feed_by_id(&feed_id) {
        Ok(Some(f)) => f,
        Ok(None) => {
            return SyncFeedResult {
                feed_id,
                title: "Unknown".to_string(),
                healthy: false,
                status: "error".to_string(),
                new_items_count: 0,
                duration_ms: 0,
                error: Some("Feed not found".to_string()),
            }
        }
        Err(e) => {
            return SyncFeedResult {
                feed_id,
                title: "Unknown".to_string(),
                healthy: false,
                status: "error".to_string(),
                new_items_count: 0,
                duration_ms: 0,
                error: Some(e.to_string()),
            }
        }
    };

    if feed.is_muted {
        return SyncFeedResult {
            feed_id,
            title: feed.title,
            healthy: true,
            status: "not_modified".to_string(),
            new_items_count: 0,
            duration_ms: started.elapsed().as_millis() as u64,
            error: None,
        };
    }

    if feed.id == "synapse-welcome" || feed.feed_url.contains("synapse.local") {
        let _ = db.update_feed_sync_state(&feed.id, None, None, None, false);
        return SyncFeedResult {
            feed_id,
            title: feed.title,
            healthy: true,
            status: "not_modified".to_string(),
            new_items_count: 0,
            duration_ms: started.elapsed().as_millis() as u64,
            error: None,
        };
    }

    let target_url = rewrite_legacy_feed_url(&feed.feed_url);
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static(
            "application/rss+xml, application/atom+xml, application/feed+json, application/xml, text/xml;q=0.9, */*;q=0.8",
        ),
    );
    if let Some(ref etag) = feed.etag {
        if let Ok(hv) = HeaderValue::from_str(etag) {
            headers.insert(IF_NONE_MATCH, hv);
        }
    }
    if let Some(ref lm) = feed.last_modified {
        if let Ok(hv) = HeaderValue::from_str(lm) {
            headers.insert(IF_MODIFIED_SINCE, hv);
        }
    }

    let is_yt = is_youtube_feed(&feed.feed_type, &feed.feed_url);
    let fetched = match fetch_feed_with_retry(&target_url, &headers).await {
        Ok(resp) => resp,
        Err(e) => {
            let msg = e.to_string();
            let _ = db.update_feed_sync_state(&feed.id, None, None, Some(&msg), true);
            return SyncFeedResult {
                feed_id,
                title: feed.title,
                healthy: false,
                status: "error".to_string(),
                new_items_count: 0,
                duration_ms: started.elapsed().as_millis() as u64,
                error: Some(msg),
            };
        }
    };

    // Soft-defer YouTube HTTP 503 after retries so transient rate limits never poison error logs
    if is_yt && fetched.status == 503 {
        return SyncFeedResult {
            feed_id,
            title: feed.title,
            healthy: true,
            status: "deferred".to_string(),
            new_items_count: 0,
            duration_ms: started.elapsed().as_millis() as u64,
            error: None,
        };
    }

    let etag = fetched
        .headers
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let last_mod = fetched
        .headers
        .get("last-modified")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let retry_after = fetched
        .headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok());

    match classify_http_feed_response(
        fetched.status,
        &fetched.body,
        &fetched.final_url,
        retry_after,
        etag.clone(),
        last_mod.clone(),
        feed.error_count.max(0) as u32,
    ) {
        FeedFetchOutcome::NotModified => {
            let _ = db.update_feed_sync_state(&feed.id, etag.as_deref(), last_mod.as_deref(), None, false);
            if feed.auto_full_fetch {
                hydrate_pending_items_for_feed(&db, &feed.id, 25).await;
            }
            SyncFeedResult {
                feed_id,
                title: feed.title,
                healthy: true,
                status: "not_modified".to_string(),
                new_items_count: 0,
                duration_ms: started.elapsed().as_millis() as u64,
                error: None,
            }
        }
        FeedFetchOutcome::PaywalledOrRestricted { reason, .. } => {
            // Backlog Item #2: record descriptive status without runaway retry counter storm
            let _ = db.update_feed_sync_state(&feed.id, None, None, Some(&reason), false);
            SyncFeedResult {
                feed_id,
                title: feed.title,
                healthy: true,
                status: "paywalled_or_restricted".to_string(),
                new_items_count: 0,
                duration_ms: started.elapsed().as_millis() as u64,
                error: Some(reason),
            }
        }
        FeedFetchOutcome::RateLimited { retry_after_ms } => {
            let reason = format!("HTTP 429 rate-limited (backoff {retry_after_ms}ms)");
            let _ = db.update_feed_sync_state(&feed.id, None, None, Some(&reason), true);
            SyncFeedResult {
                feed_id,
                title: feed.title,
                healthy: false,
                status: "rate_limited".to_string(),
                new_items_count: 0,
                duration_ms: started.elapsed().as_millis() as u64,
                error: Some(reason),
            }
        }
        FeedFetchOutcome::Ok(parsed) => {
            let inserted = match db.ingest_parsed_items(&feed.id, &parsed.items, None) {
                Ok(n) => n,
                Err(e) => {
                    let msg = format!("DB ingest failed: {e}");
                    eprintln!("[synapse-rs] {msg} (feed={})", feed.title);
                    write_log(
                        &db,
                        "ERROR",
                        "SyncEngine",
                        &msg,
                        Some(&json!({ "feedId": feed.id, "feedTitle": feed.title })),
                    );
                    let _ = db.update_feed_sync_state(&feed.id, None, None, Some(&msg), true);
                    return SyncFeedResult {
                        feed_id,
                        title: feed.title,
                        healthy: false,
                        status: "error".to_string(),
                        new_items_count: 0,
                        duration_ms: started.elapsed().as_millis() as u64,
                        error: Some(msg),
                    };
                }
            };

            if feed.auto_full_fetch {
                hydrate_pending_items_for_feed(&db, &feed.id, 25).await;
            }

            let _ = db.update_feed_sync_state(
                &feed.id,
                etag.as_deref(),
                last_mod.as_deref(),
                None,
                false,
            );

            SyncFeedResult {
                feed_id,
                title: feed.title,
                healthy: true,
                status: "updated".to_string(),
                new_items_count: inserted,
                duration_ms: started.elapsed().as_millis() as u64,
                error: None,
            }
        }
        FeedFetchOutcome::DiscoveredAlternateFeed { feed_url } => {
            let note = format!("Discovered alternate feed URL: {feed_url}");
            let _ = db.update_feed_sync_state(&feed.id, None, None, Some(&note), false);
            SyncFeedResult {
                feed_id,
                title: feed.title,
                healthy: true,
                status: "discovered_alternate".to_string(),
                new_items_count: 0,
                duration_ms: started.elapsed().as_millis() as u64,
                error: Some(note),
            }
        }
        FeedFetchOutcome::Error(err) => {
            let _ = db.update_feed_sync_state(&feed.id, None, None, Some(&err), true);
            SyncFeedResult {
                feed_id,
                title: feed.title,
                healthy: false,
                status: "error".to_string(),
                new_items_count: 0,
                duration_ms: started.elapsed().as_millis() as u64,
                error: Some(err),
            }
        }
    }
}

/// Concurrently hydrates up to `limit` unhydrated articles (`is_full_fetched = 0`) for an
/// `auto_full_fetch` feed using browser-profile headers (Chrome -> Firefox fallback).
async fn hydrate_pending_items_for_feed(db: &SynapseDb, feed_id: &str, limit: usize) {
    let targets: Vec<(String, String)> = {
        let Ok(conn) = db.lock_conn() else {
            return;
        };
        conn.prepare(
            "SELECT id, url FROM feed_items WHERE feed_id = ?1 AND is_full_fetched = 0 AND (media_type != 'video' OR media_type IS NULL) ORDER BY is_read ASC, published_at DESC LIMIT ?2",
        )
        .and_then(|mut s| {
            let m = s.query_map(rusqlite::params![feed_id, limit as i64], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            Ok(m.filter_map(Result::ok).collect())
        })
        .unwrap_or_default()
    };

    if targets.is_empty() {
        return;
    }

    let sem = Arc::new(Semaphore::new(4));
    let mut join_set = tokio::task::JoinSet::new();
    for (item_id, url) in targets {
        let permit_sem = sem.clone();
        join_set.spawn(async move {
            let Ok(_permit) = permit_sem.acquire_owned().await else {
                return (item_id, None);
            };
            let extracted = fetch_and_extract_article(&url).await;
            (item_id, extracted)
        });
    }

    while let Some(res) = join_set.join_next().await {
        if let Ok((item_id, Some(ext))) = res {
            if let Ok(conn) = db.lock_conn() {
                let _ = conn.execute(
                    "UPDATE feed_items SET full_content_html = ?1, full_content_markdown = ?2, is_full_fetched = 1 WHERE id = ?3",
                    rusqlite::params![ext.content_html, ext.content_markdown, item_id],
                );
            }
        }
    }
}

pub async fn sync_all_feeds(
    db: SynapseDb,
    telemetry: Arc<RwLock<Option<SyncTelemetry>>>,
    concurrency: usize,
) -> SyncBatchSummary {
    sync_feeds_dual_pool(db, telemetry, concurrency, true).await
}

pub async fn sync_due_feeds(
    db: SynapseDb,
    telemetry: Arc<RwLock<Option<SyncTelemetry>>>,
    rss_concurrency: usize,
) -> SyncBatchSummary {
    sync_feeds_dual_pool(db, telemetry, rss_concurrency, false).await
}

async fn sync_feeds_dual_pool(
    db: SynapseDb,
    telemetry: Arc<RwLock<Option<SyncTelemetry>>>,
    rss_concurrency: usize,
    force_all: bool,
) -> SyncBatchSummary {
    let started = Instant::now();
    let now_ts = Utc::now().timestamp();
    let feeds = db.get_all_feed_records().unwrap_or_default();
    let total_feeds = feeds.len();

    let rss_sem = Arc::new(Semaphore::new(rss_concurrency.clamp(1, 8)));
    let yt_sem = Arc::new(Semaphore::new(YOUTUBE_POOL_CONCURRENCY));
    let yt_circuit_open = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::with_capacity(total_feeds);
    let mut skipped_fresh = 0usize;
    let mut deferred_yt = 0usize;
    let mut rss_polled = 0usize;
    let mut yt_polled = 0usize;
    let mut due_rss_feeds = Vec::new();
    let mut due_yt_feeds = Vec::new();

    for feed in feeds {
        let is_yt = is_youtube_feed(&feed.feed_type, &feed.feed_url);
        if !force_all && !feed.is_muted && !is_feed_due(is_yt, feed.last_fetched_at, now_ts) {
            skipped_fresh += 1;
            continue;
        }
        if is_yt {
            due_yt_feeds.push(feed);
        } else {
            due_rss_feeds.push(feed);
        }
    }

    let selected_yt = if force_all {
        due_yt_feeds
    } else {
        let (sel, def) = select_youtube_feeds_for_tick(due_yt_feeds, MAX_YOUTUBE_PER_TICK);
        deferred_yt += def;
        sel
    };

    for feed in due_rss_feeds {
        rss_polled += 1;
        let sem_clone = rss_sem.clone();
        let db_clone = db.clone();
        let fid = feed.id;
        handles.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire_owned().await.ok();
            sync_single_feed(db_clone, fid).await
        }));
    }

    for feed in selected_yt {
        yt_polled += 1;
        let sem_clone = yt_sem.clone();
        let breaker = yt_circuit_open.clone();
        let db_clone = db.clone();
        let fid = feed.id;
        let ftitle = feed.title;
        handles.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire_owned().await.ok();
            if breaker.load(Ordering::Relaxed) {
                return SyncFeedResult {
                    feed_id: fid,
                    title: ftitle,
                    healthy: true,
                    status: "deferred".to_string(),
                    new_items_count: 0,
                    duration_ms: 0,
                    error: None,
                };
            }
            let res = sync_single_feed(db_clone, fid).await;
            if res.status == "deferred" {
                breaker.store(true, Ordering::Relaxed);
            } else {
                let delay = if res.status == "not_modified" {
                    YOUTUBE_POLITE_DELAY_MS / 2
                } else {
                    YOUTUBE_POLITE_DELAY_MS
                };
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            res
        }));
    }

    let mut healthy_count = skipped_fresh + deferred_yt;
    let mut error_count = 0usize;
    let mut new_articles_total = 0usize;
    let mut error_buckets: HashMap<String, usize> = HashMap::new();

    for h in handles {
        if let Ok(res) = h.await {
            if res.healthy {
                healthy_count += 1;
            } else {
                error_count += 1;
                let reason = res
                    .error
                    .as_deref()
                    .unwrap_or("Unknown error")
                    .chars()
                    .take(80)
                    .collect::<String>();
                *error_buckets.entry(reason).or_insert(0) += 1;
            }
            new_articles_total += res.new_items_count;
        } else {
            error_count += 1;
            *error_buckets
                .entry("Task join panic".to_string())
                .or_insert(0) += 1;
        }
    }

    let mut top_errors: Vec<(String, usize)> = error_buckets.into_iter().collect();
    top_errors.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
    top_errors.truncate(5);

    let duration_ms = started.elapsed().as_millis() as u64;
    {
        let mut guard = telemetry.write().await;
        *guard = Some(SyncTelemetry {
            last_sync_at: Utc::now().to_rfc3339(),
            duration_ms,
            total_feeds,
            healthy_count,
            error_count,
            new_articles_total,
        });
    }

    let log_msg = format!(
        "Dual-pool sync ({}ms): {}/{} healthy (rss={}, yt={}, skipped_fresh={}), +{} new, {} errors",
        duration_ms,
        healthy_count,
        total_feeds,
        rss_polled,
        yt_polled,
        skipped_fresh,
        new_articles_total,
        error_count
    );
    eprintln!("[synapse-rs] {log_msg}");
    if !top_errors.is_empty() {
        for (err, count) in &top_errors {
            eprintln!("[synapse-rs]   └─ [{count}x] {err}");
        }
    }

    let top_err_json: Vec<_> = top_errors
        .iter()
        .map(|(reason, count)| json!({ "reason": reason, "count": count }))
        .collect();
    write_log(
        &db,
        if error_count > 0 { "WARN" } else { "SYNC" },
        "SyncEngine",
        &log_msg,
        Some(&json!({
            "durationMs": duration_ms,
            "totalFeeds": total_feeds,
            "healthyCount": healthy_count,
            "errorCount": error_count,
            "rssPolled": rss_polled,
            "ytPolled": yt_polled,
            "skippedFresh": skipped_fresh,
            "newArticlesTotal": new_articles_total,
            "topErrors": top_err_json,
        })),
    );

    SyncBatchSummary {
        total_feeds,
        healthy_count,
        error_count,
        new_articles_total,
        duration_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn muted_and_synthetic_local_feeds_skip_remote_io_and_aggregate_cleanly() {
        let db = SynapseDb::open_in_memory().unwrap();
        let f1 = db
            .insert_feed(
                "Muted Vendor Feed",
                "https://vendor.example.com/rss.xml",
                None,
                "Security",
                "rss",
                "vendor",
                false,
                true,
            )
            .unwrap();
        let f2 = db
            .insert_feed(
                "Synapse Welcome",
                "https://synapse.local/welcome.xml",
                None,
                "General",
                "rss",
                "official",
                false,
                false,
            )
            .unwrap();

        assert_eq!(
            rewrite_legacy_feed_url("http://feeds.feedburner.com/feed"),
            "https://grahamcluley.com/feed/"
        );

        let r1 = sync_single_feed(db.clone(), f1.id).await;
        assert!(r1.healthy);
        assert_eq!(r1.status, "not_modified");

        let r2 = sync_single_feed(db.clone(), f2.id).await;
        assert!(r2.healthy);

        let telemetry = Arc::new(RwLock::new(None));
        let summary = sync_all_feeds(db.clone(), telemetry.clone(), 4).await;
        assert_eq!(summary.total_feeds, 2);
        assert_eq!(summary.healthy_count, 2);
        assert_eq!(summary.error_count, 0);
        assert!(telemetry.read().await.is_some());

        // Verify dual-pool sync wrote telemetry to system_logs
        let logs = crate::logger::get_recent_logs(&db, 5);
        assert!(!logs.is_empty());
        assert_eq!(logs[0].tag, "SyncEngine");
    }

    #[test]
    fn dual_pool_cadence_separates_rss_25m_and_youtube_2h() {
        assert!(is_youtube_feed("youtube", "https://example.com/rss"));
        assert!(is_youtube_feed(
            "rss",
            "https://www.youtube.com/feeds/videos.xml?channel_id=UC123"
        ));
        assert!(!is_youtube_feed("rss", "https://krebsonsecurity.com/feed/"));

        let now = 1_800_000_000;
        // RSS: 20m ago not due, 26m ago due
        assert!(!is_feed_due(false, Some(now - 20 * 60), now));
        assert!(is_feed_due(false, Some(now - 26 * 60), now));
        // YouTube: 90m ago not due, 121m ago due
        assert!(!is_feed_due(true, Some(now - 90 * 60), now));
        assert!(is_feed_due(true, Some(now - 121 * 60), now));
        // Never fetched is always due
        assert!(is_feed_due(true, None, now));
    }

    #[test]
    fn youtube_tick_cap_selects_oldest_and_retry_predicate_is_selective() {
        let mk_feed = |id: &str, ts: Option<i64>| crate::db::FeedRecord {
            id: id.to_string(),
            title: id.to_string(),
            feed_url: format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}"),
            site_url: None,
            category: "YouTube".to_string(),
            feed_type: "youtube".to_string(),
            editorial_type: "independent".to_string(),
            auto_full_fetch: false,
            is_muted: false,
            is_audit_whitelisted: false,
            etag: None,
            last_modified: None,
            last_fetched_at: ts,
            error_count: 0,
            last_error: None,
            created_at: 0,
        };
        let due = vec![
            mk_feed("recent", Some(200)),
            mk_feed("never", None),
            mk_feed("oldest", Some(100)),
            mk_feed("mid", Some(150)),
        ];
        let (selected, deferred) = select_youtube_feeds_for_tick(due, 2);
        assert_eq!(deferred, 2);
        assert_eq!(selected[0].id, "never");
        assert_eq!(selected[1].id, "oldest");

        assert!(is_retryable_http_status(502));
        assert!(is_retryable_http_status(503));
        assert!(is_retryable_http_status(504));
        assert!(!is_retryable_http_status(403));
        assert!(!is_retryable_http_status(404));

        assert!(is_retryable_ssrf_error(&SsrfError::HttpError("reset".to_string())));
        assert!(is_retryable_ssrf_error(&SsrfError::DnsFailed(
            "example.com".to_string(),
            "timeout".to_string()
        )));
        assert!(!is_retryable_ssrf_error(&SsrfError::BlockedIp("127.0.0.1".to_string())));
    }
}

use crate::db::SynapseDb;
use crate::extractor::extract_from_html;
use crate::feed_parser::{classify_http_feed_response, FeedFetchOutcome};
use crate::ssrf::safe_fetch;
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, IF_MODIFIED_SINCE, IF_NONE_MATCH};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{RwLock, Semaphore};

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

    let fetched = match safe_fetch(&target_url, Some(headers), 5, Duration::from_secs(15)).await {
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
            let mut hydrated: HashMap<String, (String, String)> = HashMap::new();
            if feed.auto_full_fetch {
                for item in parsed.items.iter().take(5) {
                    if let Ok(art_resp) =
                        safe_fetch(&item.url, None, 5, Duration::from_secs(10)).await
                    {
                        if (200..300).contains(&art_resp.status) {
                            let html = String::from_utf8_lossy(&art_resp.body);
                            if let Some(ext) = extract_from_html(&html, Some(&art_resp.final_url)) {
                                hydrated.insert(
                                    item.guid.clone(),
                                    (ext.content_html, ext.content_markdown),
                                );
                            }
                        }
                    }
                }
            }

            let hyd_ref = if hydrated.is_empty() {
                None
            } else {
                Some(&hydrated)
            };
            let inserted = db
                .ingest_parsed_items(&feed.id, &parsed.items, hyd_ref)
                .unwrap_or(0);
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

pub async fn sync_all_feeds(
    db: SynapseDb,
    telemetry: Arc<RwLock<Option<SyncTelemetry>>>,
    concurrency: usize,
) -> SyncBatchSummary {
    let started = Instant::now();
    let feeds = db.get_all_feed_records().unwrap_or_default();
    let total_feeds = feeds.len();
    let sem = Arc::new(Semaphore::new(concurrency.max(1)));
    let mut handles = Vec::with_capacity(total_feeds);

    for feed in feeds {
        let sem_clone = sem.clone();
        let db_clone = db.clone();
        let fid = feed.id;
        handles.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire_owned().await.ok();
            sync_single_feed(db_clone, fid).await
        }));
    }

    let mut healthy_count = 0;
    let mut error_count = 0;
    let mut new_articles_total = 0;

    for h in handles {
        if let Ok(res) = h.await {
            if res.healthy {
                healthy_count += 1;
            } else {
                error_count += 1;
            }
            new_articles_total += res.new_items_count;
        } else {
            error_count += 1;
        }
    }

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
        let summary = sync_all_feeds(db, telemetry.clone(), 4).await;
        assert_eq!(summary.total_feeds, 2);
        assert_eq!(summary.healthy_count, 2);
        assert_eq!(summary.error_count, 0);
        assert!(telemetry.read().await.is_some());
    }
}

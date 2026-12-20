use crate::auth::auth_and_security_middleware;
use crate::cleaner::clean_url;
use crate::db::{ItemFilter, SynapseDb};
use crate::extractor::extract_from_html;
use crate::feed_parser::{discover_feed_url_from_html, parse_feed_bytes};
use crate::ssrf::{safe_fetch, safe_fetch_article, validate_safe_url};
use crate::sync::{is_youtube_feed, rewrite_legacy_feed_url, sync_all_feeds, SyncTelemetry};
use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
pub struct AppState {
    pub db: SynapseDb,
    pub started_at: Instant,
    pub version: String,
    pub sync_telemetry: Arc<RwLock<Option<SyncTelemetry>>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateFeedRequest {
    pub feed_url: String,
    pub title: Option<String>,
    pub site_url: Option<String>,
    pub category: Option<String>,
    pub editorial_type: Option<String>,
    pub auto_full_fetch: Option<bool>,
    pub raw_xml: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ItemsQueryParams {
    pub feed_id: Option<String>,
    pub category: Option<String>,
    pub unread_only: Option<bool>,
    pub starred_only: Option<bool>,
    pub work_only: Option<bool>,
    pub video_only: Option<bool>,
    pub text_only: Option<bool>,
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub summary: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReadingListQueryParams {
    pub summary: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchItemRequest {
    pub id: Option<String>,
    pub ids: Option<Vec<String>>,
    pub is_read: Option<bool>,
    pub is_starred: Option<bool>,
    pub is_work: Option<bool>,
    #[serde(default)]
    pub work_dispatched_at: Option<serde_json::Value>,
    pub user_notes: Option<String>,
    #[serde(default)]
    pub tags: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostStatsRequest {
    pub target_type: Option<String>,
    pub target_id: Option<String>,
    pub feed_id: Option<String>,
    pub duration_seconds: Option<i64>,
    pub word_count: Option<i64>,
    pub action: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertReadingListRequest {
    pub url: String,
    pub title: Option<String>,
    pub source_feed_item_id: Option<String>,
    pub source_context: Option<String>,
    pub full_content_html: Option<String>,
    pub full_content_markdown: Option<String>,
    pub is_work: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DeleteQueryParams {
    pub id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    pub concurrency: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractRequest {
    pub html: Option<String>,
    pub url: Option<String>,
}

pub fn build_router(state: AppState) -> Router {
    build_router_with_static(state, None)
}

pub fn build_router_with_static(state: AppState, static_dir: Option<&str>) -> Router {
    let mut router = Router::new()
        .route("/api/health", get(get_health))
        .route("/api/feeds", get(get_feeds).post(post_feeds))
        .route("/api/feeds/sync", post(post_feeds_sync))
        .route("/api/items", get(get_items).patch(patch_items))
        .route(
            "/api/reading-list",
            get(get_reading_list)
                .post(post_reading_list)
                .patch(patch_reading_list)
                .delete(delete_reading_list),
        )
        .route("/api/stats", get(get_stats).post(post_stats))
        .route("/api/extract", post(post_extract))
        .merge(crate::routes_extra::extra_routes())
        .merge(crate::routes_feeds_items::feeds_items_routes())
        .with_state(state);

    if let Some(dir) = static_dir.filter(|d| !d.trim().is_empty() && Path::new(d).exists()) {
        let index_path = Path::new(dir).join("index.html");
        let serve = ServeDir::new(dir).fallback(ServeFile::new(index_path));
        router = router.fallback_service(serve);
    }

    router
        .layer(middleware::from_fn(auth_and_security_middleware))
        .layer(CompressionLayer::new())
        .layer(CorsLayer::permissive())
}

async fn get_health(State(state): State<AppState>) -> Response {
    match state.db.health_check() {
        Ok(hygiene) => (
            StatusCode::OK,
            Json(json!({
                "status": "ok",
                "engine": "synapse-rs",
                "version": state.version,
                "uptime": state.started_at.elapsed().as_secs(),
                "db": "healthy",
                "hygiene": hygiene,
                "timestamp": Utc::now().to_rfc3339(),
            })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "status": "error", "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn get_feeds(State(state): State<AppState>) -> Response {
    match state.db.list_feeds() {
        Ok(feeds) => (StatusCode::OK, Json(json!({ "feeds": feeds }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn post_feeds(
    State(state): State<AppState>,
    Json(body): Json<CreateFeedRequest>,
) -> Response {
    let raw_url = body.feed_url.trim();
    if raw_url.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "feedUrl is required" })),
        )
            .into_response();
    }

    if !raw_url.contains("synapse.local") {
        if let Err(e) = validate_safe_url(raw_url) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    }

    let normalized_url = if raw_url.contains("synapse.local") {
        raw_url.to_string()
    } else {
        rewrite_legacy_feed_url(raw_url)
    };
    let mut effective_url = normalized_url.clone();

    if let Ok(Some(existing)) = state.db.find_feed_by_url(&effective_url) {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": format!("This feed is already subscribed as \"{}\".", existing.title),
                "collision": true,
                "existingFeed": existing,
                "feedId": existing.id,
            })),
        )
            .into_response();
    }

    let (resolved_title, resolved_site, parsed_items) = if let Some(ref xml) = body.raw_xml {
        match parse_feed_bytes(xml.as_bytes(), Some(&effective_url)) {
            Ok(p) => (
                body.title.clone().unwrap_or_else(|| {
                    if p.title.is_empty() {
                        effective_url.clone()
                    } else {
                        p.title
                    }
                }),
                body.site_url.clone().or(p.site_url),
                p.items,
            ),
            Err(e) => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response();
            }
        }
    } else if let Some(ref custom_title) = body.title {
        (custom_title.clone(), body.site_url.clone(), Vec::new())
    } else {
        match safe_fetch(&effective_url, None, 5, Duration::from_secs(12)).await {
            Ok(resp) if (200..300).contains(&resp.status) => {
                match parse_feed_bytes(&resp.body, Some(&resp.final_url)) {
                    Ok(p) => (
                        if p.title.is_empty() {
                            effective_url.clone()
                        } else {
                            p.title
                        },
                        p.site_url,
                        p.items,
                    ),
                    Err(first_err) => {
                        // Auto-discover <link rel="alternate" type="application/rss+xml|atom+xml"> from HTML homepages
                        let html = String::from_utf8_lossy(&resp.body);
                        if let Some(discovered) = discover_feed_url_from_html(&html, &resp.final_url) {
                            let discovered_norm = rewrite_legacy_feed_url(&discovered);
                            if let Ok(Some(existing)) = state.db.find_feed_by_url(&discovered_norm) {
                                return (
                                    StatusCode::CONFLICT,
                                    Json(json!({
                                        "error": format!("This feed is already subscribed as \"{}\".", existing.title),
                                        "collision": true,
                                        "existingFeed": existing,
                                        "feedId": existing.id,
                                    })),
                                )
                                    .into_response();
                            }
                            if let Ok(feed_resp) =
                                safe_fetch(&discovered_norm, None, 5, Duration::from_secs(12)).await
                            {
                                if (200..300).contains(&feed_resp.status) {
                                    if let Ok(p) =
                                        parse_feed_bytes(&feed_resp.body, Some(&feed_resp.final_url))
                                    {
                                        effective_url = discovered_norm;
                                        (
                                            if p.title.is_empty() {
                                                effective_url.clone()
                                            } else {
                                                p.title
                                            },
                                            p.site_url.or_else(|| Some(resp.final_url.clone())),
                                            p.items,
                                        )
                                    } else {
                                        return (
                                            StatusCode::BAD_REQUEST,
                                            Json(json!({ "error": first_err })),
                                        )
                                            .into_response();
                                    }
                                } else {
                                    return (
                                        StatusCode::BAD_GATEWAY,
                                        Json(json!({ "error": format!("Discovered feed returned HTTP {}", feed_resp.status) })),
                                    )
                                        .into_response();
                                }
                            } else {
                                return (
                                    StatusCode::BAD_REQUEST,
                                    Json(json!({ "error": first_err })),
                                )
                                    .into_response();
                            }
                        } else {
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({ "error": first_err })),
                            )
                                .into_response();
                        }
                    }
                }
            }
            Ok(resp) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({ "error": format!("Origin returned HTTP {}", resp.status) })),
                )
                    .into_response()
            }
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response()
            }
        }
    };

    let category = body.category.as_deref().unwrap_or("General");
    let editorial = body.editorial_type.as_deref().unwrap_or("independent");
    let feed_type = if is_youtube_feed("rss", &effective_url) {
        "youtube"
    } else {
        "rss"
    };
    let auto_full = body.auto_full_fetch.unwrap_or(feed_type != "youtube");

    match state.db.insert_feed(
        &resolved_title,
        &effective_url,
        resolved_site.as_deref(),
        category,
        feed_type,
        editorial,
        auto_full,
        false,
    ) {
        Ok(feed) => {
            let ingested = if !parsed_items.is_empty() {
                state
                    .db
                    .ingest_parsed_items(&feed.id, &parsed_items, None)
                    .unwrap_or(0)
            } else {
                0
            };
            (
                StatusCode::CREATED,
                Json(json!({
                    "feed": feed,
                    "ingestedItems": ingested,
                })),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn get_items(
    State(state): State<AppState>,
    Query(params): Query<ItemsQueryParams>,
) -> Response {
    let filter = ItemFilter {
        feed_id: params.feed_id,
        category: params.category,
        unread_only: params.unread_only.unwrap_or(false),
        starred_only: params.starred_only.unwrap_or(false),
        work_only: params.work_only.unwrap_or(false),
        video_only: params.video_only.unwrap_or(false),
        text_only: params.text_only.unwrap_or(false),
        q: params.q,
        limit: params.limit.unwrap_or(50),
        offset: params.offset.unwrap_or(0),
        summary: params.summary.unwrap_or(false),
    };

    match state.db.query_items(&filter) {
        Ok(items) => (StatusCode::OK, Json(json!({ "items": items }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn patch_items(
    State(state): State<AppState>,
    Json(body): Json<PatchItemRequest>,
) -> Response {
    let mut target_ids: Vec<String> = Vec::new();
    if let Some(ref list) = body.ids {
        for raw in list {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                target_ids.push(trimmed.to_string());
            }
        }
    }
    if target_ids.is_empty() {
        if let Some(ref single) = body.id {
            let trimmed = single.trim();
            if !trimmed.is_empty() {
                target_ids.push(trimmed.to_string());
            }
        }
    }
    if target_ids.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "id or ids is required" })),
        )
            .into_response();
    }

    let parsed_tags: Option<String> = body.tags.as_ref().and_then(|v| match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(arr) => {
            let parts: Vec<String> = arr
                .iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect();
            Some(parts.join(","))
        }
        _ => None,
    });

    let parsed_dispatched: Option<Option<i64>> = body.work_dispatched_at.as_ref().map(|v| match v {
        serde_json::Value::Null => None,
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => DateTime::parse_from_rfc3339(s)
            .map(|dt| dt.timestamp())
            .ok(),
        _ => None,
    });

    match state.db.update_items_batch(
        &target_ids,
        body.is_read,
        body.is_starred,
        body.is_work,
        parsed_dispatched,
        body.user_notes.as_deref(),
        parsed_tags.as_deref(),
    ) {
        Ok(touched) if touched > 0 => (
            StatusCode::OK,
            Json(json!({
                "success": true,
                "count": target_ids.len(),
                "id": target_ids[0],
            })),
        )
            .into_response(),
        Ok(_) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Item not found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn get_reading_list(
    State(state): State<AppState>,
    Query(params): Query<ReadingListQueryParams>,
) -> Response {
    match state.db.list_reading_list_with_mode(params.summary.unwrap_or(false)) {
        Ok(items) => (StatusCode::OK, Json(json!({ "items": items }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn post_reading_list(
    State(state): State<AppState>,
    Json(body): Json<UpsertReadingListRequest>,
) -> Response {
    let raw_url = body.url.trim();
    if raw_url.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "url is required" })),
        )
            .into_response();
    }
    if let Err(e) = validate_safe_url(raw_url) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    let cleaned_url = clean_url(raw_url);
    let mut title = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut full_html = body.full_content_html.clone();
    let mut full_md = body.full_content_markdown.clone();

    // Auto-extract readable content when saving an external URL without pre-supplied HTML
    if full_html.is_none() && full_md.is_none() && body.source_feed_item_id.is_none() {
        if let Ok(resp) = safe_fetch_article(&cleaned_url, 5, Duration::from_secs(10)).await {
            if (200..300).contains(&resp.status) {
                let html = String::from_utf8_lossy(&resp.body);
                if let Some(ext) = extract_from_html(&html, Some(&resp.final_url)) {
                    if title.is_none() && !ext.title.trim().is_empty() {
                        title = Some(ext.title);
                    }
                    full_html = Some(ext.content_html);
                    full_md = Some(ext.content_markdown);
                }
            }
        }
    }

    let final_title = title.as_deref().unwrap_or(&cleaned_url);
    match state.db.upsert_reading_list_item(
        &cleaned_url,
        final_title,
        body.source_feed_item_id.as_deref(),
        body.source_context.as_deref(),
        full_html.as_deref(),
        full_md.as_deref(),
        body.is_work.unwrap_or(false),
    ) {
        Ok((item, existed)) => (
            StatusCode::OK,
            Json(json!({ "success": true, "item": item, "existed": existed })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn patch_reading_list(
    State(state): State<AppState>,
    Json(body): Json<PatchItemRequest>,
) -> Response {
    let target_id = body
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            body.ids
                .as_ref()
                .and_then(|v| v.first())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
        });
    let Some(id) = target_id else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "id is required" })),
        )
            .into_response();
    };
    match state
        .db
        .update_reading_list_flags(id, body.is_read, body.is_starred, body.is_work)
    {
        Ok(true) => (StatusCode::OK, Json(json!({ "success": true }))).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Reading list item not found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_reading_list(
    State(state): State<AppState>,
    Query(q): Query<DeleteQueryParams>,
) -> Response {
    let Some(id) = q.id else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "id query param is required" })),
        )
            .into_response();
    };
    match state.db.delete_reading_list_item(&id) {
        Ok(true) => (StatusCode::OK, Json(json!({ "success": true }))).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Reading list item not found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn get_stats(State(state): State<AppState>) -> Response {
    let last_sync = state.sync_telemetry.read().await.clone();
    match state.db.compute_full_stats_json(last_sync.as_ref()) {
        Ok(payload) => (StatusCode::OK, Json(payload)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn post_stats(State(state): State<AppState>, body: Bytes) -> Response {
    let parsed: PostStatsRequest = match serde_json::from_slice(&body) {
        Ok(req) => req,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("Invalid JSON payload: {e}") })),
            )
                .into_response();
        }
    };

    let Some(target_id) = parsed.target_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "targetId and action are required" })),
        )
            .into_response();
    };
    let Some(action) = parsed.action.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "targetId and action are required" })),
        )
            .into_response();
    };

    let target_type = parsed
        .target_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("feed_item");
    let feed_id = parsed
        .feed_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let duration_seconds = parsed.duration_seconds.unwrap_or(0).max(0);
    let word_count = parsed.word_count.unwrap_or(0).max(0);

    match state.db.record_reading_session(
        target_type,
        target_id,
        feed_id,
        duration_seconds,
        word_count,
        action,
    ) {
        Ok(()) => (StatusCode::OK, Json(json!({ "success": true }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn post_feeds_sync(
    State(state): State<AppState>,
    body: Option<Json<SyncRequest>>,
) -> Response {
    let concurrency = body.and_then(|b| b.concurrency).unwrap_or(10);
    let summary = sync_all_feeds(state.db.clone(), state.sync_telemetry.clone(), concurrency).await;
    (StatusCode::OK, Json(json!({ "summary": summary }))).into_response()
}

async fn post_extract(Json(req): Json<ExtractRequest>) -> Response {
    if let Some(ref html) = req.html {
        return match extract_from_html(html, req.url.as_deref()) {
            Some(article) => (StatusCode::OK, Json(json!({ "article": article }))).into_response(),
            None => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({ "error": "Content blocked, challenge page, or empty" })),
            )
                .into_response(),
        };
    }

    if let Some(ref target_url) = req.url {
        match safe_fetch(target_url, None, 5, Duration::from_secs(12)).await {
            Ok(resp) if (200..300).contains(&resp.status) => {
                let html = String::from_utf8_lossy(&resp.body);
                match extract_from_html(&html, Some(&resp.final_url)) {
                    Some(article) => {
                        (StatusCode::OK, Json(json!({ "article": article }))).into_response()
                    }
                    None => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        Json(json!({ "error": "Content blocked, challenge page, or empty" })),
                    )
                        .into_response(),
                }
            }
            Ok(resp) => (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": format!("Origin HTTP {}", resp.status) })),
            )
                .into_response(),
            Err(e) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        }
    } else {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Provide html or url" })),
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn full_http_api_parity_health_feeds_items_fts_reading_list_stats_and_extract() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");

        let state = AppState {
            db: SynapseDb::open_in_memory().unwrap(),
            started_at: Instant::now(),
            version: "0.1.0".to_string(),
            sync_telemetry: Arc::new(RwLock::new(None)),
        };

        let app = build_router(state);
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = reqwest::Client::new();

        // 1. Health endpoint
        let h: serde_json::Value = client
            .get(format!("{base}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(h["status"], "ok");
        assert_eq!(h["engine"], "synapse-rs");

        // 2. Seed feed + items via POST /api/feeds and verify 409 duplicate detection
        let sample_rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Rust Sec</title><item><guid>i1</guid><title>Zero-Copy Kernel Drivers</title><link>https://rustsec.example.org/p1?utm_source=rss</link><description>Safe kernel drivers in Rust.</description></item></channel></rss>"#;
        let created = client
            .post(format!("{base}/api/feeds"))
            .json(&json!({
                "feedUrl": "https://rustsec.example.org/feed.xml",
                "category": "Security",
                "rawXml": sample_rss
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::CREATED);

        let dup = client
            .post(format!("{base}/api/feeds"))
            .json(&json!({ "feedUrl": "https://rustsec.example.org/feed.xml" }))
            .send()
            .await
            .unwrap();
        assert_eq!(dup.status(), StatusCode::CONFLICT);

        // 3. FTS5 search via GET /api/items?q=
        let items_res: serde_json::Value = client
            .get(format!("{base}/api/items?q=Kernel"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let arr = items_res["items"].as_array().unwrap();
        assert_eq!(arr.len(), 1);
        let item_id = arr[0]["id"].as_str().unwrap().to_string();

        // 4. Save to reading list, star item, then delete reading list item and verify cross-table unstar
        let rl_post: serde_json::Value = client
            .post(format!("{base}/api/reading-list"))
            .json(&json!({
                "url": "https://rustsec.example.org/p1",
                "title": "Zero-Copy Kernel Drivers",
                "sourceFeedItemId": item_id,
                "fullContentHtml": "<p>Full article content longer than fifty characters.</p>"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let rl_id = rl_post["item"]["id"].as_str().unwrap().to_string();

        client
            .patch(format!("{base}/api/items"))
            .json(&json!({ "id": item_id, "isStarred": true }))
            .send()
            .await
            .unwrap();

        client
            .delete(format!("{base}/api/reading-list?id={rl_id}"))
            .send()
            .await
            .unwrap();

        let starred_after: serde_json::Value = client
            .get(format!("{base}/api/items?starredOnly=true"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(starred_after["items"].as_array().unwrap().len(), 0);

        // 5. Direct Readability sidecar endpoint POST /api/extract
        let ext_res: serde_json::Value = client
            .post(format!("{base}/api/extract"))
            .json(&json!({
                "url": "https://rustsec.example.org/p1",
                "html": "<html><head><title>Fast Extract</title></head><body><article><h1>Fast Extract</h1><p>Sub-millisecond Readability extraction in pure Rust without JSDOM.</p></article></body></html>"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(ext_res["article"]["title"], "Fast Extract");

        // 6. Stats endpoint
        let stats_res: serde_json::Value = client
            .get(format!("{base}/api/stats"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(stats_res["stats"]["totalItems"], 1);
    }

    #[tokio::test]
    async fn serves_static_spa_fallback_and_security_headers() {
        let tmp_dir =
            std::env::temp_dir().join(format!("synapse-static-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        std::fs::write(
            tmp_dir.join("index.html"),
            "<!doctype html><html><body>Synapse SPA</body></html>",
        )
        .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");

        let state = AppState {
            db: SynapseDb::open_in_memory().unwrap(),
            started_at: Instant::now(),
            version: "0.1.0".to_string(),
            sync_telemetry: Arc::new(RwLock::new(None)),
        };

        let app = build_router_with_static(state, Some(tmp_dir.to_str().unwrap()));
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = reqwest::Client::new();

        let root = client.get(format!("{base}/")).send().await.unwrap();
        assert_eq!(root.status(), StatusCode::OK);
        assert_eq!(root.headers().get("x-frame-options").unwrap(), "SAMEORIGIN");
        assert!(root.text().await.unwrap().contains("Synapse SPA"));

        let spa_route = client.get(format!("{base}/reader/abc")).send().await.unwrap();
        assert_eq!(spa_route.status(), StatusCode::OK);
        assert!(spa_route.text().await.unwrap().contains("Synapse SPA"));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn regression_batch_patch_ids_notes_stats_post_iso_dates_and_legacy_fts_repair() {
        // 1. Simulate a pre-existing Next.js DB that had legacy items_fts(content_markdown)
        //    plus the broken feed_items_fts_ai trigger previously installed by synapse-rs.
        let tmp_db = std::env::temp_dir().join(format!("synapse-fts-repair-{}.db", uuid::Uuid::new_v4()));
        {
            let raw_conn = rusqlite::Connection::open(&tmp_db).unwrap();
            raw_conn
                .execute_batch(
                    r#"
                    CREATE TABLE feeds (
                        id TEXT PRIMARY KEY, title TEXT NOT NULL, feed_url TEXT NOT NULL UNIQUE,
                        site_url TEXT, category TEXT DEFAULT 'General', feed_type TEXT DEFAULT 'rss',
                        editorial_type TEXT DEFAULT 'independent', auto_full_fetch INTEGER DEFAULT 0,
                        is_muted INTEGER DEFAULT 0, is_audit_whitelisted INTEGER DEFAULT 0,
                        icon_url TEXT, last_fetched_at INTEGER, etag TEXT, last_modified TEXT,
                        error_count INTEGER DEFAULT 0, last_error TEXT, created_at INTEGER NOT NULL
                    );
                    CREATE TABLE feed_items (
                        id TEXT PRIMARY KEY, feed_id TEXT REFERENCES feeds(id) ON DELETE CASCADE,
                        guid TEXT NOT NULL, title TEXT NOT NULL, url TEXT NOT NULL, author TEXT,
                        snippet TEXT, full_content_html TEXT, full_content_markdown TEXT,
                        is_full_fetched INTEGER DEFAULT 0, media_type TEXT DEFAULT 'article',
                        video_id TEXT, thumbnail_url TEXT, is_read INTEGER DEFAULT 0,
                        is_starred INTEGER DEFAULT 0, is_work INTEGER DEFAULT 0,
                        work_dispatched_at INTEGER, is_engaged_read INTEGER DEFAULT 0,
                        read_duration_seconds INTEGER DEFAULT 0, user_notes TEXT, tags TEXT,
                        ai_summary TEXT, cluster_id TEXT, published_at INTEGER, created_at INTEGER NOT NULL
                    );
                    CREATE VIRTUAL TABLE items_fts USING fts5(
                        item_id UNINDEXED, title, snippet, content_markdown,
                        tokenize = 'porter unicode61'
                    );
                    CREATE TRIGGER feed_items_fts_ai AFTER INSERT ON feed_items BEGIN
                        INSERT INTO items_fts(item_id, title, snippet, full_content_markdown, author)
                        VALUES (new.id, new.title, new.snippet, new.full_content_markdown, new.author);
                    END;
                    "#,
                )
                .unwrap();
        }

        // Opening via SynapseDb must drop broken feed_items_fts_* triggers and repair ingestion
        let db = SynapseDb::open(tmp_db.to_str().unwrap()).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");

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

        // 2. Ingest 2 items into the repaired legacy DB (would have failed with broken trigger)
        let rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Parity Feed</title>
            <item><guid>a1</guid><title>Article One</title><link>https://parity.example.org/1</link><description>First</description></item>
            <item><guid>a2</guid><title>Article Two</title><link>https://parity.example.org/2</link><description>Second</description></item>
        </channel></rss>"#;
        let created = client
            .post(format!("{base}/api/feeds"))
            .json(&json!({
                "feedUrl": "https://parity.example.org/rss.xml",
                "category": "Tech",
                "rawXml": rss
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::CREATED);
        let created_json: serde_json::Value = created.json().await.unwrap();
        assert_eq!(created_json["ingestedItems"], 2);
        let feed_id = created_json["feed"]["id"].as_str().unwrap().to_string();

        // 3. GET /api/items returns Cache-Control: no-store and ISO-8601 string timestamps
        let items_resp = client
            .get(format!("{base}/api/items?unreadOnly=true"))
            .send()
            .await
            .unwrap();
        assert_eq!(items_resp.status(), StatusCode::OK);
        assert!(items_resp
            .headers()
            .get("cache-control")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("no-store"));
        let items_json: serde_json::Value = items_resp.json().await.unwrap();
        let items = items_json["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0]["publishedAt"].as_str().unwrap().contains('T'));
        assert!(items[0]["createdAt"].as_str().unwrap().contains('T'));
        let id1 = items[0]["id"].as_str().unwrap().to_string();
        let id2 = items[1]["id"].as_str().unwrap().to_string();

        // 4. PATCH /api/items with plural `ids` array + notes + tags + work flag (UI contract)
        let patch_resp = client
            .patch(format!("{base}/api/items"))
            .json(&json!({
                "ids": [id1, id2],
                "isRead": true,
                "isWork": true,
                "userNotes": "Reviewed in Rust",
                "tags": ["rust", "parity"]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(patch_resp.status(), StatusCode::OK);

        // Verify unreadOnly is now 0 and notes/tags persisted
        let unread_after: serde_json::Value = client
            .get(format!("{base}/api/items?unreadOnly=true"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(unread_after["items"].as_array().unwrap().len(), 0);

        let all_after: serde_json::Value = client
            .get(format!("{base}/api/items"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(all_after["items"][0]["userNotes"], "Reviewed in Rust");
        assert_eq!(all_after["items"][0]["tags"], "rust,parity");
        assert!(all_after["items"][0]["workDispatchedAt"].is_string());

        // Unsetting isWork clears workDispatchedAt
        let unwork_resp = client
            .patch(format!("{base}/api/items"))
            .json(&json!({ "ids": [id1], "isWork": false }))
            .send()
            .await
            .unwrap();
        assert_eq!(unwork_resp.status(), StatusCode::OK);

        // 5. Reading list item merged into GET /api/items?workOnly=true and patchable via PATCH /api/items
        let rl_created: serde_json::Value = client
            .post(format!("{base}/api/reading-list"))
            .json(&json!({
                "url": "https://research.example.org/paper",
                "title": "Research Paper",
                "isWork": true
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let rl_id = rl_created["item"]["id"].as_str().unwrap().to_string();

        let work_items: serde_json::Value = client
            .get(format!("{base}/api/items?workOnly=true"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(work_items["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|it| it["id"] == rl_id));

        let patch_rl = client
            .patch(format!("{base}/api/items"))
            .json(&json!({ "ids": [rl_id], "isRead": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(patch_rl.status(), StatusCode::OK);

        // 6. POST /api/stats dwell beacon succeeds (was 405 Method Not Allowed)
        let stats_post = client
            .post(format!("{base}/api/stats"))
            .json(&json!({
                "targetType": "feed_item",
                "targetId": id1,
                "feedId": feed_id,
                "durationSeconds": 45,
                "wordCount": 600,
                "action": "read"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(stats_post.status(), StatusCode::OK);

        let stats_get: serde_json::Value = client
            .get(format!("{base}/api/stats"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(stats_get["stats"]["engagedItems"], 1);
        assert_eq!(stats_get["stats"]["totalEngagedSeconds"], 45);

        // 7. v2.1 Hardening: Reading list blocks SSRF URLs and strips tracking params
        let ssrf_rl = client
            .post(format!("{base}/api/reading-list"))
            .json(&json!({ "url": "http://169.254.169.254/latest/meta-data/" }))
            .send()
            .await
            .unwrap();
        assert_eq!(ssrf_rl.status(), StatusCode::BAD_REQUEST);

        let clean_rl: serde_json::Value = client
            .post(format!("{base}/api/reading-list"))
            .json(&json!({
                "url": "https://example.com/clean-post?utm_source=twitter&id=42",
                "title": "Clean Post",
                "fullContentHtml": "<p>Clean body</p>"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(clean_rl["success"], true);
        assert_eq!(clean_rl["item"]["url"], "https://example.com/clean-post?id=42");

        // 8. v2.1 Hardening: YouTube feed normalization + feed_type = "youtube"
        let yt_feed: serde_json::Value = client
            .post(format!("{base}/api/feeds"))
            .json(&json!({
                "feedUrl": "https://www.youtube.com/feeds/videos.xml?channel_id=UC1234567890",
                "title": "YouTube Tech Channel"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(yt_feed["feed"]["feedType"], "youtube");

        let _ = std::fs::remove_file(&tmp_db);
    }
}

use crate::auth::auth_and_security_middleware;
use crate::db::{ItemFilter, SynapseDb};
use crate::extractor::extract_from_html;
use crate::feed_parser::parse_feed_bytes;
use crate::ssrf::{safe_fetch, validate_safe_url};
use crate::sync::{sync_all_feeds, SyncTelemetry};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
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
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchItemRequest {
    pub id: String,
    pub is_read: Option<bool>,
    pub is_starred: Option<bool>,
    pub is_work: Option<bool>,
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
        .route("/api/stats", get(get_stats))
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

    if let Ok(Some(existing)) = state.db.find_feed_by_url(raw_url) {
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
        match parse_feed_bytes(xml.as_bytes(), Some(raw_url)) {
            Ok(p) => (
                body.title.clone().unwrap_or_else(|| {
                    if p.title.is_empty() {
                        raw_url.to_string()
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
        match safe_fetch(raw_url, None, 5, Duration::from_secs(12)).await {
            Ok(resp) if (200..300).contains(&resp.status) => {
                match parse_feed_bytes(&resp.body, Some(&resp.final_url)) {
                    Ok(p) => (
                        if p.title.is_empty() {
                            raw_url.to_string()
                        } else {
                            p.title
                        },
                        p.site_url,
                        p.items,
                    ),
                    Err(e) => {
                        return (StatusCode::BAD_REQUEST, Json(json!({ "error": e })))
                            .into_response()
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
    let auto_full = body.auto_full_fetch.unwrap_or(false);

    match state.db.insert_feed(
        &resolved_title,
        raw_url,
        resolved_site.as_deref(),
        category,
        "rss",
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
    match state
        .db
        .update_item_flags(&body.id, body.is_read, body.is_starred, body.is_work)
    {
        Ok(true) => (StatusCode::OK, Json(json!({ "success": true, "id": body.id }))).into_response(),
        Ok(false) => (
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

async fn get_reading_list(State(state): State<AppState>) -> Response {
    match state.db.list_reading_list() {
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
    if body.url.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "url is required" })),
        )
            .into_response();
    }
    let title = body.title.as_deref().unwrap_or(&body.url);
    match state.db.upsert_reading_list_item(
        &body.url,
        title,
        body.source_feed_item_id.as_deref(),
        body.source_context.as_deref(),
        body.full_content_html.as_deref(),
        body.full_content_markdown.as_deref(),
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
    match state
        .db
        .update_reading_list_flags(&body.id, body.is_read, body.is_starred, body.is_work)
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
    match state.db.compute_stats() {
        Ok(stats) => {
            let last_sync = state.sync_telemetry.read().await.clone();
            (
                StatusCode::OK,
                Json(json!({
                    "stats": stats,
                    "lastSync": last_sync,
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
}

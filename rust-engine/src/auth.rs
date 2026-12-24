use axum::{
    extract::Request,
    http::{header, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub auth_mode: String,
    pub allowed_emails: Vec<String>,
    pub api_key: Option<String>,
    pub trust_localhost: bool,
}

impl AuthConfig {
    pub fn from_env() -> Self {
        let auth_mode = std::env::var("AUTH_MODE")
            .unwrap_or_else(|_| "none".to_string())
            .trim()
            .to_lowercase();
        let allowed_emails = std::env::var("ALLOWED_EMAILS")
            .unwrap_or_default()
            .split(',')
            .map(|e| e.trim().to_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        let api_key = std::env::var("SYNAPSE_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let trust_localhost = std::env::var("TRUST_LOCALHOST")
            .ok()
            .map(|v| v.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        Self {
            auth_mode,
            allowed_emails,
            api_key,
            trust_localhost,
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn apply_security_headers(mut resp: Response, no_store: bool) -> Response {
    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=(), browsing-topics=()"),
    );
    if no_store && !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        );
    }
    resp
}

pub async fn auth_and_security_middleware(req: Request, next: Next) -> Response {
    let cfg = AuthConfig::from_env();
    enforce_auth(req, next, &cfg).await
}

pub async fn enforce_auth(req: Request, next: Next, cfg: &AuthConfig) -> Response {
    let path = req.uri().path().to_string();
    let is_api = path.starts_with("/api/");
    let is_hashed_static = path.starts_with("/_next/static/")
        || path.starts_with("/fonts/")
        || path.starts_with("/icons/")
        || path == "/favicon.ico"
        || path == "/favicon.svg";
    let no_store = is_api
        || !is_hashed_static
        || path == "/"
        || path == "/index.html"
        || path == "/sw.js"
        || path == "/manifest.json";

    // Always permit container health probes and static asset bundles
    if path == "/api/health"
        || path.starts_with("/_next/static/")
        || path.starts_with("/fonts/")
        || path == "/favicon.ico"
        || path == "/manifest.json"
        || path == "/robots.txt"
    {
        return apply_security_headers(next.run(req).await, no_store);
    }

    let headers = req.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    // 1. Pre-shared API Key Authentication (Authorization: Bearer or x-api-key)
    let provided_key = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string())
        .or_else(|| {
            headers
                .get("x-api-key")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
        })
        .filter(|s| !s.is_empty());

    if let (Some(ref expected), Some(ref provided)) = (&cfg.api_key, &provided_key) {
        if constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
            let mut resp = apply_security_headers(next.run(req).await, no_store);
            resp.headers_mut().insert(
                header::HeaderName::from_static("x-authenticated-by"),
                HeaderValue::from_static("synapse-api-key"),
            );
            return resp;
        } else {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Unauthorized: Invalid Synapse API key." })),
            )
                .into_response();
        }
    }

    // 2. Genuine Local Loopback Whitelist (no external proxy headers)
    let has_proxy_headers = headers.contains_key("cf-ray")
        || headers.contains_key("cf-connecting-ip")
        || headers.contains_key("x-forwarded-for");

    let is_local_loopback = !has_proxy_headers
        && (cfg.auth_mode == "none" || cfg.trust_localhost)
        && (host == "localhost"
            || host.starts_with("localhost:")
            || host == "127.0.0.1"
            || host.starts_with("127.0.0.1:"));

    // 3. Cloudflare Access Enforcement
    let is_cloudflare = headers.contains_key("cf-ray") || cfg.auth_mode == "cloudflare";
    if is_cloudflare && !is_local_loopback && !cfg.allowed_emails.is_empty() {
        let cf_email = headers
            .get("cf-access-authenticated-user-email")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_lowercase());

        match cf_email {
            Some(ref email) if cfg.allowed_emails.contains(email) => {}
            other => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "error": "Unauthorized: Access restricted to authorized users.",
                        "cfUserEmail": other.unwrap_or_else(|| "None".to_string()),
                    })),
                )
                    .into_response();
            }
        }
    }

    // 4. Generic Reverse Proxy Header Auth (Authelia, Authentik, Tailscale)
    if cfg.auth_mode == "header" && !is_local_loopback {
        let remote_user = headers
            .get("x-forwarded-user")
            .or_else(|| headers.get("x-webauth-user"))
            .or_else(|| headers.get("tailscale-user-login"))
            .and_then(|v| v.to_str().ok())
            .filter(|s| !s.trim().is_empty());

        if remote_user.is_none() {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "Unauthorized: Missing proxy identity header." })),
            )
                .into_response();
        }
    }

    apply_security_headers(next.run(req).await, no_store)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{middleware, routing::get, Router};
    use tokio::net::TcpListener;

    async fn spawn_with_config(cfg: AuthConfig) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new()
            .route("/api/health", get(|| async { Json(json!({ "status": "ok" })) }))
            .route("/api/feeds", get(|| async { Json(json!({ "feeds": [] })) }))
            .layer(middleware::from_fn(move |req, next| {
                let c = cfg.clone();
                async move { enforce_auth(req, next, &c).await }
            }));
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn enforces_cloudflare_access_and_api_key_with_security_headers() {
        let test_key = format!("unit-test-key-{}", 123);
        let base = spawn_with_config(AuthConfig {
            auth_mode: "cloudflare".to_string(),
            allowed_emails: vec!["principal@example.com".to_string()],
            api_key: Some(test_key.clone()),
            trust_localhost: false,
        })
        .await;

        let client = reqwest::Client::new();

        // Health always passes with security headers
        let h = client.get(format!("{base}/api/health")).send().await.unwrap();
        assert_eq!(h.status(), StatusCode::OK);
        assert_eq!(h.headers().get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(h.headers().get("x-frame-options").unwrap(), "SAMEORIGIN");

        // Unauthenticated /api/feeds rejected with 403
        let denied = client.get(format!("{base}/api/feeds")).send().await.unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);

        // Wrong Bearer key rejected with 401
        let bad_key = client
            .get(format!("{base}/api/feeds"))
            .header("x-api-key", "wrong-key")
            .send()
            .await
            .unwrap();
        assert_eq!(bad_key.status(), StatusCode::UNAUTHORIZED);

        // Valid Bearer key passes with X-Authenticated-By
        let auth_val = format!("Bearer {test_key}");
        let ok_key = client
            .get(format!("{base}/api/feeds"))
            .header("Authorization", auth_val)
            .send()
            .await
            .unwrap();
        assert_eq!(ok_key.status(), StatusCode::OK);
        assert_eq!(
            ok_key.headers().get("x-authenticated-by").unwrap(),
            "synapse-api-key"
        );

        // Valid Cloudflare Access email passes
        let ok_cf = client
            .get(format!("{base}/api/feeds"))
            .header("cf-access-authenticated-user-email", "principal@example.com")
            .send()
            .await
            .unwrap();
        assert_eq!(ok_cf.status(), StatusCode::OK);
    }
}

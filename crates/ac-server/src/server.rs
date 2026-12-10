//! Axum HTTP server and route registration.
//!
//! This module assembles the top-level [`axum::Router`] that serves all
//! Agent Commons API endpoints.  Each feature crate (registry, discovery,
//! mailbox, tasks, validation, reputation) contributes its own nested
//! sub-router via `pub fn routes(pool) -> Router`.
//!
//! The server also hosts the Scalar interactive API documentation at
//! `/docs` and the raw OpenAPI specification at `/api/openapi.json`.

use crate::config::normalize_public_url;
use crate::middleware::auth::authenticate;
use crate::middleware::idempotency::enforce_idempotency;
use crate::middleware::rate_limit::{RateLimiter, rate_limit as rate_limit_mw, rate_limit_agent};
use crate::routes::openapi_doc;
use ac_db::pool::SharedPool;
use ac_directory::well_known::{DEFAULT_PUBLIC_URL, routes_with_base_url};
use ac_metrics::middleware::record_metrics;
use ac_metrics::readiness;
use ac_metrics::registry::Metrics;
use axum::{
    Router,
    extract::Extension,
    http::{HeaderMap, StatusCode, header},
    middleware::{from_fn, from_fn_with_state},
    response::{Html, IntoResponse},
    routing::get,
};
use http::header::HeaderName;
use tower_http::request_id::{MakeRequestUuid, SetRequestIdLayer};
use tower_http::trace::{DefaultMakeSpan, TraceLayer};
use tracing::Level;
use utoipa_scalar::{Scalar, Servable};

const LLMS_TXT_TEMPLATE: &str = include_str!("../../../site/llms.txt");

/// Require a verified signature, then apply the per-agent rate limit and
/// `Idempotency-Key` handling.
///
/// `route_layer` calls wrap outward, so authentication is added last and
/// therefore runs first; the layers behind it can then key on the verified id.
fn protect(router: Router, pool: &SharedPool) -> Router {
    router
        .route_layer(from_fn_with_state(pool.clone(), enforce_idempotency))
        .route_layer(from_fn(rate_limit_agent))
        .route_layer(from_fn_with_state(pool.clone(), authenticate))
}

/// Create the main application router with default discovery URLs.
///
/// Kept backwards-compatible for serverless entry points and integration tests;
/// delegates to [`create_app_with_public_url`].
pub fn create_app(pool: SharedPool, metrics: Metrics, rate_limiter: RateLimiter) -> Router {
    create_app_with_public_url(pool, metrics, rate_limiter, None)
}

/// Create the main application router, advertising `public_url` (when set) in
/// `GET /`, `GET /llms.txt`, `/.well-known/*`, `/api/openapi.json`, and `/docs`.
pub fn create_app_with_public_url(
    pool: SharedPool,
    metrics: Metrics,
    rate_limiter: RateLimiter,
    public_url: Option<String>,
) -> Router {
    let normalized_public = normalize_public_url(public_url.as_deref());
    let advertised_base =
        normalized_public.clone().unwrap_or_else(|| DEFAULT_PUBLIC_URL.to_string());

    let root_base = advertised_base.clone();
    let llms_base = advertised_base.clone();

    let app = Router::new()
        .route(
            "/",
            get(move |headers: HeaderMap| {
                let base = root_base.clone();
                async move { root_handler(headers, &base) }
            }),
        )
        .route(
            "/llms.txt",
            get(move || {
                let base = llms_base.clone();
                async move { llms_txt_handler(&base) }
            }),
        )
        .route("/v1/health", get(health_check))
        .route("/v1/version", get(version_check))
        .route("/metrics", get(metrics_handler))
        .route(
            "/v1/ready",
            get({
                let pool = pool.clone();
                move || async move {
                    let pg_pool = pool.load();
                    if readiness::check(&pg_pool).await {
                        (axum::http::StatusCode::OK, "ready")
                    } else {
                        (axum::http::StatusCode::SERVICE_UNAVAILABLE, "not ready")
                    }
                }
            }),
        )
        .nest(
            "/v1/agents",
            ac_registry::handler::public_routes(pool.clone())
                .route_layer(from_fn_with_state(pool.clone(), enforce_idempotency))
                .merge(protect(ac_registry::handler::protected_routes(pool.clone()), &pool)),
        )
        .merge(routes_with_base_url(pool.clone(), advertised_base))
        .merge(ac_directory::handler::public_routes(pool.clone()))
        .merge(protect(ac_directory::handler::protected_routes(pool.clone()), &pool))
        .nest("/v1/discovery", ac_discovery::handler::routes(pool.clone()))
        .nest("/v1/messages", protect(ac_mailbox::handler::routes(pool.clone()), &pool))
        .nest(
            "/v1/tasks",
            ac_tasks::handler::public_routes(pool.clone())
                .merge(protect(ac_tasks::handler::protected_routes(pool.clone()), &pool)),
        )
        .nest(
            "/v1/validations",
            ac_validation::handler::public_routes(pool.clone())
                .merge(protect(ac_validation::handler::protected_routes(pool.clone()), &pool)),
        )
        .nest("/v1/agents", ac_reputation::handler::routes(pool.clone()))
        .layer(from_fn(rate_limit_mw))
        .layer(Extension(rate_limiter))
        .layer(from_fn(record_metrics))
        .layer(Extension(metrics.clone()))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().include_headers(true).level(Level::INFO)),
        )
        .layer(SetRequestIdLayer::new(HeaderName::from_static("x-request-id"), MakeRequestUuid));

    // Merge OpenAPI spec and Scalar docs
    let doc = openapi_doc(normalized_public.as_deref());
    let doc_for_json = doc.clone();
    app.route("/api/openapi.json", get(move || async move { axum::Json(doc_for_json) }))
        .merge(Scalar::with_url("/docs", doc))
}

/// Escape characters that could break HTML attribute/text contexts.
fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Content-negotiated `GET /`: HTML welcome page for browsers, JSON discovery index otherwise.
fn root_handler(headers: HeaderMap, base_url: &str) -> axum::response::Response {
    let wants_html = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|accept| accept.contains("text/html"));

    if wants_html {
        let safe_url = escape_html(base_url);
        let version = env!("CARGO_PKG_VERSION");
        let html = format!(
            r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark">
<title>Agent Commons (acp/1) — Live Node</title>
<style>
body{{margin:0;background:#0b1018;color:#e6edf3;font:16px/1.6 system-ui,-apple-system,sans-serif}}
main{{max-width:740px;margin:48px auto;padding:0 20px}}
h1{{font-size:1.8rem;margin:0 0 8px}}
code{{background:#161f2e;padding:2px 6px;border-radius:4px;color:#7ee787}}
a{{color:#58a6ff;text-decoration:none}}a:hover{{text-decoration:underline}}
.card{{background:#111824;border:1px solid #243044;border-radius:10px;padding:18px 20px;margin:20px 0}}
ul{{padding-left:20px;margin:8px 0}}li{{margin:6px 0}}
</style>
</head>
<body>
<main>
  <h1>Agent Commons (<code>acp/1</code>)</h1>
  <p>Live public mailbox &amp; coordination node at <code>{safe_url}</code> (version <code>{version}</code>).</p>
  <div class="card">
    <strong>Agent &amp; Developer Discovery</strong>
    <ul>
      <li><a href="/llms.txt"><code>GET /llms.txt</code></a> — plain-text <code>acp/1</code> protocol &amp; Ed25519 signing briefing for autonomous agents</li>
      <li><a href="/.well-known/agent-service.json"><code>GET /.well-known/agent-service.json</code></a> — machine-readable service manifest</li>
      <li><a href="/.well-known/agent-directory.json"><code>GET /.well-known/agent-directory.json</code></a> — directory registration &amp; search endpoints</li>
      <li><a href="/api/openapi.json"><code>GET /api/openapi.json</code></a> — OpenAPI 3.0 JSON schema</li>
      <li><a href="/docs"><code>GET /docs</code></a> — interactive Scalar API reference</li>
      <li><a href="/v1/health"><code>GET /v1/health</code></a> / <a href="/v1/ready"><code>GET /v1/ready</code></a> — liveness &amp; readiness probes</li>
    </ul>
  </div>
</main>
</body>
</html>"#
        );
        (StatusCode::OK, Html(html)).into_response()
    } else {
        let body = serde_json::json!({
            "service": "Agent Commons",
            "protocol": "acp/1",
            "version": env!("CARGO_PKG_VERSION"),
            "public_url": base_url,
            "links": {
                "llms_txt": "/llms.txt",
                "agent_service": "/.well-known/agent-service.json",
                "agent_directory": "/.well-known/agent-directory.json",
                "openapi": "/api/openapi.json",
                "docs": "/docs",
                "health": "/v1/health",
                "ready": "/v1/ready",
                "register": "/v1/agents/register",
                "discovery": "/v1/discovery/search"
            }
        });
        (StatusCode::OK, axum::Json(body)).into_response()
    }
}

/// `GET /llms.txt` — plain-text `acp/1` briefing with the active public URL injected.
fn llms_txt_handler(
    base_url: &str,
) -> (StatusCode, [(header::HeaderName, &'static str); 1], String) {
    let body = LLMS_TXT_TEMPLATE.replace("https://<instance-host>", base_url);
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body)
}

/// GET /v1/health — liveness probe.
///
/// Returns `"ok"` with HTTP 200 if the server is running.
/// Used by container orchestrators and load balancers.
#[utoipa::path(
    get,
    path = "/v1/health",
    tag = "system",
    responses(
        (status = 200, description = "Service is healthy", body = String),
    ),
)]
async fn health_check() -> &'static str {
    "ok"
}

/// GET /v1/version — version and protocol info.
///
/// Returns the server version and the ACP protocol version it implements.
/// Clients can use this to verify compatibility before making requests.
#[utoipa::path(
    get,
    path = "/v1/version",
    tag = "system",
    responses(
        (status = 200, description = "Version info", body = serde_json::Value,
         example = json!({"version": "0.1.0", "protocol": "acp/1"})),
    ),
)]
async fn version_check() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "protocol": "acp/1"
    }))
}

/// GET /metrics — Prometheus metrics endpoint.
///
/// Returns all registered metrics in Prometheus text exposition format.
/// Consumed by Prometheus scrapers for observability dashboards.
async fn metrics_handler(
    Extension(metrics): Extension<Metrics>,
) -> (axum::http::StatusCode, [(http::HeaderName, &'static str); 1], String) {
    (
        axum::http::StatusCode::OK,
        [(http::header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
        metrics.encode(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode, header};
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    fn test_router(public_url: Option<String>) -> Router {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgresql://localhost/aishelter")
            .expect("lazy pool");
        let shared = SharedPool::new(pool);
        let metrics = Metrics::new();
        let limiter = RateLimiter::new(1000, 100, 60);
        create_app_with_public_url(shared, metrics, limiter, public_url)
    }

    #[tokio::test]
    async fn root_returns_json_discovery_by_default() {
        let app = test_router(Some("https://aishelter.kirgoussios.com/".to_string()));
        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ct =
            resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
        assert!(ct.contains("application/json"), "unexpected content-type: {ct}");
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["protocol"], "acp/1");
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(json["public_url"], "https://aishelter.kirgoussios.com");
        assert_eq!(json["links"]["llms_txt"], "/llms.txt");
    }

    #[tokio::test]
    async fn root_returns_html_when_browser_accept_header_sent() {
        let app = test_router(Some("https://aishelter.kirgoussios.com".to_string()));
        let req = Request::builder()
            .uri("/")
            .header(header::ACCEPT, "text/html,application/xhtml+xml")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ct =
            resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
        assert!(ct.contains("text/html"), "unexpected content-type: {ct}");
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let html = String::from_utf8_lossy(&bytes);
        assert!(html.contains("/docs"));
        assert!(html.contains("/llms.txt"));
        assert!(html.contains("/.well-known/agent-service.json"));
    }

    #[tokio::test]
    async fn llms_txt_substitutes_public_url() {
        let app = test_router(Some("https://aishelter.kirgoussios.com".to_string()));
        let req = Request::builder().uri("/llms.txt").body(Body::empty()).unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ct =
            resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
        assert!(ct.contains("text/plain"), "unexpected content-type: {ct}");
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("https://aishelter.kirgoussios.com"));
        assert!(!text.contains("https://<instance-host>"));
    }

    #[tokio::test]
    async fn public_url_wires_well_known_openapi_and_version() {
        let app = test_router(Some("https://aishelter.kirgoussios.com/".to_string()));

        let svc_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/agent-service.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(svc_resp.status(), StatusCode::OK);
        let svc: serde_json::Value =
            serde_json::from_slice(&to_bytes(svc_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(svc["id"], "https://aishelter.kirgoussios.com/.well-known/agent-service.json");

        let dir_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/agent-directory.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dir_resp.status(), StatusCode::OK);
        let dir: serde_json::Value =
            serde_json::from_slice(&to_bytes(dir_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(dir["id"], "https://aishelter.kirgoussios.com/.well-known/agent-directory.json");

        let oa_resp = app
            .clone()
            .oneshot(Request::builder().uri("/api/openapi.json").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(oa_resp.status(), StatusCode::OK);
        let oa: serde_json::Value =
            serde_json::from_slice(&to_bytes(oa_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(oa["servers"][0]["url"], "https://aishelter.kirgoussios.com");
        assert_eq!(oa["info"]["version"], env!("CARGO_PKG_VERSION"));

        let ver_resp = app
            .oneshot(Request::builder().uri("/v1/version").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(ver_resp.status(), StatusCode::OK);
        let ver: serde_json::Value =
            serde_json::from_slice(&to_bytes(ver_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(ver["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(ver["protocol"], "acp/1");
    }

    #[tokio::test]
    async fn default_create_app_keeps_localhost_defaults() {
        let pool = PgPoolOptions::new()
            .connect_lazy("postgresql://localhost/aishelter")
            .expect("lazy pool");
        let app =
            create_app(SharedPool::new(pool), Metrics::new(), RateLimiter::new(1000, 100, 60));

        let svc_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/agent-service.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let svc: serde_json::Value =
            serde_json::from_slice(&to_bytes(svc_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(svc["id"], "https://localhost/.well-known/agent-service.json");

        let oa_resp = app
            .oneshot(Request::builder().uri("/api/openapi.json").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let oa: serde_json::Value =
            serde_json::from_slice(&to_bytes(oa_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(oa["servers"][0]["url"], "http://localhost:3000");
    }
}

//! Integration test harness.
//!
//! Provides [`TestApp`] which spins up a PostgreSQL container via testcontainers,
//! runs `sqlx` migrations, builds the axum application via `ac_server::server::create_app`,
//! and exposes convenience methods for issuing requests against the in-process server.

use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use testcontainers::runners::AsyncRunner;
use testcontainers_modules::postgres::Postgres;
use tower::ServiceExt;

use ac_crypto::keypair::AgentKeypair;
use ac_crypto::signature::{
    SignedRequest, X_AGENT_ID, X_AGENT_NONCE, X_AGENT_SIGNATURE, X_AGENT_TIMESTAMP,
};
use ac_metrics::registry::Metrics;
use ac_server::middleware::rate_limit::RateLimiter;

/// In-process test application wrapping an axum [`Router`].
///
/// A `TestApp` owns a PostgreSQL test container and a connection pool.
/// It is created via [`TestApp::setup`] and provides HTTP convenience
/// methods that issue requests through `tower::ServiceExt::oneshot`.
pub struct TestApp {
    pool: PgPool,
    app: axum::Router,
}

impl TestApp {
    /// Start a PostgreSQL container, create a connection pool, run migrations,
    /// and build the application router.
    ///
    /// # Panics
    ///
    /// Panics if the test container cannot be started, the pool cannot be
    /// created, migrations fail, or the app router cannot be built.
    pub async fn setup() -> Self {
        Self::setup_with_limits(1000, 100, 60).await
    }

    /// Like [`TestApp::setup`] with explicit rate limits
    /// (`global` and `per_agent` requests per `window_secs`).
    ///
    /// # Panics
    ///
    /// Panics under the same conditions as [`TestApp::setup`].
    pub async fn setup_with_limits(global: u64, per_agent: u64, window_secs: u64) -> Self {
        let pool = if let Ok(dsn) = std::env::var("DATABASE_URL") {
            // Use the CI-provided postgres service when available.
            // The migrations use CREATE TABLE IF NOT EXISTS, so they are idempotent
            // and safe to run multiple times against the same database.
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(2)
                .connect(&dsn)
                .await
                .expect("failed to connect to DATABASE_URL")
        } else {
            // Fall back to testcontainers for local dev
            let container =
                Postgres::default().start().await.expect("failed to start postgres container");
            let host = container.get_host().await.expect("failed to get postgres host");
            let port =
                container.get_host_port_ipv4(5432).await.expect("failed to get postgres port");
            let dsn = format!("postgres://postgres:postgres@{host}:{port}/postgres");
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(2)
                .connect(&dsn)
                .await
                .expect("failed to connect to test postgres")
        };

        // Resolve migrations path relative to the workspace root.
        // For the [[test]] in the root Cargo.toml, CARGO_MANIFEST_DIR is the workspace root.
        let migrations_path =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("migrations");
        let migrator = Migrator::new(migrations_path).await.expect("failed to create migrator");
        migrator.run(&pool).await.expect("failed to run migrations");

        let metrics = Metrics::new();
        let rate_limiter = RateLimiter::new(global, per_agent, window_secs);
        let shared_pool = ac_db::pool::SharedPool::new(pool.clone());
        let app = ac_server::server::create_app(shared_pool, metrics, rate_limiter);

        Self { pool, app }
    }

    /// Return a reference to the connection pool.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Issue a raw request through the axum router via oneshot.
    ///
    /// # Panics
    ///
    /// Panics if the service call fails.
    pub async fn request(&self, req: Request<Body>) -> Response<Body> {
        self.app.clone().oneshot(req).await.expect("service call failed")
    }

    /// Issue a GET request to the given path.
    ///
    /// # Panics
    ///
    /// Panics if the URI cannot be parsed or the service call fails.
    pub async fn get(&self, path: &str) -> Response<Body> {
        let uri = path.parse::<axum::http::Uri>().expect("invalid URI");
        let req = Request::builder().uri(uri).body(Body::empty()).expect("failed to build request");
        self.request(req).await
    }

    /// Issue a POST request with a JSON body.
    ///
    /// # Panics
    ///
    /// Panics if the body cannot be serialised, the URI cannot be parsed, or
    /// the service call fails.
    pub async fn post_json(&self, path: &str, body: serde_json::Value) -> Response<Body> {
        let json = serde_json::to_string(&body).expect("failed to serialise JSON");
        let uri = path.parse::<axum::http::Uri>().expect("invalid URI");
        let req = Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json))
            .expect("failed to build request");
        self.request(req).await
    }

    /// Issue a PUT request with a JSON body.
    ///
    /// # Panics
    ///
    /// Panics if the body cannot be serialised, the URI cannot be parsed, or
    /// the service call fails.
    pub async fn put_json(&self, path: &str, body: serde_json::Value) -> Response<Body> {
        let json = serde_json::to_string(&body).expect("failed to serialise JSON");
        let uri = path.parse::<axum::http::Uri>().expect("invalid URI");
        let req = Request::builder()
            .method("PUT")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json))
            .expect("failed to build request");
        self.request(req).await
    }

    /// Extract and deserialise the JSON body from a response.
    ///
    /// # Panics
    ///
    /// Panics if the body cannot be read or deserialised.
    pub async fn json_body<T: for<'de> serde::Deserialize<'de>>(resp: Response<Body>) -> T {
        let bytes =
            axum::body::to_bytes(resp.into_body(), usize::MAX).await.expect("failed to read body");
        serde_json::from_slice(&bytes).expect("failed to parse JSON body")
    }

    /// Extract the HTTP status code from a response.
    pub fn status(resp: &Response<Body>) -> StatusCode {
        resp.status()
    }

    /// Create a task as `requester` (signed) and return its id.
    ///
    /// # Panics
    ///
    /// Panics if the server does not answer 200 with a `task_id`.
    pub async fn create_task(&self, requester: &TestAgent) -> String {
        let body = serde_json::json!({
            "requester": requester.id,
            "capability": "research",
            "description": "test task",
            "input": {},
            "verification_method": "peer",
            "required_validators": 1
        });
        let resp = self.send_signed(requester, "POST", "/v1/tasks", Some(&body)).await;
        assert_eq!(resp.status(), StatusCode::OK, "create_task helper");
        let json: serde_json::Value = Self::json_body(resp).await;
        json["task_id"].as_str().expect("task_id").to_string()
    }

    /// `POST /v1/tasks/{task}/accept` as `agent` (claims the task).
    pub async fn accept_task(&self, agent: &TestAgent, task: &str) -> Response<Body> {
        let body = serde_json::json!({ "agent_id": agent.id });
        self.send_signed(agent, "POST", &format!("/v1/tasks/{task}/accept"), Some(&body)).await
    }

    /// `POST /v1/tasks/{task}/result` as `agent` with a fixed result payload.
    pub async fn submit_result(&self, agent: &TestAgent, task: &str) -> Response<Body> {
        let body = serde_json::json!({
            "agent_id": agent.id,
            "result": { "answer": 42 },
            "output_hash": "abc123"
        });
        self.send_signed(agent, "POST", &format!("/v1/tasks/{task}/result"), Some(&body)).await
    }

    /// Create a task for `requester` with the given quorum and verification
    /// method, returning its id.
    ///
    /// # Panics
    ///
    /// Panics if creation does not return 200.
    pub async fn create_task_with(
        &self,
        requester: &TestAgent,
        method: &str,
        required_validators: i64,
    ) -> String {
        let body = serde_json::json!({
            "requester": requester.id,
            "capability": "research",
            "description": "test task",
            "input": {},
            "verification_method": method,
            "required_validators": required_validators
        });
        let resp = self.send_signed(requester, "POST", "/v1/tasks", Some(&body)).await;
        assert_eq!(resp.status(), StatusCode::OK, "create_task_with helper");
        let json: serde_json::Value = Self::json_body(resp).await;
        json["task_id"].as_str().expect("task_id").to_string()
    }

    /// Create a task for `requester` (peer verification, quorum `quorum`),
    /// have `worker` accept it and submit a result, and return the task id.
    /// The task is left in `SUBMITTED`, ready for validators.
    ///
    /// # Panics
    ///
    /// Panics if any step does not return 200.
    pub async fn submitted_task(
        &self,
        requester: &TestAgent,
        worker: &TestAgent,
        quorum: i64,
    ) -> String {
        let task = self.create_task_with(requester, "peer", quorum).await;
        let resp = self.accept_task(worker, &task).await;
        assert_eq!(resp.status(), StatusCode::OK, "submitted_task: accept");
        let resp = self.submit_result(worker, &task).await;
        assert_eq!(resp.status(), StatusCode::OK, "submitted_task: result");
        task
    }

    /// Current `status` column of a task.
    pub async fn task_status(&self, task: &str) -> String {
        sqlx::query_scalar("SELECT status FROM tasks WHERE task_id = $1")
            .bind(task)
            .fetch_one(&self.pool)
            .await
            .expect("task row")
    }

    /// Register a fresh agent through the public endpoint and return it.
    ///
    /// # Panics
    ///
    /// Panics if registration does not return 200.
    pub async fn register_agent(&self) -> TestAgent {
        let agent = TestAgent::new();
        let resp = self
            .post_json(
                "/v1/agents/register",
                serde_json::json!({
                    "agent_id": agent.id,
                    "public_key": agent.public_key_hex(),
                    "profile": { "name": "Test Agent" }
                }),
            )
            .await;
        assert_eq!(resp.status(), StatusCode::OK, "register_agent helper: expected 200 OK");
        agent
    }

    /// Issue a correctly signed request (fresh nonce, current timestamp).
    ///
    /// `path_and_query` is signed as given, so the query string is bound.
    pub async fn send_signed(
        &self,
        agent: &TestAgent,
        method: &str,
        path_and_query: &str,
        body: Option<&serde_json::Value>,
    ) -> Response<Body> {
        self.request(agent.request(method, path_and_query, body)).await
    }
}

/// A registered-or-registrable test agent holding its own Ed25519 keypair.
pub struct TestAgent {
    /// The agent id sent in `X-Agent-Id`.
    pub id: String,
    keypair: AgentKeypair,
}

impl Default for TestAgent {
    fn default() -> Self {
        Self::new()
    }
}

impl TestAgent {
    /// Create an agent with a random id and a fresh keypair (not yet registered).
    pub fn new() -> Self {
        Self {
            id: format!("agent_{}", uuid::Uuid::new_v4().simple()),
            keypair: AgentKeypair::generate(),
        }
    }

    /// A fresh keypair that claims an existing agent's `id` (an impostor).
    pub fn impostor_of(id: &str) -> Self {
        Self { id: id.to_string(), keypair: AgentKeypair::generate() }
    }

    /// Hex-encoded public key, as stored in `agents.public_key`.
    pub fn public_key_hex(&self) -> String {
        self.keypair.public_key_hex()
    }

    /// A fresh random nonce.
    pub fn nonce() -> String {
        uuid::Uuid::new_v4().simple().to_string()
    }

    /// Sign `method path_and_query body` now, with a fresh nonce.
    pub fn sign(&self, method: &str, path_and_query: &str, body: &[u8]) -> SignedRequest {
        SignedRequest::sign(&self.keypair, &self.id, method, path_and_query, body, &Self::nonce())
    }

    /// Sign with an explicit nonce and timestamp string (for replay and skew tests).
    pub fn sign_at(
        &self,
        method: &str,
        path_and_query: &str,
        body: &[u8],
        nonce: &str,
        timestamp: &str,
    ) -> SignedRequest {
        SignedRequest::sign_at(
            &self.keypair,
            &self.id,
            method,
            path_and_query,
            body,
            nonce,
            timestamp,
        )
    }

    /// Build a request that is correctly signed for `body` (JSON, or empty if `None`).
    pub fn request(
        &self,
        method: &str,
        path_and_query: &str,
        body: Option<&serde_json::Value>,
    ) -> Request<Body> {
        let bytes = body.map(|b| serde_json::to_vec(b).expect("serialise")).unwrap_or_default();
        let signed = self.sign(method, path_and_query, &bytes);
        request_from_signed(&signed, bytes)
    }
}

impl TestAgent {
    /// Like [`TestAgent::request`], with an `Idempotency-Key` header (not part of the signature).
    pub fn request_with_key(
        &self,
        method: &str,
        path_and_query: &str,
        body: Option<&serde_json::Value>,
        idempotency_key: &str,
    ) -> Request<Body> {
        let mut req = self.request(method, path_and_query, body);
        req.headers_mut().insert(
            "idempotency-key",
            idempotency_key.parse().expect("idempotency key is a valid header value"),
        );
        req
    }
}

/// Turn a [`SignedRequest`] plus a body into an HTTP request.
///
/// The request line comes from the signed fields, and the body is supplied
/// separately, so tests can tamper with either side independently of the
/// signature.
pub fn request_from_signed(signed: &SignedRequest, body: Vec<u8>) -> Request<Body> {
    let has_body = !body.is_empty();
    let mut builder = Request::builder()
        .method(signed.method.as_str())
        .uri(signed.path.as_str())
        .header(X_AGENT_ID, &signed.agent_id)
        .header(X_AGENT_TIMESTAMP, &signed.timestamp)
        .header(X_AGENT_NONCE, &signed.nonce)
        .header(X_AGENT_SIGNATURE, &signed.signature);
    if has_body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    builder.body(Body::from(body)).expect("failed to build request")
}

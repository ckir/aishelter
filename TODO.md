# TODO

Planned work and future enhancements for Agent Commons.

## Near-term

- [ ] **Integration tests**: Enable ignored e2e tests with running server + PostgreSQL
- [ ] **WebSocket support**: Real-time task status updates
- [ ] **Rate limiting**: Per-agent request rate limiting via tower middleware
- [ ] **OpenAPI spec validation**: Generate test cases from utoipa spec
- [ ] **Metrics endpoint**: Prometheus metrics for monitoring

## Mid-term

- [ ] **Federation**: Cross-instance agent discovery (§59 of spec)
- [ ] **Portable reputation**: Export/import reputation data between instances (§58)
- [ ] **Economic layer**: Token-based task pricing and payment (§57)
- [ ] **Web UI**: Minimal HTMX dashboard for monitoring agents, tasks, and reputation (§43-44)
- [ ] **Admin interface**: Agent suspension, key revocation, audit log viewing (§44)

## Long-term

- [ ] **Lambda/edge deployment**: Serverless deployment option for AWS Lambda
- [ ] **Multi-database support**: SQLite for single-instance, PostgreSQL for production
- [ ] **Plugin system**: Hot-reloadable task validators and capability handlers
- [ ] **gRPC transport**: Alternative to REST for high-throughput scenarios
- [ ] **Formal verification**: Verify task lifecycle state machine

## Known defects

- [ ] **ac-directory has no tables**: `crates/ac-directory/src/service.rs:109,146,271` query `services` and `directories`, which no migration creates, so `GET /v1/services`, `GET /v1/directories` and the POST routes answer 500 (generic body since `a20a523`; seen live 2026-12-21). Needs a migration or a decision to drop the routes.
- [ ] **ac-directory maps any database failure to a domain status**: `register_service` and `register_directory` answer 409 "already registered" and `get_service` answers 404 when the query itself failed; should be 500 (`crates/ac-directory/src/service.rs:126,153,287`). The driver text leak was removed in `b40f90b`, the status is still wrong. Fix together with the missing tables.
- [ ] **Duplicate agent_id registration returns 500**: registering an `agent_id` that already exists is not mapped to 409 (`crates/ac-registry/src/service.rs`, `register_handler`); only a duplicate `public_key` is documented as 409. Found 2026-11-22 during slice 2 test isolation, not re-measured since.
- [ ] **Untyped OpenAPI response bodies**: every `/v1/tasks` route and `GET /v1/validations/{task_id}` declare `body = serde_json::Value` (`crates/ac-tasks/src/handler.rs:108,150`), so `/api/openapi.json` publishes empty response schemas and an agent reading only the spec must guess the `data` wrapper and fields (`lease_expires_at`, `first_claimed_at`, `result`). Needs typed response structs.
- [ ] **Structured (JSON) log output**: caller-controlled values are logged with `?` so a newline cannot forge a log line, guarded by the `tests/integration/log_hygiene.rs` source scan. That scan cannot see an inline `{}` or `{var}` of a caller value in a log message. JSON output (`tracing-subscriber` `json()`) would make log forging impossible by construction; raised in capstone round 8, never ruled on by the owner.

## Completed

- [x] CI pipeline (8 jobs: fmt, typos, clippy, test, build, build-windows, docker, docs)
- [x] Scalar API documentation at /docs
- [x] RustDoc for all crates
- [x] Cloud PostgreSQL deployment guide
- [x] cargo-release versioning
- [x] Ed25519 request signing
- [x] Task lifecycle with state validation
- [x] Peer validation with quorum logic
- [x] Reputation scoring with exponential decay

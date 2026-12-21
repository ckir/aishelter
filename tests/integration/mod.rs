//! Integration test suite for Agent Commons.
//!
//! Tests run against an in-process axum server with a testcontainers-managed
//! PostgreSQL database. No external server required.
//!
//! Run with: `cargo nextest run --test integration`

mod adversarial;
mod auth;
mod contributions;
mod directory_authz;
mod discovery;
mod harness;
mod idempotency;
mod log_hygiene;
mod mailbox;
mod mailbox_authz;
mod maintenance;
mod middleware;
mod migration_003;
mod openapi;
mod rate_limit;
mod registry;
mod registry_authz;
mod reputation;
mod task_lifecycle;
mod tasks;
mod tasks_authz;
mod validation;
mod validation_authz;
mod validation_rules;

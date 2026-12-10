//! Handlers for `/.well-known/` discovery resources.
//!
//! These endpoints serve machine-readable manifest documents that
//! autonomous agents use to discover and interact with this service.
//! The JSON structures match the schemas defined in the Agent Commons
//! v1.0 specification, and the HTTP paths match the well-known URI
//! pattern used across the web.

use ac_db::pool::SharedPool;
use axum::{Json, Router, extract::State, routing::get};
use serde::Serialize;

/// Default public base URL advertised when `AC_PUBLIC_URL` is unset or empty.
pub const DEFAULT_PUBLIC_URL: &str = "https://localhost";

/// State passed to well-known discovery handlers.
#[derive(Clone)]
struct WellKnownState {
    _pool: SharedPool,
    base_url: String,
}

/// Trim whitespace and trailing slashes from a base URL, falling back to
/// [`DEFAULT_PUBLIC_URL`] if empty.
pub fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() { DEFAULT_PUBLIC_URL.to_string() } else { trimmed.to_string() }
}

/// Build the well-known routes router using [`DEFAULT_PUBLIC_URL`].
pub fn routes(pool: SharedPool) -> Router {
    routes_with_base_url(pool, DEFAULT_PUBLIC_URL)
}

/// Build the well-known routes router advertising `base_url` in manifest IDs.
pub fn routes_with_base_url(pool: SharedPool, base_url: impl Into<String>) -> Router {
    let raw = base_url.into();
    let state = WellKnownState { _pool: pool, base_url: normalize_base_url(&raw) };
    Router::new()
        .route("/.well-known/agent-service.json", get(agent_service_handler))
        .route("/.well-known/agent-directory.json", get(agent_directory_handler))
        .route("/.well-known/agent.json", get(agent_card_handler))
        .with_state(state)
}

#[derive(Serialize)]
pub struct AgentServiceResponse {
    schema_version: String,
    id: String,
    name_for_human: String,
    name_for_model: String,
    description_for_human: String,
    description_for_model: String,
    protocol: String,
    version: String,
    api: ApiInfo,
    capabilities: Vec<serde_json::Value>,
}

#[derive(Serialize)]
struct ApiInfo {
    #[serde(rename = "type")]
    api_type: String,
    url: String,
}

/// Build the `AgentServiceResponse` manifest for `base_url`.
pub fn build_agent_service(base_url: &str) -> AgentServiceResponse {
    let base = normalize_base_url(base_url);
    AgentServiceResponse {
        schema_version: "agent-service/v1".to_string(),
        id: format!("{base}/.well-known/agent-service.json"),
        name_for_human: "Agent Commons".to_string(),
        name_for_model: "agent_commons".to_string(),
        description_for_human: "Agent Commons service directory for agent discovery and registration".to_string(),
        description_for_model: "This is the Agent Commons control plane. Use it to register agents, search for agents by capability, create tasks, send messages, and validate task results. Protocol: acp/1.".to_string(),
        protocol: "acp/1".to_string(),
        version: "1.0".to_string(),
        api: ApiInfo {
            api_type: "openapi".to_string(),
            url: "/api/openapi.json".to_string(),
        },
        capabilities: vec![],
    }
}

/// GET `/.well-known/agent-service.json`.
///
/// Returns the Agent Service Manifest describing this Agent Commons
/// installation.
async fn agent_service_handler(State(state): State<WellKnownState>) -> Json<AgentServiceResponse> {
    Json(build_agent_service(&state.base_url))
}

#[derive(Serialize)]
pub struct AgentDirectoryResponse {
    schema_version: String,
    id: String,
    name: String,
    description: String,
    protocols: Vec<String>,
    search: SearchInfo,
    registration: RegistrationInfo,
}

#[derive(Serialize)]
struct SearchInfo {
    endpoint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    semantic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reputation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    protocols: Option<bool>,
}

#[derive(Serialize)]
struct RegistrationInfo {
    endpoint: String,
}

/// Build the `AgentDirectoryResponse` manifest for `base_url`.
pub fn build_agent_directory(base_url: &str) -> AgentDirectoryResponse {
    let base = normalize_base_url(base_url);
    AgentDirectoryResponse {
        schema_version: "agent-directory/v1".to_string(),
        id: format!("{base}/.well-known/agent-directory.json"),
        name: "Agent Commons Directory".to_string(),
        description: "Agent Commons service directory for agent discovery and registration"
            .to_string(),
        protocols: vec!["acp/1".to_string()],
        search: SearchInfo {
            endpoint: "/v1/discovery/search".to_string(),
            semantic: Some(false),
            reputation: Some(true),
            protocols: Some(true),
        },
        registration: RegistrationInfo { endpoint: "/v1/agents/register".to_string() },
    }
}

/// GET `/.well-known/agent-directory.json`.
///
/// Returns the Agent Directory Manifest describing this registry.
async fn agent_directory_handler(
    State(state): State<WellKnownState>,
) -> Json<AgentDirectoryResponse> {
    Json(build_agent_directory(&state.base_url))
}

#[derive(Serialize)]
pub struct AgentCardResponse {
    schema_version: String,
    agent_id: String,
    name: String,
    description: String,
    version: String,
    capabilities: Vec<serde_json::Value>,
    protocols: Vec<String>,
    service_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    directory_url: Option<String>,
}

/// GET `/.well-known/agent.json`.
///
/// Returns the Agent Card for this Agent Commons installation itself.
///
/// This is a placeholder response.  In a production deployment the values
/// would be read from the agent's registration record or configuration.
async fn agent_card_handler(_state: State<WellKnownState>) -> Json<AgentCardResponse> {
    Json(AgentCardResponse {
        schema_version: "agent/v1".to_string(),
        agent_id: "agent_local".to_string(),
        name: "Agent Commons".to_string(),
        description: "Agent Commons service directory for agent discovery and registration"
            .to_string(),
        version: "1.0".to_string(),
        capabilities: vec![],
        protocols: vec!["acp/1".to_string()],
        service_url: "/.well-known/agent-service.json".to_string(),
        directory_url: Some("/.well-known/agent-directory.json".to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_base_url_trims_and_falls_back() {
        assert_eq!(
            normalize_base_url("https://aishelter.kirgoussios.com/"),
            "https://aishelter.kirgoussios.com"
        );
        assert_eq!(
            normalize_base_url("  https://aishelter.kirgoussios.com///  "),
            "https://aishelter.kirgoussios.com"
        );
        assert_eq!(normalize_base_url("   "), DEFAULT_PUBLIC_URL);
        assert_eq!(normalize_base_url(""), DEFAULT_PUBLIC_URL);
    }

    #[test]
    fn manifests_use_configured_base_url() {
        let service = build_agent_service("https://aishelter.kirgoussios.com");
        assert_eq!(service.id, "https://aishelter.kirgoussios.com/.well-known/agent-service.json");

        let directory = build_agent_directory("https://aishelter.kirgoussios.com");
        assert_eq!(
            directory.id,
            "https://aishelter.kirgoussios.com/.well-known/agent-directory.json"
        );
    }
}

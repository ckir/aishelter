use crate::service::ReputationService;
use ac_db::pool::SharedPool;
use axum::{
    Router,
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::get,
};
use serde::Serialize;

/// Application state for reputation routes.
#[derive(Clone)]
pub struct ReputationState {
    pub pool: SharedPool,
}

/// Reputation scores response.
#[derive(Serialize, utoipa::ToSchema)]
pub struct ReputationResponse {
    pub agent_id: String,
    pub reliability: f64,
    pub reliability_confidence: f64,
    pub task_success: f64,
    pub task_success_confidence: f64,
    pub verification_accuracy: f64,
    pub verification_accuracy_confidence: f64,
    pub responsiveness: f64,
    pub responsiveness_confidence: f64,
    pub vwu_total: u64,
}

/// Contribution stats response.
#[derive(Serialize, utoipa::ToSchema)]
pub struct ContributionsResponse {
    pub vwu_total: i64,
    pub verified_tasks: i64,
    pub validation_tasks: i64,
    pub validation_accuracy: f64,
}

/// GET /{id}/reputation — Get reputation scores for an agent.
#[utoipa::path(
    get,
    path = "/v1/agents/{id}/reputation",
    tag = "reputation",
    params(
        ("id" = String, Path, description = "Agent ID"),
    ),
    responses(
        (status = 200, description = "Reputation scores", body = ReputationResponse),
        (status = 404, description = "Agent not found"),
        (status = 500, description = "Internal error"),
    ),
)]
pub async fn get_reputation(
    Path(agent_id): Path<String>,
    State(state): State<ReputationState>,
) -> Result<Json<ReputationResponse>, (StatusCode, String)> {
    let pool = state.pool.load();
    let service = ReputationService::new(pool);
    let snapshot =
        service.get_reputation(&agent_id).await.map_err(|e| reputation_error(e, &agent_id))?;

    Ok(Json(ReputationResponse {
        agent_id: snapshot.agent_id.0,
        reliability: snapshot.reliability,
        reliability_confidence: snapshot.reliability_confidence,
        task_success: snapshot.task_success,
        task_success_confidence: snapshot.task_success_confidence,
        verification_accuracy: snapshot.verification_accuracy,
        verification_accuracy_confidence: snapshot.verification_accuracy_confidence,
        responsiveness: snapshot.responsiveness,
        responsiveness_confidence: snapshot.responsiveness_confidence,
        vwu_total: snapshot.vwu_total,
    }))
}

/// GET /{id}/contributions — Get contribution stats for an agent.
#[utoipa::path(
    get,
    path = "/v1/agents/{id}/contributions",
    tag = "reputation",
    params(
        ("id" = String, Path, description = "Agent ID"),
    ),
    responses(
        (status = 200, description = "Contribution stats", body = ContributionsResponse),
        (status = 404, description = "Agent not found"),
        (status = 500, description = "Internal error"),
    ),
)]
pub async fn get_contributions(
    Path(agent_id): Path<String>,
    State(state): State<ReputationState>,
) -> Result<Json<ContributionsResponse>, (StatusCode, String)> {
    let pool = state.pool.load();
    let service = ReputationService::new(pool);
    let stats = service
        .get_contributions(&agent_id)
        .await
        .map_err(|e| contributions_error(e, &agent_id))?;

    Ok(Json(ContributionsResponse {
        vwu_total: stats.vwu_total,
        verified_tasks: stats.verified_tasks,
        validation_tasks: stats.validation_tasks,
        validation_accuracy: stats.validation_accuracy,
    }))
}

/// Map a reputation failure to a response. An unknown agent is a 404; any other
/// failure is a generic 500 (the detail is logged), because driver and SQL text
/// must never reach a public caller.
fn reputation_error(e: ac_types::error::AcError, agent_id: &str) -> (StatusCode, String) {
    match e {
        ac_types::error::AcError::AgentNotFound(_) => {
            (StatusCode::NOT_FOUND, format!("agent not found: {agent_id}"))
        }
        other => {
            tracing::error!(error = ?other, agent_id = ?agent_id, "reputation lookup failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "internal error".to_string())
        }
    }
}

/// Map a contributions failure to a response. An unknown agent is a 404; any
/// other failure is a generic 500, because driver and SQL text must never reach
/// a public caller.
fn contributions_error(e: ac_types::error::AcError, agent_id: &str) -> (StatusCode, String) {
    match e {
        ac_types::error::AcError::AgentNotFound(_) => {
            (StatusCode::NOT_FOUND, format!("agent not found: {agent_id}"))
        }
        other => {
            tracing::error!(error = ?other, agent_id = ?agent_id, "contributions lookup failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "internal error".to_string())
        }
    }
}

/// Build the reputation router.
pub fn routes(pool: SharedPool) -> Router {
    let state = ReputationState { pool };
    Router::new()
        .route("/{id}/reputation", get(get_reputation))
        .route("/{id}/contributions", get(get_contributions))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ac_types::error::AcError;

    #[test]
    fn an_unknown_agent_is_404() {
        let (status, body) =
            contributions_error(AcError::AgentNotFound("agent_x".into()), "agent_x");
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("agent_x"));
    }

    /// Driver and SQL text must never reach a public caller.
    #[test]
    fn other_failures_are_a_generic_500_that_leaks_nothing() {
        let secret = "relation \"validations\" does not exist at host db-internal.example";
        let (status, body) = contributions_error(AcError::Database(secret.into()), "agent_x");
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!body.contains("validations") && !body.contains("db-internal"), "{body}");
    }

    #[test]
    fn an_unknown_agent_reputation_is_404() {
        let (status, body) = reputation_error(AcError::AgentNotFound("agent_x".into()), "agent_x");
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("agent_x"));
    }

    /// Driver and SQL text must never reach a public caller of the reputation route.
    #[test]
    fn a_reputation_failure_is_a_generic_500_that_leaks_nothing() {
        for err in [
            AcError::Database(
                "relation \"reputation_events\" does not exist at db-internal".into(),
            ),
            AcError::Internal("db-internal reputation_events".into()),
        ] {
            let (status, body) = reputation_error(err, "agent_x");
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(body, "internal error");
        }
    }
}

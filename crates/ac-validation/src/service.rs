//! Validation service with database access.
//!
//! [`ValidationService`] coordinates the full validation workflow:
//! recording validator votes, computing quorum, and updating task status.

use ac_types::error::AcError;
use ac_types::task::TaskStatus;
use sqlx::{PgPool, Row};

use crate::quorum::QuorumDecision;

/// A single validation decision recorded by a validator.
#[derive(Debug, serde::Serialize, sqlx::FromRow)]
pub struct Validation {
    /// Unique validation record ID.
    pub id: i64,
    /// The task this validation pertains to.
    pub task_id: String,
    /// The validator agent's ID.
    pub validator_agent_id: String,
    /// The validator's decision: `"approve"` or `"reject"`.
    pub decision: String,
    /// Optional reasoning provided by the validator.
    pub reasoning: Option<String>,
    /// When the validation was recorded.
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Service for managing task validations.
///
/// Handles the core validation workflow (§20-22): recording validator
/// votes, computing quorum decisions via [`QuorumResult`](crate::quorum::QuorumResult),
/// and transitioning the task to its final status when quorum is reached.
pub struct ValidationService {
    /// Database connection pool.
    pool: PgPool,
}

impl ValidationService {
    /// Create a new validation service with the given database pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Submit a validation decision for a task.
    ///
    /// Runs in one transaction that locks the task row, so concurrent votes
    /// are counted one at a time and nothing is accepted after quorum:
    ///
    /// 1. `decision` must be `"approve"` or `"reject"` (else 400).
    /// 2. The task must be `SUBMITTED` or `VERIFYING` (else 409).
    /// 3. The validator must be eligible: in `requester` mode only the
    ///    requester, otherwise anyone except the requester and the assignee
    ///    (else 403).
    /// 4. The vote is recorded (a repeat by the same validator is a no-op).
    /// 5. Votes are counted. Below quorum the task becomes `VERIFYING`;
    ///    at quorum it becomes `VERIFIED`, `REJECTED` or `DISPUTED`, all
    ///    terminal.
    ///
    /// # Returns
    ///
    /// The [`QuorumDecision`] reflecting the current collective vote.
    pub async fn validate_task(
        &self,
        task_id: &str,
        validator_agent_id: &str,
        decision: &str,
        reasoning: Option<&str>,
    ) -> Result<QuorumDecision, AcError> {
        if decision != "approve" && decision != "reject" {
            return Err(AcError::InvalidRequest(format!(
                "decision must be \"approve\" or \"reject\", got {decision:?}"
            )));
        }
        let db = |e: sqlx::Error| AcError::Database(e.to_string());
        let mut tx = self.pool.begin().await.map_err(db)?;

        let row = sqlx::query(
            "SELECT status, requester_agent_id, assigned_agent_id, verification_method,
                    required_validators
             FROM tasks WHERE task_id = $1 FOR UPDATE",
        )
        .bind(task_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db)?
        .ok_or_else(|| AcError::TaskNotFound(task_id.to_string()))?;
        let status: String = row.get("status");
        let requester: String = row.get("requester_agent_id");
        let assignee: Option<String> = row.get("assigned_agent_id");
        let method: String = row.get("verification_method");
        let required_validators: i32 = row.get("required_validators");

        let status: TaskStatus = status
            .parse()
            .map_err(|_| AcError::Internal(format!("invalid task status: {status}")))?;
        if !matches!(status, TaskStatus::Submitted | TaskStatus::Verifying) {
            return Err(AcError::InvalidTaskTransition {
                from: status.to_string(),
                to: TaskStatus::Verifying.to_string(),
            });
        }

        if method == "requester" {
            if validator_agent_id != requester {
                return Err(AcError::Forbidden(
                    "only the requester may validate this task".to_string(),
                ));
            }
        } else if validator_agent_id == requester || assignee.as_deref() == Some(validator_agent_id)
        {
            return Err(AcError::Forbidden(
                "the requester and the assignee cannot validate their own task".to_string(),
            ));
        }

        // Record the validator's vote (idempotent: the first vote stands).
        sqlx::query(
            "INSERT INTO validations (task_id, validator_agent_id, decision, reasoning)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (task_id, validator_agent_id) DO NOTHING",
        )
        .bind(task_id)
        .bind(validator_agent_id)
        .bind(decision)
        .bind(reasoning)
        .execute(&mut *tx)
        .await
        .map_err(db)?;

        let (approvals, rejections): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*) FILTER (WHERE decision = 'approve'),
                    COUNT(*) FILTER (WHERE decision = 'reject')
             FROM validations WHERE task_id = $1",
        )
        .bind(task_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;

        let quorum = crate::quorum::QuorumResult {
            approved: approvals as usize,
            rejected: rejections as usize,
            required: required_validators as usize,
        };
        let decision_result = quorum.decision();
        let new_status = quorum.next_status();

        if new_status != status {
            sqlx::query("UPDATE tasks SET status = $1, updated_at = NOW() WHERE task_id = $2")
                .bind(new_status.as_str())
                .bind(task_id)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
        }
        tx.commit().await.map_err(db)?;

        Ok(decision_result)
    }

    /// Retrieve all validation decisions for a task.
    ///
    /// Returns the full vote history ordered by creation time,
    /// useful for auditing disputes (§22).
    pub async fn get_validations(&self, task_id: &str) -> Result<Vec<Validation>, AcError> {
        sqlx::query_as::<_, Validation>(
            "SELECT id, task_id, validator_agent_id, decision, reasoning, created_at
             FROM validations WHERE task_id = $1 ORDER BY created_at",
        )
        .bind(task_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AcError::Database(e.to_string()))
    }
}

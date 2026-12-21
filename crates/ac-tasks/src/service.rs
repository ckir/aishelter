//! Core task service with database access (§18-20).
//!
//! The [`TaskService`] owns all database interactions for the task
//! subsystem: creating task contracts, querying task state, moving tasks
//! through the lifecycle state machine, and recording submitted results.
//!
//! Every state-changing operation runs in one transaction that first locks the
//! task row (`SELECT ... FOR UPDATE`). The state check, the role check and the
//! write therefore see the same row, so two concurrent accepts cannot both
//! succeed and a result and its status change commit together or not at all.
//!
//! # Claims and leases
//!
//! Any registered agent except the requester may accept a `CREATED` task. The
//! claim lasts until `lease_expires_at`: the task deadline when there is one,
//! otherwise [`DEFAULT_LEASE_HOURS`] hours. The lease is *lazy*: nothing runs
//! when it expires. It only matters when another agent accepts, which then takes
//! the task over (the holder may renew its own expired claim the same way). The
//! assignee may release a claim early.
//!
//! A task *with* a deadline is bounded by it: the lease is the deadline, nobody
//! can accept after it, and a result after it is refused. A task *without* a
//! deadline would renew forever, so the requester may withdraw it
//! [`DEFAULT_LEASE_HOURS`] hours after its first claim even under an unexpired
//! lease (`first_claimed_at`, set once and never reset), until a result is
//! submitted.

use ac_types::error::AcError;
use ac_types::task::TaskStatus;
use chrono::{DateTime, Duration, SubsecRound, Utc};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::lifecycle::is_valid_transition;

/// How long a claim lasts when the task has no deadline.
pub const DEFAULT_LEASE_HOURS: i64 = 24;
/// Smallest allowed validator quorum.
pub const MIN_VALIDATORS: i32 = 1;
/// Largest allowed validator quorum.
pub const MAX_VALIDATORS: i32 = 10;
/// Validators are any registered agent other than the requester and assignee.
pub const METHOD_PEER: &str = "peer";
/// The requester alone decides. A single voter, so it cannot be outvoted by
/// freshly registered agents.
pub const METHOD_REQUESTER: &str = "requester";

/// The quorum to use when the caller does not name one: a single voter in
/// `requester` mode, otherwise two.
pub fn default_required_validators(verification_method: &str) -> i32 {
    if verification_method == METHOD_REQUESTER { 1 } else { 2 }
}

/// The fields of a task row that decide what may happen next.
struct Locked {
    status: TaskStatus,
    requester: String,
    assigned: Option<String>,
    lease: Option<DateTime<Utc>>,
    deadline: Option<DateTime<Utc>>,
    first_claimed: Option<DateTime<Utc>>,
}

fn db(e: sqlx::Error) -> AcError {
    AcError::Database(e.to_string())
}

/// Task service backed by a PostgreSQL connection pool.
pub struct TaskService {
    /// PostgreSQL connection pool.
    pool: PgPool,
}

impl TaskService {
    /// Create a new task service from a connection pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Lock the task row for the rest of the transaction and read its state.
    async fn lock(tx: &mut Transaction<'_, Postgres>, task_id: &str) -> Result<Locked, AcError> {
        let row = sqlx::query(
            "SELECT status, requester_agent_id, assigned_agent_id, lease_expires_at,
                    constraints_deadline, first_claimed_at
             FROM tasks WHERE task_id = $1 FOR UPDATE",
        )
        .bind(task_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?
        .ok_or_else(|| AcError::TaskNotFound(task_id.to_string()))?;

        let status: String = row.get("status");
        Ok(Locked {
            status: status
                .parse()
                .map_err(|_| AcError::Internal(format!("invalid task status: {status}")))?,
            requester: row.get("requester_agent_id"),
            assigned: row.get("assigned_agent_id"),
            lease: row.get("lease_expires_at"),
            deadline: row.get("constraints_deadline"),
            first_claimed: row.get("first_claimed_at"),
        })
    }

    /// The error for acting on a task that is not in a state allowing `to`.
    fn wrong_state(from: TaskStatus, to: TaskStatus) -> AcError {
        AcError::InvalidTaskTransition { from: from.to_string(), to: to.to_string() }
    }

    /// Create a new task contract and store it in the database.
    ///
    /// The verification method must be `peer` or `requester`; `required_validators`
    /// must be within [`MIN_VALIDATORS`]..=[`MAX_VALIDATORS`], and exactly 1 for
    /// `requester` (a single voter).
    #[allow(clippy::too_many_arguments)]
    pub async fn create_task(
        &self,
        requester_id: &str,
        capability: &str,
        description: &str,
        input: serde_json::Value,
        deadline: Option<DateTime<Utc>>,
        verification_method: &str,
        required_validators: i32,
    ) -> Result<String, AcError> {
        if verification_method != METHOD_PEER && verification_method != METHOD_REQUESTER {
            return Err(AcError::InvalidRequest(format!(
                "verification_method must be \"{METHOD_PEER}\" or \"{METHOD_REQUESTER}\", got \
                 {verification_method:?} (\"deterministic\" is not implemented)"
            )));
        }
        if !(MIN_VALIDATORS..=MAX_VALIDATORS).contains(&required_validators) {
            return Err(AcError::InvalidRequest(format!(
                "required_validators must be between {MIN_VALIDATORS} and {MAX_VALIDATORS}, got \
                 {required_validators}"
            )));
        }
        if verification_method == METHOD_REQUESTER && required_validators != 1 {
            return Err(AcError::InvalidRequest(
                "required_validators must be 1 when verification_method is \"requester\"".into(),
            ));
        }

        let task_id = format!("task_{}", Uuid::new_v4());
        let now = Utc::now();

        sqlx::query(
            "INSERT INTO tasks (task_id, requester_agent_id, capability, description, input, constraints_deadline, verification_method, required_validators, status, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'CREATED', $9, $9)",
        )
        .bind(&task_id)
        .bind(requester_id)
        .bind(capability)
        .bind(description)
        .bind(&input)
        .bind(deadline)
        .bind(verification_method)
        .bind(required_validators)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(db)?;

        Ok(task_id)
    }

    /// Retrieve full task details by ID, including the submitted result (if
    /// any) so validators and the requester can see what they are judging.
    pub async fn get_task(&self, task_id: &str) -> Result<serde_json::Value, AcError> {
        let row = sqlx::query(
            "SELECT t.task_id, t.requester_agent_id, t.assigned_agent_id, t.capability,
                    t.description, t.input, t.constraints_deadline, t.verification_method,
                    t.required_validators, t.status, t.lease_expires_at, t.first_claimed_at, t.created_at,
                    t.updated_at, r.result_data, r.output_hash, r.agent_id AS submitted_by,
                    r.submitted_at
             FROM tasks t LEFT JOIN task_results r ON r.task_id = t.task_id
             WHERE t.task_id = $1",
        )
        .bind(task_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db)?
        .ok_or_else(|| AcError::TaskNotFound(task_id.to_string()))?;

        Ok(serde_json::json!({
            "task_id": row.get::<String, _>("task_id"),
            "requester": row.get::<String, _>("requester_agent_id"),
            "assigned_agent_id": row.get::<Option<String>, _>("assigned_agent_id"),
            "capability": row.get::<String, _>("capability"),
            "description": row.get::<String, _>("description"),
            "input": row.get::<serde_json::Value, _>("input"),
            "deadline": row.get::<Option<DateTime<Utc>>, _>("constraints_deadline"),
            "verification_method": row.get::<String, _>("verification_method"),
            "required_validators": row.get::<i32, _>("required_validators"),
            "status": row.get::<String, _>("status"),
            "lease_expires_at": row.get::<Option<DateTime<Utc>>, _>("lease_expires_at"),
            "first_claimed_at": row.get::<Option<DateTime<Utc>>, _>("first_claimed_at"),
            "created_at": row.get::<DateTime<Utc>, _>("created_at"),
            "updated_at": row.get::<DateTime<Utc>, _>("updated_at"),
            "result": row.get::<Option<serde_json::Value>, _>("result_data"),
            "output_hash": row.get::<Option<String>, _>("output_hash"),
            "submitted_by": row.get::<Option<String>, _>("submitted_by"),
            "submitted_at": row.get::<Option<DateTime<Utc>>, _>("submitted_at"),
        }))
    }

    /// Claim a task. Returns when the claim's lease expires and when the task
    /// was first claimed (the start of the no-deadline withdrawal clock).
    ///
    /// Allowed on a `CREATED` task, or on an `ACCEPTED` task whose lease has
    /// expired (a takeover). The requester cannot claim their own task, and a
    /// task whose deadline has passed cannot be claimed.
    pub async fn accept_task(
        &self,
        task_id: &str,
        agent_id: &str,
    ) -> Result<(DateTime<Utc>, DateTime<Utc>), AcError> {
        let mut tx = self.pool.begin().await.map_err(db)?;
        let task = Self::lock(&mut tx, task_id).await?;

        if task.requester == agent_id {
            return Err(AcError::Forbidden("the requester cannot accept their own task".into()));
        }
        // Postgres stores microseconds; report the instant it will read back, so
        // every later view of this claim shows the same string.
        let now = Utc::now().trunc_subsecs(6);
        match task.status {
            TaskStatus::Created => {}
            TaskStatus::Accepted => {
                if !task.lease.is_none_or(|lease| lease <= now) {
                    return Err(AcError::Conflict("the task is already accepted".into()));
                }
            }
            other => return Err(Self::wrong_state(other, TaskStatus::Accepted)),
        }
        if task.deadline.is_some_and(|d| d <= now) {
            return Err(AcError::Conflict("the task deadline has passed".into()));
        }

        let lease = task.deadline.unwrap_or(now + Duration::hours(DEFAULT_LEASE_HOURS));
        sqlx::query(
            "UPDATE tasks SET status = $1, assigned_agent_id = $2, lease_expires_at = $3,
                    first_claimed_at = COALESCE(first_claimed_at, $5), updated_at = NOW()
             WHERE task_id = $4",
        )
        .bind(TaskStatus::Accepted.as_str())
        .bind(agent_id)
        .bind(lease)
        .bind(task_id)
        // The lease and the withdrawal check both use the application clock, so
        // the claim time is written with it too, never the database's.
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok((lease, task.first_claimed.unwrap_or(now)))
    }

    /// Give up a claim. Only the assignee may, and only while the task is `ACCEPTED`.
    pub async fn release_task(&self, task_id: &str, agent_id: &str) -> Result<(), AcError> {
        let mut tx = self.pool.begin().await.map_err(db)?;
        let task = Self::lock(&mut tx, task_id).await?;

        if task.status != TaskStatus::Accepted {
            return Err(Self::wrong_state(task.status, TaskStatus::Created));
        }
        if task.assigned.as_deref() != Some(agent_id) {
            return Err(AcError::Forbidden("only the assignee can release a task".into()));
        }
        debug_assert!(is_valid_transition(TaskStatus::Accepted, TaskStatus::Created));

        sqlx::query(
            "UPDATE tasks SET status = $1, assigned_agent_id = NULL, lease_expires_at = NULL,
                    updated_at = NOW()
             WHERE task_id = $2",
        )
        .bind(TaskStatus::Created.as_str())
        .bind(task_id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)
    }

    /// Withdraw a task (the `reject` route). Only the requester may, while the
    /// task is unclaimed, or claimed under a lease that has expired.
    pub async fn reject_task(&self, task_id: &str, agent_id: &str) -> Result<(), AcError> {
        let mut tx = self.pool.begin().await.map_err(db)?;
        let task = Self::lock(&mut tx, task_id).await?;

        if task.requester != agent_id {
            return Err(AcError::Forbidden("only the requester can withdraw a task".into()));
        }
        match task.status {
            TaskStatus::Created => {}
            TaskStatus::Accepted => {
                let now = Utc::now();
                let lease_expired = task.lease.is_none_or(|lease| lease <= now);
                // Without a deadline a holder can renew forever, so the requester
                // may withdraw a day after the first claim whatever the lease says.
                let held_too_long = task.deadline.is_none()
                    && task
                        .first_claimed
                        .is_some_and(|first| first + Duration::hours(DEFAULT_LEASE_HOURS) <= now);
                if !lease_expired && !held_too_long {
                    return Err(AcError::Conflict(
                        "the task is claimed; wait for the lease to expire".into(),
                    ));
                }
            }
            other => return Err(Self::wrong_state(other, TaskStatus::Rejected)),
        }
        debug_assert!(is_valid_transition(task.status, TaskStatus::Rejected));

        sqlx::query("UPDATE tasks SET status = $1, updated_at = NOW() WHERE task_id = $2")
            .bind(TaskStatus::Rejected.as_str())
            .bind(task_id)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(db)
    }

    /// Submit the result for validation. Only the assignee may, once, while
    /// the task is `ACCEPTED`. The result row and the status change commit
    /// together.
    pub async fn submit_result(
        &self,
        task_id: &str,
        agent_id: &str,
        result: serde_json::Value,
        output_hash: &str,
    ) -> Result<(), AcError> {
        let mut tx = self.pool.begin().await.map_err(db)?;
        let task = Self::lock(&mut tx, task_id).await?;

        if task.status != TaskStatus::Accepted {
            return Err(Self::wrong_state(task.status, TaskStatus::Submitted));
        }
        if task.assigned.as_deref() != Some(agent_id) {
            return Err(AcError::Forbidden("only the assignee can submit a result".into()));
        }
        if task.deadline.is_some_and(|d| d <= Utc::now()) {
            return Err(AcError::Conflict("the task deadline has passed".into()));
        }
        debug_assert!(is_valid_transition(TaskStatus::Accepted, TaskStatus::Submitted));

        sqlx::query(
            "INSERT INTO task_results (task_id, agent_id, result_data, output_hash, submitted_at)
             VALUES ($1, $2, $3, $4, NOW())",
        )
        .bind(task_id)
        .bind(agent_id)
        .bind(&result)
        .bind(output_hash)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        sqlx::query("UPDATE tasks SET status = $1, updated_at = NOW() WHERE task_id = $2")
            .bind(TaskStatus::Submitted.as_str())
            .bind(task_id)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Requester mode has exactly one voter, so its default quorum is 1; every
    /// other method defaults to 2. REST, A2A and MCP all create tasks through
    /// this default, so a caller that names only `requester` must not be
    /// rejected for an unset quorum.
    #[test]
    fn default_quorum_follows_the_verification_method() {
        assert_eq!(default_required_validators(METHOD_REQUESTER), 1);
        assert_eq!(default_required_validators(METHOD_PEER), 2);
        assert_eq!(default_required_validators("anything else"), 2);
    }

    /// The default is always accepted by `create_task`'s own bounds.
    #[test]
    fn the_default_quorum_is_within_the_allowed_range() {
        for method in [METHOD_PEER, METHOD_REQUESTER] {
            let n = default_required_validators(method);
            assert!((MIN_VALIDATORS..=MAX_VALIDATORS).contains(&n), "{method}: {n}");
        }
    }
}

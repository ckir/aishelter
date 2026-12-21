//! The task lifecycle: create, claim (accept) with a lazily-expiring lease,
//! release, withdraw (reject), and submit a result.
//!
//! Published flow: any registered agent except the requester may accept a
//! `CREATED` task (first writer wins). The claim lasts until `lease_expires_at`
//! (the task deadline, else 24 hours); the next accept after expiry takes the
//! task over. The assignee may release early. Only the requester may withdraw
//! (`/reject`) an unclaimed task, or one whose lease has expired. Only the
//! assignee may submit a result.

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::harness::TestApp;

async fn row(
    app: &TestApp,
    task: &str,
) -> (String, Option<String>, Option<chrono::DateTime<chrono::Utc>>) {
    sqlx::query_as(
        "SELECT status, assigned_agent_id, lease_expires_at FROM tasks WHERE task_id = $1",
    )
    .bind(task)
    .fetch_one(app.pool())
    .await
    .unwrap()
}

async fn expire_lease(app: &TestApp, task: &str) {
    sqlx::query(
        "UPDATE tasks SET lease_expires_at = NOW() - interval '1 minute' WHERE task_id = $1",
    )
    .bind(task)
    .execute(app.pool())
    .await
    .unwrap();
}

async fn post(app: &TestApp, who: &crate::harness::TestAgent, path: &str) -> StatusCode {
    let body = json!({ "agent_id": who.id });
    TestApp::status(&app.send_signed(who, "POST", path, Some(&body)).await)
}

// --- accept -----------------------------------------------------------------

#[tokio::test]
async fn a_fresh_task_can_be_accepted_by_another_agent() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;

    let resp = app.accept_task(&worker, &task).await;
    assert_eq!(TestApp::status(&resp), StatusCode::OK);
    let body: Value = TestApp::json_body(resp).await;
    assert_eq!(body["status"], "ACCEPTED");
    assert!(body["lease_expires_at"].is_string(), "the claim reports its lease: {body}");
    assert!(
        body["first_claimed_at"].is_string(),
        "the claim reports when the task was first claimed (the withdrawal clock): {body}"
    );

    let (status, assigned, lease) = row(&app, &task).await;
    assert_eq!(status, "ACCEPTED", "stored in the canonical upper-case form");
    assert_eq!(assigned.as_deref(), Some(worker.id.as_str()));
    assert!(lease.is_some());
}

#[tokio::test]
async fn the_requester_cannot_accept_their_own_task() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let task = app.create_task(&requester).await;

    let resp = app.accept_task(&requester, &task).await;
    assert_eq!(TestApp::status(&resp), StatusCode::FORBIDDEN);
    assert_eq!(app.task_status(&task).await, "CREATED");
}

#[tokio::test]
async fn accepting_an_unknown_task_is_404() {
    let app = TestApp::setup().await;
    let worker = app.register_agent().await;
    let resp = app.accept_task(&worker, "task_does-not-exist").await;
    assert_eq!(TestApp::status(&resp), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_second_accept_during_the_lease_conflicts() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let first = app.register_agent().await;
    let second = app.register_agent().await;
    let task = app.create_task(&requester).await;

    assert_eq!(TestApp::status(&app.accept_task(&first, &task).await), StatusCode::OK);
    assert_eq!(TestApp::status(&app.accept_task(&second, &task).await), StatusCode::CONFLICT);

    let (_, assigned, _) = row(&app, &task).await;
    assert_eq!(assigned.as_deref(), Some(first.id.as_str()), "the first claim stands");
}

#[tokio::test]
async fn concurrent_accepts_have_exactly_one_winner() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let (a, b, c, d) = (
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
    );
    let task = app.create_task(&requester).await;

    let (ra, rb, rc, rd) = tokio::join!(
        app.accept_task(&a, &task),
        app.accept_task(&b, &task),
        app.accept_task(&c, &task),
        app.accept_task(&d, &task),
    );
    let codes: Vec<StatusCode> = [ra, rb, rc, rd].iter().map(TestApp::status).collect();
    let wins = codes.iter().filter(|c| **c == StatusCode::OK).count();
    let conflicts = codes.iter().filter(|c| **c == StatusCode::CONFLICT).count();
    assert_eq!((wins, conflicts), (1, 3), "one winner, three conflicts: {codes:?}");

    let (_, assigned, _) = row(&app, &task).await;
    let winner = [&a, &b, &c, &d]
        .iter()
        .zip(&codes)
        .find(|(_, code)| **code == StatusCode::OK)
        .map(|(agent, _)| agent.id.clone());
    assert_eq!(assigned, winner, "the stored assignee is the agent that got 200");
}

#[tokio::test]
async fn the_lease_defaults_to_24_hours() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;

    let within: bool = sqlx::query_scalar(
        "SELECT lease_expires_at > NOW() + interval '23 hours 58 minutes'
            AND lease_expires_at < NOW() + interval '24 hours 2 minutes'
         FROM tasks WHERE task_id = $1",
    )
    .bind(&task)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert!(within);
}

#[tokio::test]
async fn the_lease_follows_the_task_deadline() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let deadline = (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339();
    let body = json!({
        "requester": requester.id, "capability": "x", "description": "d", "input": {},
        "verification_method": "peer", "required_validators": 2, "deadline": deadline
    });
    let resp = app.send_signed(&requester, "POST", "/v1/tasks", Some(&body)).await;
    let created: Value = TestApp::json_body(resp).await;
    let task = created["task_id"].as_str().unwrap().to_string();

    app.accept_task(&worker, &task).await;
    let same: bool = sqlx::query_scalar(
        "SELECT lease_expires_at = constraints_deadline FROM tasks WHERE task_id = $1",
    )
    .bind(&task)
    .fetch_one(app.pool())
    .await
    .unwrap();
    assert!(same, "a deadline bounds the lease");
}

#[tokio::test]
async fn a_task_whose_deadline_has_passed_cannot_be_accepted() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let body = json!({
        "requester": requester.id, "capability": "x", "description": "d", "input": {},
        "verification_method": "peer", "required_validators": 2,
        "deadline": (chrono::Utc::now() - chrono::Duration::hours(1)).to_rfc3339()
    });
    let resp = app.send_signed(&requester, "POST", "/v1/tasks", Some(&body)).await;
    let created: Value = TestApp::json_body(resp).await;
    let task = created["task_id"].as_str().unwrap().to_string();

    assert_eq!(TestApp::status(&app.accept_task(&worker, &task).await), StatusCode::CONFLICT);
    assert_eq!(app.task_status(&task).await, "CREATED");
}

#[tokio::test]
async fn an_expired_lease_lets_another_agent_take_the_task_over() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let vanished = app.register_agent().await;
    let successor = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&vanished, &task).await;
    expire_lease(&app, &task).await;

    assert_eq!(TestApp::status(&app.accept_task(&successor, &task).await), StatusCode::OK);
    let (status, assigned, lease) = row(&app, &task).await;
    assert_eq!(status, "ACCEPTED");
    assert_eq!(assigned.as_deref(), Some(successor.id.as_str()));
    assert!(lease.unwrap() > chrono::Utc::now(), "the new claim has a fresh lease");

    // The agent that lost the task can no longer submit for it.
    assert_eq!(TestApp::status(&app.submit_result(&vanished, &task).await), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_expired_claim_nobody_took_over_can_still_be_submitted() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    expire_lease(&app, &task).await;

    // Expiry only matters once someone else claims the task.
    assert_eq!(TestApp::status(&app.submit_result(&worker, &task).await), StatusCode::OK);
    assert_eq!(app.task_status(&task).await, "SUBMITTED");
}

// --- release ----------------------------------------------------------------

#[tokio::test]
async fn the_assignee_can_release_and_the_task_is_open_again() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let other = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;

    assert_eq!(post(&app, &worker, &format!("/v1/tasks/{task}/release")).await, StatusCode::OK);
    let (status, assigned, lease) = row(&app, &task).await;
    assert_eq!((status.as_str(), assigned, lease), ("CREATED", None, None));

    assert_eq!(TestApp::status(&app.accept_task(&other, &task).await), StatusCode::OK);
}

#[tokio::test]
async fn only_the_assignee_can_release() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    let path = format!("/v1/tasks/{task}/release");

    assert_eq!(post(&app, &requester, &path).await, StatusCode::FORBIDDEN);
    let (_, assigned, _) = row(&app, &task).await;
    assert_eq!(assigned.as_deref(), Some(worker.id.as_str()));
}

#[tokio::test]
async fn releasing_an_unclaimed_task_conflicts() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;
    let path = format!("/v1/tasks/{task}/release");
    assert_eq!(post(&app, &worker, &path).await, StatusCode::CONFLICT);
}

// --- reject (the requester withdraws) ----------------------------------------

#[tokio::test]
async fn the_requester_can_withdraw_an_unclaimed_task() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let task = app.create_task(&requester).await;

    assert_eq!(post(&app, &requester, &format!("/v1/tasks/{task}/reject")).await, StatusCode::OK);
    assert_eq!(app.task_status(&task).await, "REJECTED");
    // A withdrawn task can no longer be claimed.
    let worker = app.register_agent().await;
    assert_eq!(TestApp::status(&app.accept_task(&worker, &task).await), StatusCode::CONFLICT);
}

#[tokio::test]
async fn only_the_requester_can_withdraw() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let stranger = app.register_agent().await;
    let task = app.create_task(&requester).await;

    assert_eq!(
        post(&app, &stranger, &format!("/v1/tasks/{task}/reject")).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.task_status(&task).await, "CREATED");
}

#[tokio::test]
async fn a_task_under_an_active_lease_cannot_be_withdrawn_until_it_expires() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    let path = format!("/v1/tasks/{task}/reject");

    assert_eq!(post(&app, &requester, &path).await, StatusCode::CONFLICT);
    assert_eq!(app.task_status(&task).await, "ACCEPTED");

    expire_lease(&app, &task).await;
    assert_eq!(post(&app, &requester, &path).await, StatusCode::OK);
    assert_eq!(app.task_status(&task).await, "REJECTED");
}

// --- the withdrawal clock (no-deadline tasks only) ---------------------------

async fn age_first_claim(app: &TestApp, task: &str, hours: i64) {
    sqlx::query("UPDATE tasks SET first_claimed_at = NOW() - make_interval(hours => $2::int) WHERE task_id = $1")
        .bind(task)
        .bind(hours as i32)
        .execute(app.pool())
        .await
        .unwrap();
}

async fn first_claimed_at(app: &TestApp, task: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    sqlx::query_scalar("SELECT first_claimed_at FROM tasks WHERE task_id = $1")
        .bind(task)
        .fetch_one(app.pool())
        .await
        .unwrap()
}

async fn create_with_deadline(app: &TestApp, requester: &crate::harness::TestAgent) -> String {
    let body = json!({
        "requester": requester.id, "capability": "x", "description": "d", "input": {},
        "verification_method": "peer", "required_validators": 2,
        "deadline": (chrono::Utc::now() + chrono::Duration::days(7)).to_rfc3339()
    });
    let resp = app.send_signed(requester, "POST", "/v1/tasks", Some(&body)).await;
    let created: Value = TestApp::json_body(resp).await;
    created["task_id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn the_first_claim_is_recorded_once_and_shown_on_the_task() {
    let app = TestApp::setup().await;
    let (requester, worker, other) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.create_task(&requester).await;

    let shown: Value = TestApp::json_body(app.get(&format!("/v1/tasks/{task}")).await).await;
    assert!(shown["data"]["first_claimed_at"].is_null(), "unclaimed: {shown}");

    app.accept_task(&worker, &task).await;
    let first = first_claimed_at(&app, &task).await.expect("set on the first accept");
    let shown: Value = TestApp::json_body(app.get(&format!("/v1/tasks/{task}")).await).await;
    assert!(shown["data"]["first_claimed_at"].is_string(), "claimed: {shown}");

    // A release and a later claim by someone else do not move the clock.
    post(&app, &worker, &format!("/v1/tasks/{task}/release")).await;
    app.accept_task(&other, &task).await;
    assert_eq!(first_claimed_at(&app, &task).await, Some(first));
}

#[tokio::test]
async fn every_accept_reports_the_original_first_claim_time() {
    let app = TestApp::setup().await;
    let (requester, a, b) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.create_task(&requester).await;

    let first: Value = TestApp::json_body(app.accept_task(&a, &task).await).await;
    post(&app, &a, &format!("/v1/tasks/{task}/release")).await;
    let again: Value = TestApp::json_body(app.accept_task(&b, &task).await).await;
    assert_eq!(first["first_claimed_at"], again["first_claimed_at"], "release does not move it");

    // A takeover after the lease expired reports it too.
    expire_lease(&app, &task).await;
    let takeover: Value = TestApp::json_body(app.accept_task(&a, &task).await).await;
    assert_eq!(first["first_claimed_at"], takeover["first_claimed_at"], "nor does a takeover");
}

#[tokio::test]
async fn a_no_deadline_task_can_be_withdrawn_a_day_after_its_first_claim() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    let path = format!("/v1/tasks/{task}/reject");

    age_first_claim(&app, &task, 23).await;
    assert_eq!(post(&app, &requester, &path).await, StatusCode::CONFLICT, "23h: still protected");

    age_first_claim(&app, &task, 25).await;
    assert_eq!(post(&app, &requester, &path).await, StatusCode::OK, "25h: lease still active");
    assert_eq!(app.task_status(&task).await, "REJECTED");
}

#[tokio::test]
async fn releasing_and_reclaiming_does_not_reset_the_withdrawal_clock() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    age_first_claim(&app, &task, 25).await;

    // The hoarding loop: give the claim back and take it again for a fresh lease.
    assert_eq!(post(&app, &worker, &format!("/v1/tasks/{task}/release")).await, StatusCode::OK);
    assert_eq!(TestApp::status(&app.accept_task(&worker, &task).await), StatusCode::OK);

    assert_eq!(post(&app, &requester, &format!("/v1/tasks/{task}/reject")).await, StatusCode::OK);
    assert_eq!(app.task_status(&task).await, "REJECTED");
}

#[tokio::test]
async fn a_task_with_a_deadline_keeps_its_lease_until_the_deadline() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let task = create_with_deadline(&app, &requester).await;
    app.accept_task(&worker, &task).await;
    age_first_claim(&app, &task, 25).await;

    // 25 hours in, the 7-day lease still protects the worker.
    assert_eq!(
        post(&app, &requester, &format!("/v1/tasks/{task}/reject")).await,
        StatusCode::CONFLICT
    );
    assert_eq!(app.task_status(&task).await, "ACCEPTED");
}

#[tokio::test]
async fn the_withdrawal_clock_stops_once_a_result_is_submitted() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 2).await;
    age_first_claim(&app, &task, 48).await;
    assert_eq!(
        post(&app, &requester, &format!("/v1/tasks/{task}/reject")).await,
        StatusCode::CONFLICT
    );
    assert_eq!(app.task_status(&task).await, "SUBMITTED");
}

// --- result -----------------------------------------------------------------

#[tokio::test]
async fn a_result_cannot_be_submitted_before_the_task_is_accepted() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;

    assert_eq!(TestApp::status(&app.submit_result(&worker, &task).await), StatusCode::CONFLICT);
    assert_eq!(app.task_status(&task).await, "CREATED");
}

#[tokio::test]
async fn only_the_assignee_can_submit_a_result() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let stranger = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;

    assert_eq!(TestApp::status(&app.submit_result(&stranger, &task).await), StatusCode::FORBIDDEN);
    assert_eq!(TestApp::status(&app.submit_result(&requester, &task).await), StatusCode::FORBIDDEN);
    assert_eq!(app.task_status(&task).await, "ACCEPTED");
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM task_results WHERE task_id = $1")
        .bind(&task)
        .fetch_one(app.pool())
        .await
        .unwrap();
    assert_eq!(stored, 0, "a refused submission stores nothing");
}

#[tokio::test]
async fn a_submitted_result_is_stored_and_shown_on_the_task() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;

    let resp = app.submit_result(&worker, &task).await;
    assert_eq!(TestApp::status(&resp), StatusCode::OK);
    let body: Value = TestApp::json_body(resp).await;
    assert_eq!(body["status"], "SUBMITTED");
    assert_eq!(app.task_status(&task).await, "SUBMITTED");

    let resp = app.get(&format!("/v1/tasks/{task}")).await;
    let shown: Value = TestApp::json_body(resp).await;
    let data = &shown["data"];
    assert_eq!(data["status"], "SUBMITTED");
    assert_eq!(data["result"], json!({ "answer": 42 }));
    assert_eq!(data["output_hash"], "abc123");
    assert_eq!(data["submitted_by"], worker.id.as_str());
}

#[tokio::test]
async fn a_result_after_the_task_deadline_is_refused() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let task = create_with_deadline(&app, &requester).await;
    app.accept_task(&worker, &task).await;
    sqlx::query("UPDATE tasks SET constraints_deadline = NOW() - interval '1 minute', lease_expires_at = NOW() - interval '1 minute' WHERE task_id = $1")
        .bind(&task)
        .execute(app.pool())
        .await
        .unwrap();

    assert_eq!(TestApp::status(&app.submit_result(&worker, &task).await), StatusCode::CONFLICT);
    assert_eq!(app.task_status(&task).await, "ACCEPTED");
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM task_results WHERE task_id = $1")
        .bind(&task)
        .fetch_one(app.pool())
        .await
        .unwrap();
    assert_eq!(stored, 0, "the late result is not stored");
    // The deadline has passed, so the requester can withdraw.
    assert_eq!(post(&app, &requester, &format!("/v1/tasks/{task}/reject")).await, StatusCode::OK);
}

#[tokio::test]
async fn a_second_submission_conflicts() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.submitted_task(&requester, &worker, 2).await;

    assert_eq!(TestApp::status(&app.submit_result(&worker, &task).await), StatusCode::CONFLICT);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM task_results WHERE task_id = $1")
        .bind(&task)
        .fetch_one(app.pool())
        .await
        .unwrap();
    assert_eq!(stored, 1);
}

#[tokio::test]
async fn a_failed_result_insert_leaves_the_status_unchanged() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    // Force the INSERT to fail (one result per task) after the status check
    // has passed: the status change must roll back with it.
    sqlx::query("INSERT INTO task_results (task_id, agent_id, result_data) VALUES ($1, $2, '{}')")
        .bind(&task)
        .bind(&worker.id)
        .execute(app.pool())
        .await
        .unwrap();

    let resp = app.submit_result(&worker, &task).await;
    assert_ne!(TestApp::status(&resp), StatusCode::OK);
    assert_eq!(app.task_status(&task).await, "ACCEPTED", "status and result commit together");
}

#[tokio::test]
async fn a_database_failure_is_a_generic_500_that_leaks_no_sql() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    // Same forced failure as above: the INSERT hits the one-result-per-task index.
    sqlx::query("INSERT INTO task_results (task_id, agent_id, result_data) VALUES ($1, $2, '{}')")
        .bind(&task)
        .bind(&worker.id)
        .execute(app.pool())
        .await
        .unwrap();

    let resp = app.submit_result(&worker, &task).await;
    assert_eq!(TestApp::status(&resp), StatusCode::INTERNAL_SERVER_ERROR);
    let body: Value = TestApp::json_body(resp).await;
    let text = body.to_string().to_lowercase();
    for leaked in ["task_results", "duplicate", "constraint", "sqlx", "database error"] {
        assert!(!text.contains(leaked), "the 500 body leaks `{leaked}`: {text}");
    }
    assert_eq!(body["error"], "Internal server error");
}

// --- actions on a task that is past the claim stage --------------------------

#[tokio::test]
async fn once_submitted_a_task_accepts_no_claim_release_withdrawal_or_result() {
    let app = TestApp::setup().await;
    let (requester, worker, other) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    for state in ["SUBMITTED", "VERIFYING", "VERIFIED", "REJECTED", "DISPUTED"] {
        let task = app.submitted_task(&requester, &worker, 2).await;
        sqlx::query("UPDATE tasks SET status = $2 WHERE task_id = $1")
            .bind(&task)
            .bind(state)
            .execute(app.pool())
            .await
            .unwrap();
        let before = row(&app, &task).await;
        let path = |action: &str| format!("/v1/tasks/{task}/{action}");

        assert_eq!(post(&app, &other, &path("accept")).await, StatusCode::CONFLICT, "{state}");
        assert_eq!(post(&app, &worker, &path("release")).await, StatusCode::CONFLICT, "{state}");
        assert_eq!(post(&app, &requester, &path("reject")).await, StatusCode::CONFLICT, "{state}");
        assert_eq!(
            TestApp::status(&app.submit_result(&worker, &task).await),
            StatusCode::CONFLICT,
            "{state}"
        );
        assert_eq!(row(&app, &task).await, before, "nothing about the {state} task changed");
    }
}

#[tokio::test]
async fn a_legacy_claim_with_no_lease_can_be_taken_over() {
    // Rows migrated from the old RUNNING status carry no lease: they count as expired.
    let app = TestApp::setup().await;
    let (requester, worker, other) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    sqlx::query(
        "UPDATE tasks SET lease_expires_at = NULL, first_claimed_at = NULL WHERE task_id = $1",
    )
    .bind(&task)
    .execute(app.pool())
    .await
    .unwrap();

    assert_eq!(TestApp::status(&app.accept_task(&other, &task).await), StatusCode::OK);
    let (status, assigned, lease) = row(&app, &task).await;
    assert_eq!(status, "ACCEPTED");
    assert_eq!(assigned.as_deref(), Some(other.id.as_str()));
    assert!(lease.is_some(), "the takeover starts a real lease");
}

#[tokio::test]
async fn a_legacy_claim_with_no_lease_can_be_withdrawn_by_the_requester() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let task = app.create_task(&requester).await;
    app.accept_task(&worker, &task).await;
    sqlx::query(
        "UPDATE tasks SET lease_expires_at = NULL, first_claimed_at = NULL WHERE task_id = $1",
    )
    .bind(&task)
    .execute(app.pool())
    .await
    .unwrap();

    assert_eq!(post(&app, &requester, &format!("/v1/tasks/{task}/reject")).await, StatusCode::OK);
    assert_eq!(app.task_status(&task).await, "REJECTED");
}

async fn post_body(
    app: &TestApp,
    who: &crate::harness::TestAgent,
    path: &str,
) -> (StatusCode, Value) {
    let body = json!({ "agent_id": who.id });
    let resp = app.send_signed(who, "POST", path, Some(&body)).await;
    (TestApp::status(&resp), TestApp::json_body(resp).await)
}

#[tokio::test]
async fn release_and_withdraw_report_the_resulting_status() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);

    let claimed = app.create_task(&requester).await;
    app.accept_task(&worker, &claimed).await;
    let (code, body) = post_body(&app, &worker, &format!("/v1/tasks/{claimed}/release")).await;
    assert_eq!((code, body), (StatusCode::OK, json!({ "status": "CREATED" })));

    let open = app.create_task(&requester).await;
    let (code, body) = post_body(&app, &requester, &format!("/v1/tasks/{open}/reject")).await;
    assert_eq!((code, body), (StatusCode::OK, json!({ "status": "REJECTED" })));
}

// --- create-time validation --------------------------------------------------

#[tokio::test]
async fn creation_validates_the_verification_method_and_the_quorum() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let make = |method: Value, quorum: Value| {
        let mut body = json!({
            "requester": requester.id, "capability": "x", "description": "d", "input": {}
        });
        if !method.is_null() {
            body["verification_method"] = method;
        }
        if !quorum.is_null() {
            body["required_validators"] = quorum;
        }
        body
    };
    let cases = [
        (json!("deterministic"), json!(2), StatusCode::BAD_REQUEST, "not implemented yet"),
        (json!("oracle"), json!(2), StatusCode::BAD_REQUEST, "unknown method"),
        (json!("peer"), json!(0), StatusCode::BAD_REQUEST, "quorum 0 would verify on any vote"),
        (json!("peer"), json!(-5), StatusCode::BAD_REQUEST, "negative quorum"),
        (json!("peer"), json!(11), StatusCode::BAD_REQUEST, "quorum above the cap"),
        (json!("requester"), json!(2), StatusCode::BAD_REQUEST, "requester mode is one voter"),
        (json!("peer"), json!(1), StatusCode::OK, "lower bound"),
        (json!("peer"), json!(10), StatusCode::OK, "upper bound"),
        (json!("requester"), json!(1), StatusCode::OK, "requester mode"),
        (Value::Null, Value::Null, StatusCode::OK, "defaults"),
    ];
    for (method, quorum, want, why) in cases {
        let body = make(method.clone(), quorum.clone());
        let resp = app.send_signed(&requester, "POST", "/v1/tasks", Some(&body)).await;
        assert_eq!(TestApp::status(&resp), want, "{why}: method={method} quorum={quorum}");
    }
}

#[tokio::test]
async fn the_default_quorum_follows_the_verification_method() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let peer = app.send_signed(
        &requester, "POST", "/v1/tasks",
        Some(&json!({"requester": requester.id, "capability": "x", "description": "d", "input": {}})),
    ).await;
    let peer: Value = TestApp::json_body(peer).await;
    let by_requester = app.send_signed(
        &requester, "POST", "/v1/tasks",
        Some(&json!({"requester": requester.id, "capability": "x", "description": "d", "input": {},
                     "verification_method": "requester"})),
    ).await;
    let by_requester: Value = TestApp::json_body(by_requester).await;

    for (resp, want) in [(&peer, 2), (&by_requester, 1)] {
        let n: i32 = sqlx::query_scalar("SELECT required_validators FROM tasks WHERE task_id = $1")
            .bind(resp["task_id"].as_str().unwrap())
            .fetch_one(app.pool())
            .await
            .unwrap();
        assert_eq!(n, want);
    }
}

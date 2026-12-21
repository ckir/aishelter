//! `GET /v1/agents/{id}/contributions`: what counts as a validation.
//!
//! Only votes on tasks that resolved to VERIFIED or REJECTED count, and
//! `validation_accuracy` is the share of those votes that agree with the final
//! verdict. A vote on a task still waiting for its quorum, or one that ended
//! DISPUTED, proves nothing and must not raise anyone's numbers.

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::harness::{TestAgent, TestApp};

async fn contributions(app: &TestApp, agent: &TestAgent) -> (i64, f64) {
    let resp = app.get(&format!("/v1/agents/{}/contributions", agent.id)).await;
    assert_eq!(TestApp::status(&resp), StatusCode::OK);
    let body: Value = TestApp::json_body(resp).await;
    (body["validation_tasks"].as_i64().unwrap(), body["validation_accuracy"].as_f64().unwrap())
}

async fn vote(app: &TestApp, who: &TestAgent, task: &str, decision: &str) {
    let body = json!({ "validator_id": who.id, "decision": decision, "reasoning": "r" });
    let path = format!("/v1/validations/{task}/validate");
    let resp = app.send_signed(who, "POST", &path, Some(&body)).await;
    assert_eq!(TestApp::status(&resp), StatusCode::OK);
}

#[tokio::test]
async fn a_vote_on_a_task_still_waiting_for_quorum_does_not_count() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 2).await;
    vote(&app, &v, &task, "approve").await;
    assert_eq!(app.task_status(&task).await, "VERIFYING");
    assert_eq!(contributions(&app, &v).await, (0, 0.0), "a lone approval is not a contribution");
}

#[tokio::test]
async fn votes_on_a_disputed_task_do_not_count() {
    let app = TestApp::setup().await;
    let (requester, worker, v1, v2) = (
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
    );
    let task = app.submitted_task(&requester, &worker, 2).await;
    vote(&app, &v1, &task, "approve").await;
    vote(&app, &v2, &task, "reject").await;
    assert_eq!(app.task_status(&task).await, "DISPUTED");
    assert_eq!(contributions(&app, &v1).await, (0, 0.0));
    assert_eq!(contributions(&app, &v2).await, (0, 0.0));
}

#[tokio::test]
async fn votes_on_verified_and_rejected_tasks_count_and_agree_with_the_verdict() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let ok = app.submitted_task(&requester, &worker, 1).await;
    vote(&app, &v, &ok, "approve").await;
    assert_eq!(contributions(&app, &v).await, (1, 1.0), "approved a VERIFIED task");

    let bad = app.submitted_task(&requester, &worker, 1).await;
    vote(&app, &v, &bad, "reject").await;
    assert_eq!(app.task_status(&bad).await, "REJECTED");
    assert_eq!(contributions(&app, &v).await, (2, 1.0), "rejected a REJECTED task");
}

#[tokio::test]
async fn unresolved_votes_are_left_out_of_a_mixed_history() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let done = app.submitted_task(&requester, &worker, 1).await;
    let pending = app.submitted_task(&requester, &worker, 2).await;
    vote(&app, &v, &done, "approve").await;
    vote(&app, &v, &pending, "approve").await;
    assert_eq!(contributions(&app, &v).await, (1, 1.0));
}

#[tokio::test]
async fn accuracy_is_agreement_with_the_final_verdict_not_the_approve_rate() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    // Rows an older server could write: it accepted votes after a task had
    // already resolved, so a vote can disagree with the verdict.
    let verified = app.submitted_task(&requester, &worker, 1).await;
    let rejected = app.submitted_task(&requester, &worker, 1).await;
    let other = app.register_agent().await;
    vote(&app, &other, &verified, "approve").await;
    vote(&app, &other, &rejected, "reject").await;
    for (task, decision) in [(&verified, "approve"), (&rejected, "approve")] {
        sqlx::query(
            "INSERT INTO validations (task_id, validator_agent_id, decision) VALUES ($1, $2, $3)",
        )
        .bind(task)
        .bind(&v.id)
        .bind(decision)
        .execute(app.pool())
        .await
        .unwrap();
    }
    // One vote agrees (approve on VERIFIED), one disagrees (approve on REJECTED).
    assert_eq!(contributions(&app, &v).await, (2, 0.5));
}

#[tokio::test]
async fn a_rejection_that_disagrees_with_the_verdict_counts_against_accuracy() {
    let app = TestApp::setup().await;
    let (requester, worker, v, other) = (
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
    );
    let verified = app.submitted_task(&requester, &worker, 1).await;
    let rejected = app.submitted_task(&requester, &worker, 1).await;
    vote(&app, &other, &verified, "approve").await;
    vote(&app, &other, &rejected, "reject").await;
    // Rows an older server could write: late votes that disagree with the verdict.
    for (task, decision) in [(&verified, "reject"), (&rejected, "reject")] {
        sqlx::query(
            "INSERT INTO validations (task_id, validator_agent_id, decision) VALUES ($1, $2, $3)",
        )
        .bind(task)
        .bind(&v.id)
        .bind(decision)
        .execute(app.pool())
        .await
        .unwrap();
    }
    // Rejecting the REJECTED task agrees; rejecting the VERIFIED task does not.
    assert_eq!(contributions(&app, &v).await, (2, 0.5));
}

#[tokio::test]
async fn contributions_of_an_unknown_agent_is_404_not_a_leaked_500() {
    let app = TestApp::setup().await;
    let resp = app.get("/v1/agents/agent_does_not_exist/contributions").await;
    assert_eq!(TestApp::status(&resp), StatusCode::NOT_FOUND);
}

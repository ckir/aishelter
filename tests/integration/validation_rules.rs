//! Who may validate a task, and when.
//!
//! Votes are accepted only while a task is `SUBMITTED` or `VERIFYING`. In
//! `peer` mode any authenticated agent except the requester and the assignee
//! may vote; in `requester` mode only the requester may. `VERIFIED`,
//! `REJECTED` and `DISPUTED` are terminal: later votes conflict.

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::harness::{TestAgent, TestApp};

async fn vote_raw(
    app: &TestApp,
    who: &TestAgent,
    task: &str,
    decision: &str,
) -> (StatusCode, Value) {
    let body = json!({ "validator_id": who.id, "decision": decision, "reasoning": "r" });
    let resp = app
        .send_signed(who, "POST", &format!("/v1/validations/{task}/validate"), Some(&body))
        .await;
    let status = TestApp::status(&resp);
    (status, TestApp::json_body(resp).await)
}

async fn vote(app: &TestApp, who: &TestAgent, task: &str, decision: &str) -> StatusCode {
    vote_raw(app, who, task, decision).await.0
}

async fn votes_recorded(app: &TestApp, task: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM validations WHERE task_id = $1")
        .bind(task)
        .fetch_one(app.pool())
        .await
        .unwrap()
}

// --- preconditions -------------------------------------------------------------

#[tokio::test]
async fn a_task_that_has_no_result_cannot_be_voted_on() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let outsider = app.register_agent().await;

    let created = app.create_task_with(&requester, "peer", 1).await;
    assert_eq!(vote(&app, &outsider, &created, "approve").await, StatusCode::CONFLICT);
    assert_eq!(app.task_status(&created).await, "CREATED");

    let claimed = app.create_task_with(&requester, "peer", 1).await;
    app.accept_task(&worker, &claimed).await;
    assert_eq!(vote(&app, &outsider, &claimed, "approve").await, StatusCode::CONFLICT);
    assert_eq!(app.task_status(&claimed).await, "ACCEPTED");

    assert_eq!(votes_recorded(&app, &created).await + votes_recorded(&app, &claimed).await, 0);
}

#[tokio::test]
async fn voting_on_an_unknown_task_is_404() {
    let app = TestApp::setup().await;
    let outsider = app.register_agent().await;
    assert_eq!(vote(&app, &outsider, "task_nope", "approve").await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_decision_must_be_approve_or_reject() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 2).await;
    for bad in ["maybe", "", "APPROVE", "approved", " approve"] {
        assert_eq!(vote(&app, &v, &task, bad).await, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    assert_eq!(votes_recorded(&app, &task).await, 0);
    assert_eq!(app.task_status(&task).await, "SUBMITTED", "a rejected vote changes nothing");
}

// --- eligibility ---------------------------------------------------------------

#[tokio::test]
async fn in_peer_mode_the_parties_cannot_vote() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 1).await;

    assert_eq!(vote(&app, &requester, &task, "approve").await, StatusCode::FORBIDDEN);
    assert_eq!(vote(&app, &worker, &task, "approve").await, StatusCode::FORBIDDEN);
    assert_eq!(votes_recorded(&app, &task).await, 0);
    assert_eq!(app.task_status(&task).await, "SUBMITTED");
}

#[tokio::test]
async fn an_agent_outside_the_task_may_vote_in_peer_mode() {
    let app = TestApp::setup().await;
    let (requester, worker, stranger) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 1).await;
    assert_eq!(vote(&app, &stranger, &task, "approve").await, StatusCode::OK);
}

#[tokio::test]
async fn requester_mode_lets_only_the_requester_vote() {
    let app = TestApp::setup().await;
    let (requester, worker, outsider) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.create_task_with(&requester, "requester", 1).await;
    app.accept_task(&worker, &task).await;
    app.submit_result(&worker, &task).await;

    assert_eq!(vote(&app, &outsider, &task, "approve").await, StatusCode::FORBIDDEN);
    assert_eq!(vote(&app, &worker, &task, "approve").await, StatusCode::FORBIDDEN);
    assert_eq!(votes_recorded(&app, &task).await, 0);

    let (status, body) = vote_raw(&app, &requester, &task, "approve").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["decision"], "verified");
    assert_eq!(app.task_status(&task).await, "VERIFIED");
}

#[tokio::test]
async fn the_requester_can_reject_in_requester_mode() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let task = app.create_task_with(&requester, "requester", 1).await;
    app.accept_task(&worker, &task).await;
    app.submit_result(&worker, &task).await;
    let (status, body) = vote_raw(&app, &requester, &task, "reject").await;
    assert_eq!((status, body["decision"].as_str()), (StatusCode::OK, Some("rejected")));
    assert_eq!(app.task_status(&task).await, "REJECTED");
}

// --- quorum and state ----------------------------------------------------------

#[tokio::test]
async fn a_single_vote_below_quorum_moves_the_task_to_verifying() {
    let app = TestApp::setup().await;
    let (requester, worker, v1, v2) = (
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
    );
    let task = app.submitted_task(&requester, &worker, 2).await;

    let (status, body) = vote_raw(&app, &v1, &task, "approve").await;
    assert_eq!((status, body["decision"].as_str()), (StatusCode::OK, Some("pending")));
    assert_eq!(app.task_status(&task).await, "VERIFYING");

    let (status, body) = vote_raw(&app, &v2, &task, "approve").await;
    assert_eq!((status, body["decision"].as_str()), (StatusCode::OK, Some("verified")));
    assert_eq!(app.task_status(&task).await, "VERIFIED");
}

#[tokio::test]
async fn a_quorum_of_rejections_rejects_the_task() {
    let app = TestApp::setup().await;
    let (requester, worker, v1, v2) = (
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
    );
    let task = app.submitted_task(&requester, &worker, 2).await;
    vote(&app, &v1, &task, "reject").await;
    let (_, body) = vote_raw(&app, &v2, &task, "reject").await;
    assert_eq!(body["decision"], "rejected");
    assert_eq!(app.task_status(&task).await, "REJECTED");
}

#[tokio::test]
async fn split_votes_dispute_the_task() {
    let app = TestApp::setup().await;
    let (requester, worker, v1, v2) = (
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
    );
    let task = app.submitted_task(&requester, &worker, 2).await;
    vote(&app, &v1, &task, "approve").await;
    let (_, body) = vote_raw(&app, &v2, &task, "reject").await;
    assert_eq!(body["decision"], "disputed");
    assert_eq!(app.task_status(&task).await, "DISPUTED");
}

#[tokio::test]
async fn a_single_approval_verifies_a_quorum_of_one_straight_from_submitted() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 1).await;
    assert_eq!(vote(&app, &v, &task, "approve").await, StatusCode::OK);
    assert_eq!(app.task_status(&task).await, "VERIFIED");
}

#[tokio::test]
async fn terminal_states_accept_no_further_votes() {
    let app = TestApp::setup().await;
    let (requester, worker, v1, v2, v3) = (
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
    );
    // DISPUTED must not flip to VERIFIED on a third approval.
    let task = app.submitted_task(&requester, &worker, 2).await;
    vote(&app, &v1, &task, "approve").await;
    vote(&app, &v2, &task, "reject").await;
    assert_eq!(app.task_status(&task).await, "DISPUTED");
    assert_eq!(vote(&app, &v3, &task, "approve").await, StatusCode::CONFLICT);
    assert_eq!(app.task_status(&task).await, "DISPUTED");
    assert_eq!(votes_recorded(&app, &task).await, 2, "the late vote is not recorded");

    // VERIFIED stays VERIFIED under a late rejection.
    let task = app.submitted_task(&requester, &worker, 1).await;
    vote(&app, &v1, &task, "approve").await;
    assert_eq!(vote(&app, &v2, &task, "reject").await, StatusCode::CONFLICT);
    assert_eq!(app.task_status(&task).await, "VERIFIED");
}

#[tokio::test]
async fn repeating_a_vote_is_accepted_and_counted_once() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 2).await;
    for _ in 0..3 {
        assert_eq!(vote(&app, &v, &task, "approve").await, StatusCode::OK);
    }
    assert_eq!(votes_recorded(&app, &task).await, 1);
    assert_eq!(app.task_status(&task).await, "VERIFYING", "one voter can never reach quorum 2");
}

#[tokio::test]
async fn a_changed_mind_does_not_replace_the_first_vote() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 2).await;
    vote(&app, &v, &task, "approve").await;
    vote(&app, &v, &task, "reject").await;
    let stored: String = sqlx::query_scalar("SELECT decision FROM validations WHERE task_id = $1")
        .bind(&task)
        .fetch_one(app.pool())
        .await
        .unwrap();
    assert_eq!(stored, "approve");
}

#[tokio::test]
async fn concurrent_votes_stop_at_quorum() {
    let app = TestApp::setup().await;
    let requester = app.register_agent().await;
    let worker = app.register_agent().await;
    let vs = [
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
        app.register_agent().await,
    ];
    let task = app.submitted_task(&requester, &worker, 2).await;

    let codes = tokio::join!(
        vote(&app, &vs[0], &task, "approve"),
        vote(&app, &vs[1], &task, "approve"),
        vote(&app, &vs[2], &task, "approve"),
        vote(&app, &vs[3], &task, "approve"),
    );
    let codes = [codes.0, codes.1, codes.2, codes.3];
    let ok = codes.iter().filter(|c| **c == StatusCode::OK).count();
    let conflict = codes.iter().filter(|c| **c == StatusCode::CONFLICT).count();
    assert_eq!((ok, conflict), (2, 2), "two votes reach quorum, the rest conflict: {codes:?}");
    assert_eq!(votes_recorded(&app, &task).await, 2);
    assert_eq!(app.task_status(&task).await, "VERIFIED");
}

// --- history -------------------------------------------------------------------

#[tokio::test]
async fn the_vote_history_is_readable_after_votes() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 2).await;
    vote(&app, &v, &task, "approve").await;

    let resp = app.get(&format!("/v1/validations/{task}")).await;
    assert_eq!(TestApp::status(&resp), StatusCode::OK, "was a 500: uuid column vs BIGSERIAL");
    let body: Value = TestApp::json_body(resp).await;
    let votes = body["validations"].as_array().unwrap();
    assert_eq!(votes.len(), 1);
    assert_eq!(votes[0]["validator_agent_id"], v.id.as_str());
    assert_eq!(votes[0]["decision"], "approve");
    assert!(votes[0]["id"].is_i64());
}

#[tokio::test]
async fn a_quorum_of_three_resolves_only_on_unanimity_and_disputes_any_split() {
    let app = TestApp::setup().await;
    let (requester, worker) = (app.register_agent().await, app.register_agent().await);
    let (v1, v2, v3) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);

    // Two approvals are short of three; the third makes it VERIFIED.
    let task = app.submitted_task(&requester, &worker, 3).await;
    vote(&app, &v1, &task, "approve").await;
    vote(&app, &v2, &task, "approve").await;
    assert_eq!(app.task_status(&task).await, "VERIFYING");
    vote(&app, &v3, &task, "approve").await;
    assert_eq!(app.task_status(&task).await, "VERIFIED");

    // Two approvals and a rejection is a dispute, not a majority verdict.
    let task = app.submitted_task(&requester, &worker, 3).await;
    vote(&app, &v1, &task, "approve").await;
    vote(&app, &v2, &task, "approve").await;
    vote(&app, &v3, &task, "reject").await;
    assert_eq!(app.task_status(&task).await, "DISPUTED");

    // Two rejections and an approval is a dispute too.
    let task = app.submitted_task(&requester, &worker, 3).await;
    vote(&app, &v1, &task, "reject").await;
    vote(&app, &v2, &task, "reject").await;
    vote(&app, &v3, &task, "approve").await;
    assert_eq!(app.task_status(&task).await, "DISPUTED");

    // Three rejections reject the task.
    let task = app.submitted_task(&requester, &worker, 3).await;
    for v in [&v1, &v2, &v3] {
        vote(&app, v, &task, "reject").await;
    }
    assert_eq!(app.task_status(&task).await, "REJECTED");

    // A split below the quorum's worth of votes is still pending.
    let task = app.submitted_task(&requester, &worker, 3).await;
    vote(&app, &v1, &task, "approve").await;
    vote(&app, &v2, &task, "reject").await;
    assert_eq!(app.task_status(&task).await, "VERIFYING");
    vote(&app, &v3, &task, "approve").await;
    assert_eq!(app.task_status(&task).await, "DISPUTED");
}

#[tokio::test]
async fn a_failed_status_write_rolls_the_vote_back() {
    let app = TestApp::setup().await;
    let (requester, worker, v) =
        (app.register_agent().await, app.register_agent().await, app.register_agent().await);
    let task = app.submitted_task(&requester, &worker, 1).await;
    assert!(
        task.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "task id: {task}"
    );

    // A trigger that refuses this one task's move to VERIFIED, standing in for
    // any failure of the status write after the vote row has been inserted.
    // Its function and name are unique to this task, it is bound to this task id
    // by its WHEN clause (so a leftover after a panic cannot touch another
    // test's rows), and the DDL gives up after 10s rather than queueing behind
    // other tests' open transactions.
    let name = format!("ta_fail_{}", task.replace('-', "_"));
    let mut ddl = app.pool().begin().await.unwrap();
    sqlx::query("SET LOCAL lock_timeout = '10s'").execute(&mut *ddl).await.unwrap();
    sqlx::query(&format!(
        "CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql
         AS $$ BEGIN RAISE EXCEPTION 'forced failure'; END $$"
    ))
    .execute(&mut *ddl)
    .await
    .unwrap();
    sqlx::query(&format!(
        "CREATE TRIGGER {name} BEFORE UPDATE ON tasks FOR EACH ROW
         WHEN (NEW.task_id = '{task}' AND NEW.status = 'VERIFIED')
         EXECUTE FUNCTION {name}()"
    ))
    .execute(&mut *ddl)
    .await
    .unwrap();
    ddl.commit().await.unwrap();

    let code = vote(&app, &v, &task, "approve").await;

    let mut ddl = app.pool().begin().await.unwrap();
    sqlx::query("SET LOCAL lock_timeout = '10s'").execute(&mut *ddl).await.unwrap();
    sqlx::query(&format!("DROP TRIGGER {name} ON tasks")).execute(&mut *ddl).await.unwrap();
    sqlx::query(&format!("DROP FUNCTION {name}()")).execute(&mut *ddl).await.unwrap();
    ddl.commit().await.unwrap();
    assert_eq!(code, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(votes_recorded(&app, &task).await, 0, "the vote rolled back with the status");
    assert_eq!(app.task_status(&task).await, "SUBMITTED");
}

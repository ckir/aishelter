//! Migration 003 against data written by the code that preceded it.
//!
//! Earlier code stored the Rust Debug form of a status ("Accepted"), accepted
//! any `required_validators`, and let a task collect several result rows. The
//! migration must upgrade such a database, not refuse to start on it.

use std::path::Path;

use sqlx::postgres::PgPoolOptions;

use crate::harness::TestApp;

fn migration(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[tokio::test]
async fn migration_003_upgrades_legacy_rows() {
    let app = TestApp::setup().await;
    let admin = app.pool();
    let name = format!("mig003_{}", uuid::Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}")).execute(admin).await.unwrap();
    let opts = admin.connect_options().as_ref().clone().database(&name);
    let pool = PgPoolOptions::new().max_connections(1).connect_with(opts).await.unwrap();

    for f in ["001_core_schema.sql", "002_agent_advertising.sql"] {
        sqlx::raw_sql(&migration(f)).execute(&pool).await.unwrap();
    }
    sqlx::raw_sql(
        "INSERT INTO agents (agent_id, public_key) VALUES ('a1', 'k1');
         INSERT INTO tasks (task_id, requester_agent_id, capability, description, input,
                            verification_method, status, required_validators) VALUES
           ('t_acc', 'a1', 'c', 'd', '{}', 'peer', 'Accepted', 0),
           ('t_off', 'a1', 'c', 'd', '{}', 'peer', 'OFFERED', 99),
           ('t_run', 'a1', 'c', 'd', '{}', 'peer', 'Running', 2),
           ('t_clo', 'a1', 'c', 'd', '{}', 'peer', 'Closed', -5),
           ('t_req', 'a1', 'c', 'd', '{}', 'requester', 'Submitted', 2),
           ('t_det', 'a1', 'c', 'd', '{}', 'deterministic', 'Created', 2);
         INSERT INTO task_results (task_id, agent_id, result_data, output_hash) VALUES
           ('t_acc', 'a1', '{\"v\":1}', 'first'), ('t_acc', 'a1', '{\"v\":2}', 'second');",
    )
    .execute(&pool)
    .await
    .unwrap();

    let sql = migration("003_task_lifecycle.sql");
    let applied = sqlx::raw_sql(&sql).execute(&pool).await;
    let again = sqlx::raw_sql(&sql).execute(&pool).await;

    let rows: Vec<(String, String, i32)> =
        sqlx::query_as("SELECT task_id, status, required_validators FROM tasks ORDER BY 1")
            .fetch_all(&pool)
            .await
            .unwrap();
    let results: Vec<(String,)> =
        sqlx::query_as("SELECT output_hash FROM task_results WHERE task_id = 't_acc'")
            .fetch_all(&pool)
            .await
            .unwrap();
    let superseded: Vec<(String,)> =
        sqlx::query_as("SELECT output_hash FROM task_results_superseded WHERE task_id = 't_acc'")
            .fetch_all(&pool)
            .await
            .unwrap();
    let bad_requester =
        sqlx::query("UPDATE tasks SET verification_method = 'requester', required_validators = 2")
            .execute(&pool)
            .await;
    let method_of_det: String =
        sqlx::query_scalar("SELECT verification_method FROM tasks WHERE task_id = 't_det'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let bad_method =
        sqlx::query("UPDATE tasks SET verification_method = 'deterministic'").execute(&pool).await;
    let bad_status = sqlx::query("UPDATE tasks SET status = 'Accepted'").execute(&pool).await;
    let bad_quorum = sqlx::query("UPDATE tasks SET required_validators = 0").execute(&pool).await;

    pool.close().await;
    sqlx::query(&format!("DROP DATABASE {name} WITH (FORCE)")).execute(admin).await.unwrap();

    applied.expect("migration 003 must apply to a database holding legacy rows");
    again.expect("migration 003 must be safe to apply twice");
    let rows: Vec<(&str, &str, i32)> =
        rows.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), *c)).collect();
    assert_eq!(
        rows,
        [
            ("t_acc", "ACCEPTED", 1),
            ("t_clo", "VERIFIED", 1),
            ("t_det", "CREATED", 2),
            ("t_off", "CREATED", 10),
            ("t_req", "SUBMITTED", 1),
            ("t_run", "ACCEPTED", 2),
        ],
        "statuses normalised and folded, quorum clamped into 1..=10, requester mode forced to 1"
    );
    assert_eq!(
        superseded,
        [("first".to_string(),)],
        "the superseded duplicate result is archived, not destroyed"
    );
    assert_eq!(
        method_of_det, "peer",
        "an unimplemented method is stored as the peer mode it behaves as"
    );
    assert!(bad_method.is_err(), "only peer and requester are storable");
    assert!(bad_requester.is_err(), "requester mode with quorum 2 can never resolve: CHECK");
    assert_eq!(results, [("second".to_string(),)], "the latest of the duplicate results is kept");
    assert!(bad_status.is_err(), "the status CHECK rejects the old Debug form");
    assert!(bad_quorum.is_err(), "the quorum CHECK rejects 0");
}

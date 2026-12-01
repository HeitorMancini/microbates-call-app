use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Executor, PgPool};
use std::str::FromStr;

/// Connects to `TEST_DATABASE_URL`, creates a fresh randomly-named schema, points every
/// connection's `search_path` at it, runs `chat-store`'s migrations inside it, and returns
/// the pool. Returns `None` (after printing a note) when `TEST_DATABASE_URL` is unset, so
/// tests can skip gracefully in environments without Postgres. Mirrors
/// `chat-store/tests/common/mod.rs` (duplicated rather than shared, since it is private to
/// that crate's test target).
pub async fn test_pool() -> Option<PgPool> {
    let Ok(database_url) = std::env::var("TEST_DATABASE_URL") else {
        println!("TEST_DATABASE_URL not set; skipping test that requires Postgres");
        return None;
    };

    let schema = format!("t_{}", uuid::Uuid::new_v4().simple());

    let base_options = PgConnectOptions::from_str(&database_url)
        .expect("TEST_DATABASE_URL must be a valid Postgres connection string");
    let setup_pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(base_options.clone())
        .await
        .expect("failed to connect to TEST_DATABASE_URL");
    setup_pool
        .execute(format!(r#"CREATE SCHEMA "{schema}""#).as_str())
        .await
        .expect("failed to create test schema");
    setup_pool.close().await;

    let scoped_options = base_options.options([("search_path", schema.as_str())]);
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect_with(scoped_options)
        .await
        .expect("failed to connect with scoped search_path");

    chat_store::MIGRATOR
        .run(&pool)
        .await
        .expect("failed to run migrations");

    Some(pool)
}

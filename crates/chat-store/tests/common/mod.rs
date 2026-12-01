use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Executor, PgPool};
use std::str::FromStr;

/// Connects to `TEST_DATABASE_URL`, creates a fresh randomly-named schema, points every
/// connection's `search_path` at it, runs the crate's migrations inside it, and returns the
/// pool. Returns `None` (after printing a note) when `TEST_DATABASE_URL` is unset, so tests
/// can skip gracefully in environments without Postgres.
pub async fn test_pool() -> Option<PgPool> {
    test_pool_up_to(i64::MAX).await
}

pub async fn test_pool_up_to(max_version: i64) -> Option<PgPool> {
    let Ok(database_url) = std::env::var("TEST_DATABASE_URL") else {
        println!("TEST_DATABASE_URL not set; skipping test that requires Postgres");
        return None;
    };

    let schema = format!("t_{}", uuid::Uuid::new_v4().simple());

    // Use a throwaway connection (default search_path) to create the schema before any
    // pooled connection tries to use it via `options([("search_path", ..)])`.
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

    // Every pooled connection sets `search_path` on connect, so the migrator and all
    // subsequent queries run inside the fresh schema regardless of which connection they use.
    let scoped_options = base_options.options([("search_path", schema.as_str())]);
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect_with(scoped_options)
        .await
        .expect("failed to connect with scoped search_path");

    sqlx::migrate::Migrator {
        migrations: chat_store::MIGRATOR
            .iter()
            .filter(|m| m.version <= max_version)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..sqlx::migrate::Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .expect("failed to run migrations");

    Some(pool)
}

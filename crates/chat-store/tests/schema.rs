mod common;

use common::test_pool;

#[tokio::test]
async fn schema_has_expected_tables_and_partial_indexes() {
    let Some(pool) = test_pool().await else {
        return;
    };

    let expected_tables = [
        "users",
        "user_profiles",
        "user_oauth_accounts",
        "user_sessions",
        "channels",
        "channel_members",
        "messages",
    ];
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name FROM information_schema.tables \
         WHERE table_schema = ANY(current_schemas(false)) AND table_type = 'BASE TABLE'",
    )
    .fetch_all(&pool)
    .await
    .expect("failed to query information_schema.tables");

    for table in expected_tables {
        assert!(
            tables.iter().any(|t| t == table),
            "expected table {table} to exist, found: {tables:?}"
        );
    }

    let expected_indexes = [
        "idx_users_username_lower",
        "idx_users_email_hmac",
        "idx_user_sessions_user_id",
        "idx_channel_members_user_id",
        "idx_messages_channel_timeline",
    ];
    let indexes: Vec<String> = sqlx::query_scalar(
        "SELECT indexname FROM pg_indexes WHERE schemaname = ANY(current_schemas(false))",
    )
    .fetch_all(&pool)
    .await
    .expect("failed to query pg_indexes");

    for index in expected_indexes {
        assert!(
            indexes.iter().any(|i| i == index),
            "expected index {index} to exist, found: {indexes:?}"
        );
    }
}

#[tokio::test]
async fn username_unique_case_insensitive() {
    let Some(pool) = test_pool().await else {
        return;
    };

    let insert = |username: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO users (id, username, email_ciphertext, email_nonce, email_hmac) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(uuid::Uuid::now_v7())
            .bind(username)
            .bind(b"ciphertext".as_slice())
            .bind(b"nonce".as_slice())
            .bind(uuid::Uuid::now_v7().as_bytes().as_slice())
            .execute(&pool)
            .await
        }
    };

    insert("Bob").await.expect("first insert should succeed");

    let err = insert("bob")
        .await
        .expect_err("second insert with different case should violate the unique index");

    let db_err = err.as_database_error().expect("expected a database error");
    assert_eq!(
        db_err.code().as_deref(),
        Some("23505"),
        "expected SQLSTATE 23505 (unique_violation), got: {db_err:?}"
    );
}

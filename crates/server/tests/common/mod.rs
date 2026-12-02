use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Executor, PgPool};
use std::str::FromStr;

pub const TEST_RESEND_API_KEY: &str = "re_test_not_a_secret";

pub fn test_verification_key() -> chat_store::email_verification::VerificationKey {
    chat_store::email_verification::VerificationKey::from_lookup(|_| Some(hex::encode([18u8; 32])))
        .expect("test verification key")
}

#[derive(Default)]
pub struct RecordingEmailSender {
    pub emails: std::sync::Mutex<Vec<server::email::VerificationEmail>>,
    pub failure: std::sync::Mutex<Option<server::email::EmailSendError>>,
}

#[allow(dead_code)]
pub type TestApp = (axum::Router, std::sync::Arc<RecordingEmailSender>);

#[allow(dead_code)]
pub fn confirmation_body(
    mailer: &RecordingEmailSender,
    challenge: &serde_json::Value,
) -> serde_json::Value {
    let id = challenge["verificationId"].as_str().unwrap();
    let generation = challenge["generation"].as_i64().unwrap();
    let emails = mailer.emails.lock().unwrap();
    let email = emails
        .iter()
        .rev()
        .find(|email| {
            email.verification_id.to_string() == id && i64::from(email.generation) == generation
        })
        .expect("matching recorded verification email");
    serde_json::json!({
        "verificationId": id,
        "verificationToken": challenge["verificationToken"],
        "generation": generation,
        "code": email.code,
    })
}

#[allow(dead_code)]
pub async fn register_verified(
    app: &axum::Router,
    mailer: &RecordingEmailSender,
    username: &str,
    email: &str,
    password: &str,
) -> serde_json::Value {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use serde_json::json;
    use tower::ServiceExt;
    let request = |path, body: serde_json::Value| {
        Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let response = app.clone().oneshot(request("/auth/register", json!({
        "username":username, "email":email, "password":password, "verificationFlow":"email-code-v1",
    }))).await.unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let challenge = serde_json::from_slice(&body).unwrap();
    let response = app
        .clone()
        .oneshot(request(
            "/auth/email-verification/verify",
            confirmation_body(mailer, &challenge),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[async_trait::async_trait]
impl server::email::VerificationEmailSender for RecordingEmailSender {
    async fn send(
        &self,
        email: &server::email::VerificationEmail,
    ) -> Result<(), server::email::EmailSendError> {
        self.emails.lock().unwrap().push(email.clone());
        match *self.failure.lock().unwrap() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

/// Opens a fresh temp-directory-backed `AvatarStore` for a test's `AppState`. Each call
/// gets its own directory (named after a fresh UUID) so concurrent tests never collide.
/// Not every test binary that includes this `common` module calls it (e.g. `profile_http`
/// builds its own `AvatarStore` directly so it can inspect the directory), so it is
/// allowed to go unused from any single target's point of view.
#[allow(dead_code)]
pub fn test_avatar_store() -> server::avatar::AvatarStore {
    let dir = std::env::temp_dir().join(format!("server-test-avatars-{}", uuid::Uuid::new_v4()));
    server::avatar::AvatarStore::new(dir).expect("failed to create temp avatar dir")
}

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

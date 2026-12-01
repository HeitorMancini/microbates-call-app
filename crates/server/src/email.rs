use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Clone)]
pub struct VerificationEmail {
    pub verification_id: Uuid,
    pub generation: i32,
    pub to: String,
    pub code: String,
}

impl fmt::Debug for VerificationEmail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerificationEmail")
            .field("verification_id", &self.verification_id)
            .field("generation", &self.generation)
            .field("to", &"<redacted>")
            .field("code", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EmailSendError {
    #[error("email provider rejected the request")]
    Rejected,
    #[error("email delivery status is unknown")]
    Unknown,
}

#[async_trait]
pub trait VerificationEmailSender: Send + Sync {
    async fn send(&self, email: &VerificationEmail) -> Result<(), EmailSendError>;
}

pub struct ResendEmailSender {
    client: reqwest::Client,
    api_key: String,
    from: String,
    endpoint: String,
}

impl ResendEmailSender {
    pub fn new(client: reqwest::Client, api_key: String, from: String) -> Self {
        Self {
            client,
            api_key,
            from,
            endpoint: "https://api.resend.com/emails".into(),
        }
    }
}

#[derive(Deserialize)]
struct AcceptedEmail {
    id: String,
}

#[async_trait]
impl VerificationEmailSender for ResendEmailSender {
    async fn send(&self, email: &VerificationEmail) -> Result<(), EmailSendError> {
        if email.code.len() != 6 || !email.code.bytes().all(|digit| digit.is_ascii_digit()) {
            return Err(EmailSendError::Rejected);
        }
        let subject = "Seu c\u{f3}digo de verifica\u{e7}\u{e3}o do \u{3bc}Chat";
        let text = format!(
            "Seu c\u{f3}digo de verifica\u{e7}\u{e3}o \u{e9} {}. \
             Ele vale por 10 minutos. Se voc\u{ea} n\u{e3}o solicitou este c\u{f3}digo, ignore este e-mail.",
            email.code,
        );
        let html = format!(
            "<p>Seu c\u{f3}digo de verifica\u{e7}\u{e3}o \u{e9} <strong>{}</strong>.</p>\
             <p>Ele vale por 10 minutos. Se voc\u{ea} n\u{e3}o solicitou este c\u{f3}digo, ignore este e-mail.</p>",
            email.code,
        );
        let response = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .header(
                "Idempotency-Key",
                format!(
                    "email-verification/{}/{}",
                    email.verification_id, email.generation
                ),
            )
            .timeout(Duration::from_secs(8))
            .json(&json!({
                "from": self.from,
                "to": [email.to],
                "subject": subject,
                "text": text,
                "html": html,
            }))
            .send()
            .await
            .map_err(|_| EmailSendError::Unknown)?;
        if !response.status().is_success() {
            return Err(EmailSendError::Rejected);
        }
        let accepted: AcceptedEmail = response.json().await.map_err(|_| EmailSendError::Unknown)?;
        if accepted.id.trim().is_empty() {
            return Err(EmailSendError::Unknown);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        routing::post,
        Json, Router,
    };
    use serde_json::{json, Value};
    use tokio::{net::TcpListener, task::JoinHandle};

    type Requests = Arc<Mutex<Vec<(HeaderMap, Value)>>>;

    struct Stub {
        url: String,
        requests: Requests,
        task: JoinHandle<()>,
    }

    impl Drop for Stub {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    async fn stub(status: StatusCode, body: Value, delay: Duration) -> Stub {
        let requests: Requests = Arc::default();
        let recorded = requests.clone();
        let app = Router::new()
            .route(
                "/emails",
                post(
                    move |State(requests): State<Requests>,
                          headers: HeaderMap,
                          Json(request): Json<Value>| {
                        let body = body.clone();
                        async move {
                            requests.lock().unwrap().push((headers, request));
                            tokio::time::sleep(delay).await;
                            (status, Json(body))
                        }
                    },
                ),
            )
            .with_state(recorded);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/emails", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Stub {
            url,
            requests,
            task,
        }
    }

    fn sender(stub: &Stub) -> ResendEmailSender {
        let mut sender = ResendEmailSender::new(
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
            "re_test_not_a_secret".into(),
            "Microbates <no-reply@microbates.com>".into(),
        );
        sender.endpoint = stub.url.clone();
        sender
    }

    fn email() -> VerificationEmail {
        VerificationEmail {
            verification_id: uuid::Uuid::parse_str("018f0000-0000-7000-8000-000000000001").unwrap(),
            generation: 1,
            to: "recipient@example.test".into(),
            code: "000123".into(),
        }
    }

    #[tokio::test]
    async fn email_sends_minimal_payload_and_idempotency_once() {
        let stub = stub(StatusCode::OK, json!({"id":"provider-id"}), Duration::ZERO).await;
        sender(&stub).send(&email()).await.unwrap();
        let requests = stub.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let (headers, body) = &requests[0];
        assert_eq!(headers["authorization"], "Bearer re_test_not_a_secret");
        assert_eq!(
            headers["idempotency-key"],
            "email-verification/018f0000-0000-7000-8000-000000000001/1"
        );
        assert_eq!(body["from"], "Microbates <no-reply@microbates.com>");
        assert_eq!(body["to"], json!(["recipient@example.test"]));
        assert_eq!(
            body["subject"],
            "Seu c\u{f3}digo de verifica\u{e7}\u{e3}o do \u{3bc}Chat"
        );
        assert!(body["text"].as_str().unwrap().contains("000123"));
        assert!(body["html"]
            .as_str()
            .unwrap()
            .contains("<strong>000123</strong>"));
        assert!(body["text"].as_str().unwrap().contains("10 minutos"));
        assert_eq!(body.as_object().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn email_rejections_and_malformed_success_never_leak_or_retry() {
        for (status, body, expected) in [
            (
                StatusCode::UNAUTHORIZED,
                json!({"message":"sensitive-provider-body"}),
                EmailSendError::Rejected,
            ),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({}),
                EmailSendError::Rejected,
            ),
            (
                StatusCode::TOO_MANY_REQUESTS,
                json!({}),
                EmailSendError::Rejected,
            ),
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({}),
                EmailSendError::Rejected,
            ),
            (StatusCode::OK, json!({}), EmailSendError::Unknown),
        ] {
            let stub = stub(status, body, Duration::ZERO).await;
            let error = sender(&stub).send(&email()).await.unwrap_err();
            assert_eq!(error, expected);
            assert_eq!(stub.requests.lock().unwrap().len(), 1);
            let debug = format!("{error:?} {error}");
            for secret in [
                "re_test_not_a_secret",
                "recipient@example.test",
                "000123",
                "sensitive-provider-body",
            ] {
                assert!(!debug.contains(secret));
            }
        }
    }

    #[tokio::test]
    async fn email_timeout_is_ambiguous_and_does_not_retry() {
        let stub = stub(
            StatusCode::OK,
            json!({"id":"late"}),
            Duration::from_secs(60),
        )
        .await;
        let error = tokio::time::timeout(Duration::from_secs(10), sender(&stub).send(&email()))
            .await
            .expect("provider timeout must be bounded")
            .unwrap_err();
        assert_eq!(error, EmailSendError::Unknown);
        assert_eq!(stub.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn email_rejects_non_digits_before_interpolating_html() {
        let stub = stub(StatusCode::OK, json!({"id":"unused"}), Duration::ZERO).await;
        let mut email = email();
        email.code = "<b>1</b>".into();
        assert_eq!(
            sender(&stub).send(&email).await,
            Err(EmailSendError::Rejected)
        );
        assert!(stub.requests.lock().unwrap().is_empty());
        let debug = format!("{email:?}");
        assert!(!debug.contains("recipient@example.test"));
        assert!(!debug.contains("<b>1</b>"));
    }
}

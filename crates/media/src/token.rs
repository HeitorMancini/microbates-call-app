//! [`TokenProvider`] that calls the account server (`POST {base}/token`), authenticating
//! with the signed-in user's access token instead of a shared room password.

use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sheeshcord_core::{BoxError, Credentials, JoinParams, TokenProvider};

#[derive(Debug, Clone)]
pub struct HttpTokenProvider {
    client: reqwest::Client,
}

impl Default for HttpTokenProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Serialize)]
struct TokenRequest<'a> {
    room: &'a str,
    viewer: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<&'static str>,
}

#[derive(Deserialize)]
struct ErrorBody {
    #[serde(default)]
    error: Option<String>,
}

/// Why `POST {server_url}/token` failed. 401/403 get their own variants (distinct
/// Portuguese messages) because the UI must tell "sign in again" apart from "you are
/// not a member of this roda/call" -- see `crates/server/src/token_route.rs`'s contract.
#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    /// Missing/expired/invalid access token, or an old pre-accounts client with no
    /// `Authorization` header at all.
    #[error("{0}")]
    SignInRequired(String),
    /// Valid account, but not a member of the roda that owns this call.
    #[error("{0}")]
    NotMember(String),
    #[error("servidor inacessível em {endpoint}: {source}")]
    Unreachable {
        endpoint: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("servidor respondeu {status}: {body}")]
    Unexpected {
        status: reqwest::StatusCode,
        body: String,
    },
}

const DEFAULT_SIGN_IN_MESSAGE: &str = "Entre com sua conta (atualize o app).";
const DEFAULT_NOT_MEMBER_MESSAGE: &str = "Você não é mais membro dessa roda.";

/// Reads `{"error": "..."}` from a response body, falling back to `default` when the
/// body isn't that shape (e.g. an upstream proxy error page).
fn error_message(body: &str, default: &str) -> String {
    serde_json::from_str::<ErrorBody>(body)
        .ok()
        .and_then(|b| b.error)
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// Maps what users type (`ws://host:7881`, `host:7881/`) to the token endpoint URL.
pub fn token_endpoint(server_url: &str) -> String {
    let url = server_url.trim().trim_end_matches('/');
    let url = if let Some(rest) = url.strip_prefix("ws://") {
        format!("http://{rest}")
    } else if let Some(rest) = url.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if url.starts_with("http://") || url.starts_with("https://") {
        url.to_owned()
    } else {
        format!("http://{url}")
    };
    format!("{url}/token")
}

impl HttpTokenProvider {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        Self { client }
    }

    /// Subscribe-only credentials for the WebView video viewer.
    pub async fn fetch_viewer_token(&self, params: &JoinParams) -> Result<Credentials, BoxError> {
        // Older servers ignore `camera` and still return their subscribe-only
        // viewer credentials. Newer ones give each window a separate identity.
        self.request_for(params, true, Some("watch"))
            .await
            .map_err(Into::into)
    }

    async fn request(&self, params: &JoinParams, viewer: bool) -> Result<Credentials, TokenError> {
        self.request_for(params, viewer, None).await
    }

    async fn request_for(
        &self,
        params: &JoinParams,
        viewer: bool,
        camera: Option<&'static str>,
    ) -> Result<Credentials, TokenError> {
        let endpoint = token_endpoint(&params.server_url);
        let res = self
            .client
            .post(&endpoint)
            .bearer_auth(&params.access_token)
            .json(&TokenRequest {
                room: &params.room,
                viewer,
                camera,
            })
            .send()
            .await
            .map_err(|source| TokenError::Unreachable {
                endpoint: endpoint.clone(),
                source,
            })?;
        let status = res.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            let body = res.text().await.unwrap_or_default();
            return Err(TokenError::SignInRequired(error_message(
                &body,
                DEFAULT_SIGN_IN_MESSAGE,
            )));
        }
        if status == reqwest::StatusCode::FORBIDDEN {
            let body = res.text().await.unwrap_or_default();
            return Err(TokenError::NotMember(error_message(
                &body,
                DEFAULT_NOT_MEMBER_MESSAGE,
            )));
        }
        if !status.is_success() {
            let body = res.text().await.unwrap_or_default();
            return Err(TokenError::Unexpected { status, body });
        }
        res.json::<Credentials>()
            .await
            .map_err(|source| TokenError::Unreachable { endpoint, source })
    }
}

#[async_trait]
impl TokenProvider for HttpTokenProvider {
    async fn fetch_token(&self, params: &JoinParams) -> Result<Credentials, BoxError> {
        self.request(params, false).await.map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::Mutex;

    use super::*;

    #[test]
    fn endpoint_normalizes_schemes_and_slashes() {
        assert_eq!(
            token_endpoint(" ws://26.1.2.3:7881/ "),
            "http://26.1.2.3:7881/token"
        );
        assert_eq!(token_endpoint("wss://h"), "https://h/token");
        assert_eq!(token_endpoint("http://h:1"), "http://h:1/token");
        assert_eq!(token_endpoint("h:7881"), "http://h:7881/token");
    }

    /// A captured request to the one-shot mock server below.
    #[derive(Debug, Clone)]
    struct CapturedRequest {
        authorization: Option<String>,
        body: String,
    }

    fn header_value<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
        let needle = format!("{name}: ");
        headers.lines().find_map(|line| {
            if line.len() > needle.len() && line[..needle.len()].eq_ignore_ascii_case(&needle) {
                Some(line[needle.len()..].trim())
            } else {
                None
            }
        })
    }

    /// Minimal one-shot HTTP server: accepts exactly one connection, reads headers +
    /// body, hands the request back through `captured`, then writes `response` verbatim
    /// and closes. Good enough to assert on headers/body shape without pulling in an
    /// HTTP mocking crate for a single test.
    async fn one_shot_server(
        response: &'static str,
        captured: Arc<Mutex<Option<CapturedRequest>>>,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut data = Vec::new();
            let mut buf = [0u8; 4096];
            let (header_end, content_length) = loop {
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0, "connection closed before full request arrived");
                data.extend_from_slice(&buf[..n]);
                if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&data[..pos]).to_string();
                    let len = header_value(&headers, "content-length")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    break (pos + 4, len);
                }
            };
            while data.len() < header_end + content_length {
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0, "connection closed before full body arrived");
                data.extend_from_slice(&buf[..n]);
            }
            let headers = String::from_utf8_lossy(&data[..header_end]).to_string();
            let body =
                String::from_utf8_lossy(&data[header_end..header_end + content_length]).to_string();
            *captured.lock().await = Some(CapturedRequest {
                authorization: header_value(&headers, "authorization").map(str::to_owned),
                body,
            });
            socket.write_all(response.as_bytes()).await.unwrap();
            let _ = socket.shutdown().await;
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn sends_bearer_and_no_password() {
        let captured = Arc::new(Mutex::new(None));
        let server_url = one_shot_server(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 36\r\nConnection: close\r\n\r\n{\"token\":\"lk-token\",\"url\":\"wss://x\"}",
            captured.clone(),
        )
        .await;

        let provider = HttpTokenProvider::new();
        let params = JoinParams {
            server_url,
            room: "11111111-1111-1111-1111-111111111111".into(),
            access_token: "my-access-token".into(),
        };
        let creds = provider.fetch_token(&params).await.unwrap();
        assert_eq!(creds.token, "lk-token");
        assert_eq!(creds.url, "wss://x");

        let req = captured.lock().await.take().unwrap();
        assert_eq!(req.authorization.as_deref(), Some("Bearer my-access-token"));
        let body: serde_json::Value = serde_json::from_str(&req.body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({ "room": "11111111-1111-1111-1111-111111111111", "viewer": false })
        );
        assert!(
            !req.body.contains("password"),
            "request body must never carry a password field"
        );
        assert!(
            !req.body.contains("name"),
            "request body must never carry a free-text name field"
        );
    }

    #[tokio::test]
    async fn unauthorized_maps_to_signin_error() {
        let captured = Arc::new(Mutex::new(None));
        let server_url = one_shot_server(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 46\r\nConnection: close\r\n\r\n{\"error\":\"Entre com sua conta (atualize o app).\"}",
            captured,
        )
        .await;

        let provider = HttpTokenProvider::new();
        let params = JoinParams {
            server_url,
            room: "room".into(),
            access_token: "expired".into(),
        };
        let err = provider.request(&params, false).await.unwrap_err();
        assert!(matches!(
            err,
            TokenError::SignInRequired(ref m) if m == "Entre com sua conta (atualize o app)."
        ));
    }

    #[tokio::test]
    async fn forbidden_maps_to_not_member_error() {
        let captured = Arc::new(Mutex::new(None));
        let server_url = one_shot_server(
            "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: 20\r\nConnection: close\r\n\r\n{\"error\":\"proibido\"}",
            captured,
        )
        .await;

        let provider = HttpTokenProvider::new();
        let params = JoinParams {
            server_url,
            room: "room".into(),
            access_token: "valid-but-not-a-member".into(),
        };
        let err = provider.request(&params, false).await.unwrap_err();
        assert!(matches!(err, TokenError::NotMember(ref m) if m == "proibido"));
    }
}

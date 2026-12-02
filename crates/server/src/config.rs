use std::net::SocketAddr;
use std::time::Duration;

use thiserror::Error;

pub const DEFAULT_BIND: &str = "127.0.0.1:7890";

/// Default interval the `/ws` connection handler polls `session_is_active` at, when
/// `WS_SESSION_POLL_SECS` is unset.
pub const DEFAULT_WS_SESSION_POLL_INTERVAL: Duration = Duration::from_secs(30);

/// Default base URL invite links are built from, when `PUBLIC_APP_URL` is unset.
pub const DEFAULT_PUBLIC_APP_URL: &str = "https://chat.microbates.com";

/// Default directory avatar files are stored under, when `AVATAR_DIR` is unset.
pub const DEFAULT_AVATAR_DIR: &str = "/data/avatars";

/// Minimum length (in bytes) required for `JWT_SECRET`, matching the HS256 key-size
/// guidance in RFC 7518 §3.2 (at least 256 bits).
pub const MIN_JWT_SECRET_LEN: usize = 32;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("missing required environment variable {0}")]
    Missing(&'static str),
    #[error("invalid value for {name}: {reason}")]
    Invalid { name: &'static str, reason: String },
}

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub resend_api_key: String,
    pub resend_from: String,
    pub livekit_api_key: String,
    pub livekit_api_secret: String,
    pub livekit_url: String,
    /// HTTP(S) counterpart of `livekit_url`, used for server-to-server calls (e.g. the
    /// RoomService API in Task 4B). Defaults to `livekit_url` with `wss://`/`ws://`
    /// replaced by `https://`/`http://`.
    pub livekit_api_url: String,
    pub bind: SocketAddr,
    /// Whether to trust the last `X-Forwarded-For` entry as the rate-limiter key instead
    /// of the TCP peer address. Defaults to `false`: trusting `X-Forwarded-For` by default
    /// would let any direct client spoof its rate-limit identity, so this must be turned
    /// on explicitly once the server is known to sit behind exactly one trusted reverse
    /// proxy (Caddy) that overwrites rather than appends to the header.
    pub trust_forwarded_for: bool,
    /// Base URL invite links are built from (`<public_app_url>/#/convite/<code>`).
    /// Defaults to [`DEFAULT_PUBLIC_APP_URL`]; any trailing slash is stripped so the
    /// link is never built with a doubled `//`.
    pub public_app_url: String,
    /// Directory avatar files are stored under. Defaults to [`DEFAULT_AVATAR_DIR`].
    pub avatar_dir: String,
    /// How often an open `/ws` connection re-checks `session_is_active` to notice a
    /// revoked/expired session and close with `4002`. Defaults to
    /// [`DEFAULT_WS_SESSION_POLL_INTERVAL`] (30 s); overridable (down to sub-second) so
    /// tests don't have to sleep 30 real seconds to exercise that close path.
    pub ws_session_poll_interval: Duration,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("jwt_secret", &"<redacted>")
            .field("resend_api_key", &"<redacted>")
            .field("resend_from", &self.resend_from)
            .field("livekit_api_key", &self.livekit_api_key)
            .field("livekit_api_secret", &"<redacted>")
            .field("livekit_url", &self.livekit_url)
            .field("livekit_api_url", &self.livekit_api_url)
            .field("bind", &self.bind)
            .field("trust_forwarded_for", &self.trust_forwarded_for)
            .field("public_app_url", &self.public_app_url)
            .field("avatar_dir", &self.avatar_dir)
            .field("ws_session_poll_interval", &self.ws_session_poll_interval)
            .finish()
    }
}

/// Derives the HTTP(S) scheme a LiveKit websocket URL implies: `wss://` -> `https://`,
/// `ws://` -> `http://`. Callers must only pass a URL already validated to start with one
/// of those two schemes.
fn derive_api_url(livekit_url: &str) -> String {
    if let Some(rest) = livekit_url.strip_prefix("wss://") {
        format!("https://{rest}")
    } else {
        let rest = livekit_url
            .strip_prefix("ws://")
            .expect("livekit_url was validated to start with ws:// or wss://");
        format!("http://{rest}")
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Builds the config from an arbitrary variable source (testable without touching the
    /// process env).
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |name: &'static str| lookup(name).filter(|v| !v.trim().is_empty());

        let database_url = get("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?;

        let jwt_secret = get("JWT_SECRET").ok_or(ConfigError::Missing("JWT_SECRET"))?;
        if jwt_secret.len() < MIN_JWT_SECRET_LEN {
            return Err(ConfigError::Invalid {
                name: "JWT_SECRET",
                reason: format!("must be at least {MIN_JWT_SECRET_LEN} bytes"),
            });
        }

        let livekit_api_key =
            get("LIVEKIT_API_KEY").ok_or(ConfigError::Missing("LIVEKIT_API_KEY"))?;
        let livekit_api_secret =
            get("LIVEKIT_API_SECRET").ok_or(ConfigError::Missing("LIVEKIT_API_SECRET"))?;

        let livekit_url = get("LIVEKIT_URL").ok_or(ConfigError::Missing("LIVEKIT_URL"))?;
        if !(livekit_url.starts_with("ws://") || livekit_url.starts_with("wss://")) {
            return Err(ConfigError::Invalid {
                name: "LIVEKIT_URL",
                reason: "must start with ws:// or wss://".to_owned(),
            });
        }

        let livekit_api_url =
            get("LIVEKIT_API_URL").unwrap_or_else(|| derive_api_url(&livekit_url));

        let bind = get("SERVER_BIND")
            .unwrap_or_else(|| DEFAULT_BIND.to_owned())
            .parse()
            .map_err(|e: std::net::AddrParseError| ConfigError::Invalid {
                name: "SERVER_BIND",
                reason: e.to_string(),
            })?;

        let trust_forwarded_for = get("TRUST_FORWARDED_FOR")
            .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
            .unwrap_or(false);

        let public_app_url = get("PUBLIC_APP_URL")
            .unwrap_or_else(|| DEFAULT_PUBLIC_APP_URL.to_owned())
            .trim_end_matches('/')
            .to_owned();

        let avatar_dir = get("AVATAR_DIR").unwrap_or_else(|| DEFAULT_AVATAR_DIR.to_owned());

        let ws_session_poll_interval = match get("WS_SESSION_POLL_SECS") {
            Some(raw) => {
                let secs: f64 = raw.parse().map_err(|_| ConfigError::Invalid {
                    name: "WS_SESSION_POLL_SECS",
                    reason: "must be a number of seconds".to_owned(),
                })?;
                if !secs.is_finite() || secs <= 0.0 {
                    return Err(ConfigError::Invalid {
                        name: "WS_SESSION_POLL_SECS",
                        reason: "must be positive".to_owned(),
                    });
                }
                Duration::from_secs_f64(secs)
            }
            None => DEFAULT_WS_SESSION_POLL_INTERVAL,
        };

        let resend_api_key = get("RESEND_API_KEY").ok_or(ConfigError::Missing("RESEND_API_KEY"))?;
        let resend_from = lookup("RESEND_FROM")
            .unwrap_or_else(|| "Microbates <no-reply@microbates.com>".to_owned());
        if resend_from.trim().is_empty() || resend_from.contains('\r') || resend_from.contains('\n')
        {
            return Err(ConfigError::Invalid {
                name: "RESEND_FROM",
                reason: "must be nonempty and contain no line breaks".to_owned(),
            });
        }

        Ok(Self {
            database_url,
            jwt_secret,
            resend_api_key,
            resend_from,
            livekit_api_key,
            livekit_api_secret,
            livekit_url,
            livekit_api_url,
            bind,
            trust_forwarded_for,
            public_app_url,
            avatar_dir,
            ws_session_poll_interval,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn base_vars() -> HashMap<&'static str, &'static str> {
        let mut map = HashMap::new();
        map.insert("DATABASE_URL", "postgres://localhost/test");
        map.insert("JWT_SECRET", "01234567890123456789012345678901");
        map.insert("LIVEKIT_API_KEY", "k");
        map.insert("LIVEKIT_API_SECRET", "s");
        map.insert("LIVEKIT_URL", "wss://lk.example.com");
        map.insert("RESEND_API_KEY", "re_test_not_a_secret");
        map
    }

    fn lookup(vars: HashMap<&'static str, &'static str>) -> impl Fn(&str) -> Option<String> {
        move |name| vars.get(name).map(|v| (*v).to_owned())
    }

    #[test]
    fn happy_path_uses_defaults_for_optional_vars() {
        let cfg = Config::from_lookup(lookup(base_vars())).unwrap();
        assert_eq!(cfg.bind, DEFAULT_BIND.parse().unwrap());
        assert_eq!(cfg.livekit_api_url, "https://lk.example.com");
        assert!(!cfg.trust_forwarded_for);
        assert_eq!(cfg.public_app_url, DEFAULT_PUBLIC_APP_URL);
        assert_eq!(cfg.avatar_dir, DEFAULT_AVATAR_DIR);
        assert_eq!(
            cfg.ws_session_poll_interval,
            DEFAULT_WS_SESSION_POLL_INTERVAL
        );
    }

    #[test]
    fn explicit_ws_session_poll_secs_overrides_default() {
        let mut vars = base_vars();
        vars.insert("WS_SESSION_POLL_SECS", "0.25");
        let cfg = Config::from_lookup(lookup(vars)).unwrap();
        assert_eq!(cfg.ws_session_poll_interval, Duration::from_millis(250));
    }

    #[test]
    fn non_numeric_ws_session_poll_secs_is_an_error() {
        let mut vars = base_vars();
        vars.insert("WS_SESSION_POLL_SECS", "soon");
        assert!(matches!(
            Config::from_lookup(lookup(vars)).unwrap_err(),
            ConfigError::Invalid {
                name: "WS_SESSION_POLL_SECS",
                ..
            }
        ));
    }

    #[test]
    fn explicit_avatar_dir_overrides_default() {
        let mut vars = base_vars();
        vars.insert("AVATAR_DIR", "/tmp/avatars");
        let cfg = Config::from_lookup(lookup(vars)).unwrap();
        assert_eq!(cfg.avatar_dir, "/tmp/avatars");
    }

    #[test]
    fn public_app_url_strips_trailing_slash() {
        let mut vars = base_vars();
        vars.insert("PUBLIC_APP_URL", "https://example.com/");
        let cfg = Config::from_lookup(lookup(vars)).unwrap();
        assert_eq!(cfg.public_app_url, "https://example.com");
    }

    #[test]
    fn derives_http_api_url_from_plain_ws() {
        let mut vars = base_vars();
        vars.insert("LIVEKIT_URL", "ws://127.0.0.1:7880");
        let cfg = Config::from_lookup(lookup(vars)).unwrap();
        assert_eq!(cfg.livekit_api_url, "http://127.0.0.1:7880");
    }

    #[test]
    fn explicit_livekit_api_url_overrides_derivation() {
        let mut vars = base_vars();
        vars.insert("LIVEKIT_API_URL", "https://override.example.com");
        let cfg = Config::from_lookup(lookup(vars)).unwrap();
        assert_eq!(cfg.livekit_api_url, "https://override.example.com");
    }

    #[test]
    fn missing_database_url_is_an_error() {
        let mut vars = base_vars();
        vars.remove("DATABASE_URL");
        assert_eq!(
            Config::from_lookup(lookup(vars)).unwrap_err(),
            ConfigError::Missing("DATABASE_URL")
        );
    }

    #[test]
    fn missing_jwt_secret_is_an_error() {
        let mut vars = base_vars();
        vars.remove("JWT_SECRET");
        assert_eq!(
            Config::from_lookup(lookup(vars)).unwrap_err(),
            ConfigError::Missing("JWT_SECRET")
        );
    }

    #[test]
    fn short_jwt_secret_is_an_error() {
        let mut vars = base_vars();
        vars.insert("JWT_SECRET", "too-short");
        assert!(matches!(
            Config::from_lookup(lookup(vars)).unwrap_err(),
            ConfigError::Invalid {
                name: "JWT_SECRET",
                ..
            }
        ));
    }

    #[test]
    fn missing_livekit_keys_are_errors() {
        for key in ["LIVEKIT_API_KEY", "LIVEKIT_API_SECRET", "LIVEKIT_URL"] {
            let mut vars = base_vars();
            vars.remove(key);
            let err = Config::from_lookup(lookup(vars)).unwrap_err();
            assert_eq!(err, ConfigError::Missing(key), "missing {key}");
        }
    }

    #[test]
    fn invalid_livekit_url_is_an_error() {
        let mut vars = base_vars();
        vars.insert("LIVEKIT_URL", "http://x:7880");
        assert!(matches!(
            Config::from_lookup(lookup(vars)).unwrap_err(),
            ConfigError::Invalid {
                name: "LIVEKIT_URL",
                ..
            }
        ));
    }

    #[test]
    fn invalid_bind_is_an_error() {
        let mut vars = base_vars();
        vars.insert("SERVER_BIND", "not-an-addr");
        assert!(matches!(
            Config::from_lookup(lookup(vars)).unwrap_err(),
            ConfigError::Invalid {
                name: "SERVER_BIND",
                ..
            }
        ));
    }

    #[test]
    fn debug_redacts_secrets() {
        let cfg = Config::from_lookup(lookup(base_vars())).unwrap();
        let debug_output = format!("{cfg:?}");
        assert!(!debug_output.contains("postgres://localhost/test"));
        assert!(!debug_output.contains("01234567890123456789012345678901"));
        assert!(!debug_output.contains("re_test_not_a_secret"));
    }

    #[test]
    fn email_provider_requires_nonempty_key_and_defaults_sender() {
        for value in [None, Some(""), Some("   ")] {
            let mut vars = base_vars();
            vars.remove("RESEND_API_KEY");
            if let Some(value) = value {
                vars.insert("RESEND_API_KEY", value);
            }
            assert_eq!(
                Config::from_lookup(lookup(vars)).unwrap_err(),
                ConfigError::Missing("RESEND_API_KEY")
            );
        }
        let config = Config::from_lookup(lookup(base_vars())).unwrap();
        assert_eq!(config.resend_from, "Microbates <no-reply@microbates.com>");
    }

    #[test]
    fn email_sender_rejects_empty_or_header_injection_without_echoing_input() {
        for value in ["", " ", "sender@example.test\r\nBcc: target@example.test"] {
            let mut vars = base_vars();
            vars.insert("RESEND_FROM", value);
            let error = Config::from_lookup(lookup(vars)).unwrap_err();
            assert!(matches!(
                error,
                ConfigError::Invalid {
                    name: "RESEND_FROM",
                    ..
                }
            ));
            assert!(!format!("{error:?}").contains("target@example.test"));
        }
    }
}

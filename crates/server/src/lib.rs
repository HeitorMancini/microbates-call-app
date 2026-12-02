//! Account-based HTTP server for Sheeshcord: auth endpoints, and (from later tasks)
//! LiveKit tokens and roda management. Replaces the old shared-password server.

pub mod auth_routes;
pub mod avatar;
pub mod config;
pub mod email;
pub mod email_verification_routes;
pub mod hub;
pub mod jwt;
pub mod limiter;
pub mod livekit;
pub mod message_routes;
pub mod presence;
pub mod profile_routes;
pub mod roda_routes;
pub mod token_route;
pub mod ws;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{MatchedPath, Request};
use axum::routing::get;
use axum::Router;
use chat_store::email_verification::VerificationKey;
use chat_store::keyring::Keyring;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

pub use config::{Config, ConfigError};
pub use hub::Hub;
pub use limiter::{Limiter, Rule};

pub struct AppState {
    pub pool: PgPool,
    pub keyring: Keyring,
    pub verification_key: VerificationKey,
    pub email_sender: Arc<dyn email::VerificationEmailSender>,
    pub config: Config,
    pub hub: Hub,
    pub limiter: Limiter,
    pub avatar_store: avatar::AvatarStore,
    pub presence: presence::PresenceCache,
}

/// Builds the router. The CORS policy mirrors the old shared-password server (any
/// origin, since this is a local-network app with no cookies/credentials involved) but
/// additionally allows the `Authorization` header the Bearer-token auth endpoints require.
pub fn build_app(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    // `GET /ws?token=<jwt>` carries its access token in the query string, so the span
    // built for every request must record only the matched route path -- never the full
    // URI/query -- or a raised log level (e.g. `RUST_LOG=debug`/`tower_http=debug`) could
    // print a live JWT. `DefaultMakeSpan` (what `TraceLayer::new_for_http()` uses) records
    // the full URI including its query string, so it is replaced here.
    let trace = TraceLayer::new_for_http().make_span_with(|req: &Request<_>| {
        let path = req
            .extensions()
            .get::<MatchedPath>()
            .map(MatchedPath::as_str)
            .unwrap_or_else(|| req.uri().path());
        tracing::info_span!("request", method = %req.method(), path)
    });

    Router::new()
        .route("/health", get(health))
        .merge(auth_routes::router())
        .merge(email_verification_routes::router())
        .merge(token_route::router())
        .merge(roda_routes::router())
        .merge(message_routes::router())
        .merge(ws::router())
        .merge(profile_routes::router())
        .merge(presence::router())
        .layer(cors)
        .layer(trace)
        .with_state(Arc::new(state))
}

async fn health() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({ "status": "ok" }))
}

/// Serves `build_app(state)` on an already bound listener until `shutdown` resolves.
/// `into_make_service_with_connect_info` is required so the `ConnectInfo<SocketAddr>`
/// extension used for rate-limiter keys is populated on real connections.
pub async fn serve(
    listener: TcpListener,
    state: AppState,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(
        listener,
        build_app(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
}

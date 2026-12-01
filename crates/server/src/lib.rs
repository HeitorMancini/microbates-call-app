//! Account-based HTTP server for Sheeshcord: auth endpoints, and (from later tasks)
//! LiveKit tokens and roda management. Replaces the old shared-password `token-server`.

pub mod auth_routes;
pub mod avatar;
pub mod config;
pub mod jwt;
pub mod limiter;
pub mod livekit;
pub mod presence;
pub mod profile_routes;
pub mod roda_routes;
pub mod token_route;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::routing::get;
use axum::Router;
use chat_store::keyring::Keyring;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

pub use config::{Config, ConfigError};
pub use limiter::{Limiter, Rule};

/// WebSocket/room fan-out hub. Stubbed until Task 5 fills it in; held here now so
/// `AppState`'s shape does not change when that task lands.
#[derive(Clone, Default)]
pub struct Hub;

pub struct AppState {
    pub pool: PgPool,
    pub keyring: Keyring,
    pub config: Config,
    pub hub: Hub,
    pub limiter: Limiter,
    pub avatar_store: avatar::AvatarStore,
    pub presence: presence::PresenceCache,
}

/// Builds the router. The CORS policy mirrors the old `token-server` (any origin, since
/// this is a local-network app with no cookies/credentials involved) but additionally
/// allows the `Authorization` header the Bearer-token auth endpoints require.
pub fn build_app(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/health", get(health))
        .merge(auth_routes::router())
        .merge(token_route::router())
        .merge(roda_routes::router())
        .merge(profile_routes::router())
        .merge(presence::router())
        .layer(cors)
        .layer(TraceLayer::new_for_http())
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

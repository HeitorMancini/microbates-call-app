use chat_store::email_verification::VerificationKey;
use chat_store::keyring::Keyring;
use server::{AppState, Config, Hub, Limiter};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info")),
        )
        .init();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(e) => {
            tracing::error!("{e}");
            std::process::exit(2);
        }
    };

    let keyring = match Keyring::from_env() {
        Ok(keyring) => keyring,
        Err(e) => {
            tracing::error!("{e}");
            std::process::exit(2);
        }
    };

    let verification_key = match VerificationKey::from_env() {
        Ok(key) => key,
        Err(e) => {
            tracing::error!("{e}");
            std::process::exit(2);
        }
    };
    let email_client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
    {
        Ok(client) => client,
        Err(e) => {
            tracing::error!("failed to initialize email client: {e}");
            std::process::exit(2);
        }
    };
    let email_sender = std::sync::Arc::new(server::email::ResendEmailSender::new(
        email_client,
        config.resend_api_key.clone(),
        config.resend_from.clone(),
    ));

    let pool = match PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await
    {
        Ok(pool) => pool,
        Err(e) => {
            tracing::error!("failed to connect to database: {e}");
            std::process::exit(1);
        }
    };

    if let Err(e) = chat_store::MIGRATOR.run(&pool).await {
        tracing::error!("failed to run migrations: {e}");
        std::process::exit(1);
    }

    let listener = match tokio::net::TcpListener::bind(config.bind).await {
        Ok(listener) => listener,
        Err(e) => {
            tracing::error!(bind = %config.bind, "failed to bind: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!(bind = %config.bind, "server listening");

    let avatar_store = match server::avatar::AvatarStore::new(&config.avatar_dir) {
        Ok(store) => store,
        Err(e) => {
            tracing::error!(dir = %config.avatar_dir, "failed to open avatar dir: {e}");
            std::process::exit(1);
        }
    };

    let presence = server::presence::PresenceCache::new(std::sync::Arc::new(
        server::presence::LiveKitSource::new(
            config.livekit_api_url.clone(),
            config.livekit_api_key.clone(),
            config.livekit_api_secret.clone(),
        ),
    ));

    let cleanup_pool = pool.clone();
    let (cleanup_cancel, mut cleanup_cancelled) = tokio::sync::oneshot::channel::<()>();
    let cleanup = tokio::spawn(async move {
        let mut ticks = tokio::time::interval(std::time::Duration::from_secs(10 * 60));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = &mut cleanup_cancelled => break,
                _ = ticks.tick() => {
                    if chat_store::email_verification::cleanup_expired(&cleanup_pool, time::OffsetDateTime::now_utc()).await.is_err() {
                        tracing::warn!("email verification cleanup failed");
                    }
                }
            }
        }
    });

    let state = AppState {
        pool,
        keyring,
        verification_key,
        email_sender,
        config,
        hub: Hub::default(),
        limiter: Limiter::new(),
        avatar_store,
        presence,
    };

    let shutdown = async move {
        let ctrl_c = async {
            let _ = tokio::signal::ctrl_c().await;
        };
        #[cfg(unix)]
        let term = async {
            if let Ok(mut s) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                s.recv().await;
            }
        };
        #[cfg(not(unix))]
        let term = std::future::pending::<()>();
        tokio::select! {
            () = ctrl_c => {},
            () = term => {},
        }
        tracing::info!("shutting down");
        let _ = cleanup_cancel.send(());
    };
    let result = server::serve(listener, state, shutdown).await;
    cleanup.abort();
    let _ = cleanup.await;
    if let Err(e) = result {
        tracing::error!("server error: {e}");
        std::process::exit(1);
    }
}

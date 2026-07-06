mod app;
mod config;
mod error;
mod routes;
mod sep58;
mod soroban_rpc;
mod source_artifacts;
mod state;
mod store;
mod worker;

use anyhow::Context;
use config::Config;
use sqlx_postgres::PgPoolOptions;
use store::VerificationStore;
use tokio::net::TcpListener;
use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Local development uses the checked-in .env.example template. Existing
    // process environment variables still take precedence over values in .env.
    dotenvy::dotenv().ok();
    init_tracing();

    let config = Config::from_env()?;
    info!(
        redis_configured = config.redis_url.is_some(),
        object_store_configured = config.object_store_bucket.is_some(),
        public_base_url = config.public_base_url.as_deref().unwrap_or(""),
        "configuration loaded"
    );
    let store = build_store(&config).await?;
    let state = state::AppState::new(store, config.clone());
    let _worker = worker::spawn_background_worker(config.clone(), state.store.clone());
    let app = app::router(state);
    let listener = TcpListener::bind(config.bind_addr)
        .await
        .context("failed to bind API listener")?;

    info!(addr = %listener.local_addr()?, "stellar-rfs-api listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("API server exited with error")?;

    Ok(())
}

async fn build_store(config: &Config) -> anyhow::Result<VerificationStore> {
    let Some(database_url) = config.database_url.as_deref() else {
        warn!("STELLAR_RFS_DATABASE_URL is not set; using in-memory verification store");
        return Ok(VerificationStore::in_memory());
    };

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(database_url)
        .await
        .context("failed to connect to PostgreSQL")?;

    sqlx_macros::migrate!("../../migrations")
        .run(&pool)
        .await
        .context("failed to apply database migrations")?;

    Ok(VerificationStore::postgres(pool))
}

fn init_tracing() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "stellar_rfs_api=info,tower_http=info,axum=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

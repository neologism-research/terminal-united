//! `tu-server` binary entry point with OpenTelemetry OTLP export, JSON logging, and SIGTERM handling.

use std::net::SocketAddr;

use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tracing::info;
use tu_server::telemetry::init_telemetry;
use tu_server::{AppState, DEFAULT_DATABASE_URL, ServerConfig, serve_with_listener};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let telemetry = init_telemetry()?;

    let bind_addr: SocketAddr = std::env::var("TU_BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8080".to_owned())
        .parse()?;
    let database_url = std::env::var("DATABASE_URL")
        .or_else(|_| std::env::var("TU_DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_DATABASE_URL.to_owned());

    let config = ServerConfig {
        bind_addr,
        database_url,
        ..ServerConfig::default()
    };

    let shutdown = CancellationToken::new();
    let state = AppState::init(&config, shutdown.clone()).await?;
    let listener = TcpListener::bind(config.bind_addr).await?;
    let actual_addr = listener.local_addr()?;

    info!(
        addr = %actual_addr,
        db_target = %redact_database_url(&config.database_url),
        otlp_endpoint = telemetry.otlp_endpoint().unwrap_or("disabled"),
        "tu-server online"
    );

    let signal_token = shutdown.clone();
    tokio::spawn(async move {
        wait_for_shutdown_signal().await;
        info!("shutdown signal received; draining connections");
        signal_token.cancel();
    });

    let serve_result = serve_with_listener(listener, state).await;
    info!("tu-server stopped cleanly");

    // Flush OTLP spans, metrics, and logs off the async worker pool before exit.
    let _ = tokio::task::spawn_blocking(move || telemetry.shutdown()).await;

    serve_result
}

/// Strip credentials from a PostgreSQL URL before logging it.
fn redact_database_url(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => match rest.split_once('@') {
            Some((_, host_and_db)) => format!("{scheme}://***@{host_and_db}"),
            None => url.to_owned(),
        },
        None => "***".to_owned(),
    }
}

async fn wait_for_shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

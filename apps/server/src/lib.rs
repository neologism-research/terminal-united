//! Terminal United authoritative server (`tu-server`).

pub mod games;
pub mod http;
pub mod rate_limit;
pub mod rooms;
pub mod store;
pub mod telemetry;
pub mod ws;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::middleware;
use axum::routing::any;
use map_engine::WorldMaps;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;

use crate::rate_limit::KeyedRateLimiter;
use crate::rooms::RoomRegistry;
use crate::store::Store;
use crate::telemetry::{ServerMetrics, http_metrics_middleware};

/// Default local development PostgreSQL URL.
pub const DEFAULT_DATABASE_URL: &str =
    "postgres://postgres:postgres@127.0.0.1:5432/terminal_united";

/// Server runtime configuration.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: SocketAddr,
    pub database_url: String,
    pub db_schema: Option<String>,
    pub max_claims_per_hour: usize,
    pub max_handshakes_per_min: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::from(([0, 0, 0, 0], 8080)),
            database_url: DEFAULT_DATABASE_URL.to_owned(),
            db_schema: None,
            max_claims_per_hour: 5,
            max_handshakes_per_min: 10,
        }
    }
}

/// Shared, cheaply cloneable Axum application state.
#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub rooms: Arc<RoomRegistry>,
    pub metrics: ServerMetrics,
    pub started_at: Instant,
    pub next_conn_id: Arc<AtomicU64>,
    pub claim_limiter: Arc<KeyedRateLimiter<String>>,
    pub handshake_limiter: Arc<KeyedRateLimiter<String>>,
    pub bbs_limiter: Arc<KeyedRateLimiter<String>>,
    pub shutdown: CancellationToken,
    account_connections: Arc<Mutex<HashMap<String, usize>>>,
}

impl AppState {
    /// Initialize PostgreSQL, validate all compiled maps, and spawn all room actors.
    pub async fn init(config: &ServerConfig, shutdown: CancellationToken) -> anyhow::Result<Self> {
        let maps = WorldMaps::load_embedded()?;
        let store =
            Store::connect_url_with_schema(&config.database_url, config.db_schema.as_deref())
                .await?;
        let rooms = RoomRegistry::spawn_all(&maps, store.clone(), shutdown.clone()).await?;

        Ok(Self {
            store,
            rooms: Arc::new(rooms),
            metrics: ServerMetrics::new(),
            started_at: Instant::now(),
            next_conn_id: Arc::new(AtomicU64::new(1)),
            claim_limiter: Arc::new(KeyedRateLimiter::new(
                config.max_claims_per_hour,
                Duration::from_secs(3600),
            )),
            handshake_limiter: Arc::new(KeyedRateLimiter::new(
                config.max_handshakes_per_min,
                Duration::from_secs(60),
            )),
            bbs_limiter: Arc::new(KeyedRateLimiter::new(10, Duration::from_secs(60))),
            shutdown,
            account_connections: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn acquire_account_slot(&self, user_id: &str, max: usize) -> bool {
        let Ok(mut map) = self.account_connections.lock() else {
            return true;
        };
        let count = map.entry(user_id.to_owned()).or_insert(0);
        if *count >= max {
            return false;
        }
        *count += 1;
        true
    }

    pub fn release_account_slot(&self, user_id: &str) {
        if let Ok(mut map) = self.account_connections.lock()
            && let Some(count) = map.get_mut(user_id)
        {
            *count = count.saturating_sub(1);
            if *count == 0 {
                map.remove(user_id);
            }
        }
    }
}

/// Construct the complete Axum HTTP + WebSocket router.
pub fn build_router(state: AppState) -> Router {
    http::router()
        .route("/ws", any(ws::ws_handler))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            http_metrics_middleware,
        ))
        .layer(RequestBodyLimitLayer::new(16 * 1024))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Bind `listener`, serve until `shutdown` triggers, and cleanly join all room tasks.
pub async fn serve_with_listener(listener: TcpListener, state: AppState) -> anyhow::Result<()> {
    let app = build_router(state.clone());
    let shutdown = state.shutdown.clone();

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown.cancelled().await;
    })
    .await?;

    state.rooms.join_all().await;
    Ok(())
}

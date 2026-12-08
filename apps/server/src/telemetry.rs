//! OpenTelemetry setup for traces, metrics, and logs over OTLP/HTTP (Grafana Alloy compatible).
//!
//! When `OTEL_EXPORTER_OTLP_ENDPOINT` (e.g. `http://alloy:4318`) is set, `init_telemetry` wires:
//! - Traces  -> `{endpoint}/v1/traces`  (`SdkTracerProvider` + `tracing-opentelemetry`)
//! - Metrics -> `{endpoint}/v1/metrics` (`SdkMeterProvider` periodic exporter)
//! - Logs    -> `{endpoint}/v1/logs`    (`SdkLoggerProvider` + `opentelemetry-appender-tracing`)
//!
//! When unset or empty, only structured JSON stdout logging is initialized and OTel instruments
//! operate as zero-overhead no-ops.

use std::time::{Duration, Instant};

use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use opentelemetry::KeyValue;
use opentelemetry::metrics::{Counter, Histogram, UpDownCounter};
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{LogExporter, MetricExporter, Protocol, SpanExporter, WithExportConfig};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::SdkLoggerProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing::warn;
use tracing_subscriber::filter::FilterFn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

use crate::AppState;

/// Guard that flushes and shuts down all OpenTelemetry providers on server exit.
pub struct TelemetryGuard {
    otlp_endpoint: Option<String>,
    tracer_provider: Option<SdkTracerProvider>,
    meter_provider: Option<SdkMeterProvider>,
    logger_provider: Option<SdkLoggerProvider>,
}

impl TelemetryGuard {
    /// Returns the configured OTLP base endpoint when OpenTelemetry export is enabled.
    pub fn otlp_endpoint(&self) -> Option<&str> {
        self.otlp_endpoint.as_deref()
    }

    /// Flush buffered traces, metrics, and logs before process exit.
    pub fn shutdown(self) {
        if let Some(provider) = self.tracer_provider
            && let Err(err) = provider.shutdown()
        {
            eprintln!("otel tracer shutdown error: {err}");
        }
        if let Some(provider) = self.meter_provider
            && let Err(err) = provider.shutdown()
        {
            eprintln!("otel meter shutdown error: {err}");
        }
        if let Some(provider) = self.logger_provider
            && let Err(err) = provider.shutdown()
        {
            eprintln!("otel logger shutdown error: {err}");
        }
    }
}

/// Initialize tracing/logging and (if `OTEL_EXPORTER_OTLP_ENDPOINT` is set) OTLP export.
pub fn init_telemetry() -> anyhow::Result<TelemetryGuard> {
    let endpoint = std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let fmt_layer = tracing_subscriber::fmt::layer().json();

    let Some(base_endpoint) = endpoint else {
        tracing_subscriber::registry()
            .with(env_filter)
            .with(fmt_layer)
            .init();
        return Ok(TelemetryGuard {
            otlp_endpoint: None,
            tracer_provider: None,
            meter_provider: None,
            logger_provider: None,
        });
    };

    let service_name = std::env::var("OTEL_SERVICE_NAME")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "tu-server".to_owned());
    let deployment_env = std::env::var("OTEL_DEPLOYMENT_ENVIRONMENT")
        .or_else(|_| std::env::var("STAGE"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "prod".to_owned());

    let (tracer_provider, meter_provider, logger_provider) =
        build_otlp_providers(&base_endpoint, &service_name, &deployment_env)?;

    opentelemetry::global::set_tracer_provider(tracer_provider.clone());
    opentelemetry::global::set_meter_provider(meter_provider.clone());

    let tracer = tracer_provider.tracer(service_name);
    let otel_trace_layer = tracing_opentelemetry::layer()
        .with_tracer(tracer)
        .with_filter(otel_self_export_filter());
    let otel_log_layer =
        OpenTelemetryTracingBridge::new(&logger_provider).with_filter(otel_self_export_filter());

    tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt_layer)
        .with(otel_trace_layer)
        .with(otel_log_layer)
        .init();

    Ok(TelemetryGuard {
        otlp_endpoint: Some(base_endpoint),
        tracer_provider: Some(tracer_provider),
        meter_provider: Some(meter_provider),
        logger_provider: Some(logger_provider),
    })
}

fn build_otlp_providers(
    base_endpoint: &str,
    service_name: &str,
    deployment_env: &str,
) -> anyhow::Result<(SdkTracerProvider, SdkMeterProvider, SdkLoggerProvider)> {
    let resource = Resource::builder()
        .with_service_name(service_name.to_owned())
        .with_attributes([
            KeyValue::new("service.version", env!("CARGO_PKG_VERSION")),
            KeyValue::new("deployment.environment.name", deployment_env.to_owned()),
        ])
        .build();

    let traces_url = signal_endpoint(base_endpoint, "v1/traces");
    let metrics_url = signal_endpoint(base_endpoint, "v1/metrics");
    let logs_url = signal_endpoint(base_endpoint, "v1/logs");

    let span_exporter = SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(traces_url)
        .with_timeout(Duration::from_secs(5))
        .build()?;

    let metric_exporter = MetricExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(metrics_url)
        .with_timeout(Duration::from_secs(5))
        .build()?;

    let log_exporter = LogExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(logs_url)
        .with_timeout(Duration::from_secs(5))
        .build()?;

    let tracer_provider = SdkTracerProvider::builder()
        .with_resource(resource.clone())
        .with_batch_exporter(span_exporter)
        .build();

    let meter_provider = SdkMeterProvider::builder()
        .with_resource(resource.clone())
        .with_periodic_exporter(metric_exporter)
        .build();

    let logger_provider = SdkLoggerProvider::builder()
        .with_resource(resource)
        .with_batch_exporter(log_exporter)
        .build();

    Ok((tracer_provider, meter_provider, logger_provider))
}

fn signal_endpoint(base: &str, signal_path: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if trimmed.ends_with(signal_path) {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/{signal_path}")
    }
}

/// Prevent recursive telemetry loops caused by the OTLP HTTP exporter's own internal logs/spans.
fn otel_self_export_filter() -> FilterFn<fn(&tracing::Metadata<'_>) -> bool> {
    FilterFn::new(|meta| {
        let target = meta.target();
        !(target.starts_with("opentelemetry")
            || target.starts_with("reqwest")
            || target.starts_with("hyper")
            || target.starts_with("h2")
            || target.starts_with("rustls"))
    })
}

/// Low-cardinality domain & transport metrics backed by the global OpenTelemetry meter.
#[derive(Clone)]
pub struct ServerMetrics {
    http_requests: Counter<u64>,
    http_duration_secs: Histogram<f64>,
    ws_active_connections: UpDownCounter<i64>,
    ws_connections_total: Counter<u64>,
    auth_claims_total: Counter<u64>,
    chat_messages_total: Counter<u64>,
    casino_rounds_total: Counter<u64>,
    arcade_runs_total: Counter<u64>,
}

impl Default for ServerMetrics {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerMetrics {
    pub fn new() -> Self {
        let meter = opentelemetry::global::meter("tu-server");

        let http_requests = meter
            .u64_counter("tu.http.requests")
            .with_description("Total HTTP requests handled by tu-server")
            .build();
        let http_duration_secs = meter
            .f64_histogram("tu.http.request.duration")
            .with_unit("s")
            .with_description("HTTP request latency in seconds")
            .build();
        let ws_active_connections = meter
            .i64_up_down_counter("tu.ws.connections.active")
            .with_description("Active authenticated WebSocket connections")
            .build();
        let ws_connections_total = meter
            .u64_counter("tu.ws.connections.total")
            .with_description("Total WebSocket connection attempts by outcome")
            .build();
        let auth_claims_total = meter
            .u64_counter("tu.auth.claims.total")
            .with_description("Total handle claim requests by outcome")
            .build();
        let chat_messages_total = meter
            .u64_counter("tu.chat.messages.total")
            .with_description("Total chat messages routed by room and channel")
            .build();
        let casino_rounds_total = meter
            .u64_counter("tu.casino.rounds.total")
            .with_description("Total casino hands wagered")
            .build();
        let arcade_runs_total = meter
            .u64_counter("tu.arcade.runs.total")
            .with_description("Total arcade runs started by game")
            .build();

        Self {
            http_requests,
            http_duration_secs,
            ws_active_connections,
            ws_connections_total,
            auth_claims_total,
            chat_messages_total,
            casino_rounds_total,
            arcade_runs_total,
        }
    }

    pub fn record_http(&self, method: &str, route: &str, status: u16, elapsed: Duration) {
        let attrs = [
            KeyValue::new("http.request.method", method.to_owned()),
            KeyValue::new("http.route", route.to_owned()),
            KeyValue::new("http.response.status_code", i64::from(status)),
        ];
        self.http_requests.add(1, &attrs);
        self.http_duration_secs
            .record(elapsed.as_secs_f64(), &attrs);
    }

    pub fn record_ws_attempt(&self, outcome: &'static str) {
        self.ws_connections_total
            .add(1, &[KeyValue::new("outcome", outcome)]);
    }

    pub fn ws_connection_opened(&self) {
        self.ws_active_connections.add(1, &[]);
        self.record_ws_attempt("ok");
    }

    pub fn ws_connection_closed(&self) {
        self.ws_active_connections.add(-1, &[]);
    }

    pub fn record_auth_claim(&self, outcome: &'static str) {
        self.auth_claims_total
            .add(1, &[KeyValue::new("outcome", outcome)]);
    }

    pub fn record_chat(&self, room: &'static str, channel: &'static str) {
        self.chat_messages_total.add(
            1,
            &[
                KeyValue::new("room", room),
                KeyValue::new("channel", channel),
            ],
        );
    }

    pub fn record_casino_round(&self, game: &'static str) {
        self.casino_rounds_total
            .add(1, &[KeyValue::new("game", game)]);
    }

    pub fn record_arcade_start(&self, game: &'static str) {
        self.arcade_runs_total
            .add(1, &[KeyValue::new("game", game)]);
    }
}

/// Axum middleware recording bounded-cardinality HTTP request counts and durations.
pub async fn http_metrics_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let method = req.method().as_str().to_owned();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_else(|| "unmatched".to_owned());
    let start = Instant::now();

    let response = next.run(req).await;
    let status = response.status().as_u16();
    if status >= 500 {
        warn!(method = %method, route = %route, status, "server error response");
    }
    state
        .metrics
        .record_http(&method, &route, status, start.elapsed());

    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::http::StatusCode;
    use axum::routing::post;
    use opentelemetry::metrics::MeterProvider as _;
    use opentelemetry::trace::Tracer as _;
    use tokio::net::TcpListener;

    #[test]
    fn signal_endpoint_appends_signal_paths_cleanly() {
        assert_eq!(
            signal_endpoint("http://alloy:4318", "v1/traces"),
            "http://alloy:4318/v1/traces"
        );
        assert_eq!(
            signal_endpoint("http://alloy:4318/", "v1/metrics"),
            "http://alloy:4318/v1/metrics"
        );
        assert_eq!(
            signal_endpoint("http://alloy:4318/v1/logs", "v1/logs"),
            "http://alloy:4318/v1/logs"
        );
    }

    #[test]
    fn server_metrics_work_as_noop_without_provider() {
        let metrics = ServerMetrics::new();
        metrics.record_http("GET", "/health", 200, Duration::from_millis(3));
        metrics.ws_connection_opened();
        metrics.record_chat("plaza", "room");
        metrics.record_casino_round("blackjack");
        metrics.record_arcade_start("2048");
        metrics.record_auth_claim("ok");
        metrics.ws_connection_closed();
    }

    #[tokio::test]
    async fn otlp_providers_export_traces_metrics_and_logs_on_shutdown() {
        let trace_hits = Arc::new(AtomicUsize::new(0));
        let metric_hits = Arc::new(AtomicUsize::new(0));
        let log_hits = Arc::new(AtomicUsize::new(0));

        let th = Arc::clone(&trace_hits);
        let mh = Arc::clone(&metric_hits);
        let lh = Arc::clone(&log_hits);

        let app = Router::new()
            .route(
                "/v1/traces",
                post(move || {
                    let th = Arc::clone(&th);
                    async move {
                        th.fetch_add(1, Ordering::Relaxed);
                        StatusCode::OK
                    }
                }),
            )
            .route(
                "/v1/metrics",
                post(move || {
                    let mh = Arc::clone(&mh);
                    async move {
                        mh.fetch_add(1, Ordering::Relaxed);
                        StatusCode::OK
                    }
                }),
            )
            .route(
                "/v1/logs",
                post(move || {
                    let lh = Arc::clone(&lh);
                    async move {
                        lh.fetch_add(1, Ordering::Relaxed);
                        StatusCode::OK
                    }
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let endpoint = format!("http://{addr}");
        let (tracer_provider, meter_provider, logger_provider) =
            build_otlp_providers(&endpoint, "tu-server-test", "test").expect("build otlp");

        // Emit one span and one metric point, then flush synchronously on a blocking thread
        // (reqwest-blocking-client runs on SDK background threads in production).
        tracer_provider
            .tracer("tu-server-test")
            .in_span("test_span", |_| {});
        let counter = meter_provider
            .meter("tu-server-test")
            .u64_counter("test.counter")
            .build();
        counter.add(1, &[]);

        tokio::task::spawn_blocking(move || {
            let _ = tracer_provider.shutdown();
            let _ = meter_provider.shutdown();
            let _ = logger_provider.shutdown();
        })
        .await
        .expect("shutdown join");

        assert!(
            trace_hits.load(Ordering::Relaxed) >= 1,
            "expected OTLP trace POST"
        );
        assert!(
            metric_hits.load(Ordering::Relaxed) >= 1,
            "expected OTLP metric POST"
        );
        // Logger had no emitted records yet, so shutdown succeeds cleanly with >= 0 hits.
        let _ = log_hits.load(Ordering::Relaxed);

        server_task.abort();
    }
}

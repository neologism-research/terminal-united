//! HTTP API routes: instant handle claim, Clubhouse BBS, arcade leaderboards, and `/health`.

use std::net::SocketAddr;
use std::time::Instant;

use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use chrono::Utc;
use serde::Deserialize;
use shared::{
    ArcadeGame, BBS_LIST_LIMIT, BbsPostDto, ClaimHandleRequest, ClaimHandleResponse,
    CreateBbsPostRequest, HealthResponse, LeaderboardResponse, MinesweeperPreset, UserProfile,
    sanitize_bbs_post, validate_handle,
};

use crate::AppState;
use crate::store::StoreError;

/// Unified HTTP error type returning `{ "error": "..." }` JSON bodies.
#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    Unauthorized(String),
    Conflict(String),
    TooManyRequests(String),
    Internal(String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, msg) = match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            Self::Unauthorized(m) => (StatusCode::UNAUTHORIZED, m),
            Self::Conflict(m) => (StatusCode::CONFLICT, m),
            Self::TooManyRequests(m) => (StatusCode::TOO_MANY_REQUESTS, m),
            Self::Internal(m) => (StatusCode::INTERNAL_SERVER_ERROR, m),
        };
        (status, Json(serde_json::json!({ "error": msg }))).into_response()
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/api/auth/claim", post(claim_handle))
        .route("/api/bbs", get(list_bbs).post(create_bbs_post))
        .route("/api/arcade/leaderboard", get(arcade_leaderboard))
}

/// `GET /health` — lock-free liveness check; never touches the database on the hot path.
async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        ok: true,
        rooms: state.rooms.room_count(),
        players: state.rooms.total_players(),
        uptime_secs: state.started_at.elapsed().as_secs(),
    })
}

/// `POST /api/auth/claim` — zero-friction first-run handle claim (ADR-015).
async fn claim_handle(
    State(state): State<AppState>,
    headers: HeaderMap,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
    Json(req): Json<ClaimHandleRequest>,
) -> Result<(StatusCode, Json<ClaimHandleResponse>), ApiError> {
    let ip = extract_client_ip(&headers, connect_info.as_ref().map(|e| &e.0));
    if !state.claim_limiter.check(ip, Instant::now()) {
        state.metrics.record_auth_claim("rate_limited");
        return Err(ApiError::TooManyRequests(
            "Too many handle claims from this IP; try again later.".to_owned(),
        ));
    }

    let handle = validate_handle(&req.handle).map_err(|e| {
        state.metrics.record_auth_claim("invalid");
        ApiError::BadRequest(e.to_string())
    })?;

    let now = Utc::now().timestamp();
    let (token, user) = state
        .store
        .claim_handle(&handle, now)
        .await
        .map_err(|err| match err {
            StoreError::HandleTaken(h) => {
                state.metrics.record_auth_claim("conflict");
                ApiError::Conflict(format!("Handle '{h}' is taken."))
            }
            other => {
                state.metrics.record_auth_claim("error");
                ApiError::Internal(other.to_string())
            }
        })?;

    state.metrics.record_auth_claim("ok");

    Ok((
        StatusCode::CREATED,
        Json(ClaimHandleResponse { token, user }),
    ))
}

/// `GET /api/bbs` — list newest 50 Clubhouse BBS posts.
async fn list_bbs(State(state): State<AppState>) -> Result<Json<Vec<BbsPostDto>>, ApiError> {
    let posts = state
        .store
        .list_bbs_posts(BBS_LIST_LIMIT)
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(posts))
}

/// `POST /api/bbs` — create a plain-text Clubhouse BBS post (Bearer token required).
async fn create_bbs_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateBbsPostRequest>,
) -> Result<(StatusCode, Json<BbsPostDto>), ApiError> {
    let user = authenticate_bearer(&state, &headers).await?;

    if !state.bbs_limiter.check(user.id.clone(), Instant::now()) {
        return Err(ApiError::TooManyRequests(
            "Slow down — BBS post rate limit reached.".to_owned(),
        ));
    }

    let (title, body) = sanitize_bbs_post(&req.title, &req.body)
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;

    let post = state
        .store
        .create_bbs_post(&user.id, &title, &body, Utc::now().timestamp())
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    Ok((StatusCode::CREATED, Json(post)))
}

#[derive(Debug, Deserialize)]
struct LeaderboardQuery {
    game: String,
    variant: Option<String>,
}

/// `GET /api/arcade/leaderboard?game=2048|minesweeper&variant=standard|small|medium`
async fn arcade_leaderboard(
    State(state): State<AppState>,
    Query(query): Query<LeaderboardQuery>,
) -> Result<Json<LeaderboardResponse>, ApiError> {
    let game = ArcadeGame::parse(&query.game).ok_or_else(|| {
        ApiError::BadRequest("Invalid game; expected '2048' or 'minesweeper'.".to_owned())
    })?;

    let variant = match game {
        ArcadeGame::Game2048 => "standard".to_owned(),
        ArcadeGame::Minesweeper => {
            let preset = match query.variant.as_deref() {
                Some(v) => MinesweeperPreset::parse(v).ok_or_else(|| {
                    ApiError::BadRequest(
                        "Invalid minesweeper variant; expected 'small' or 'medium'.".to_owned(),
                    )
                })?,
                None => MinesweeperPreset::Small,
            };
            preset.as_str().to_owned()
        }
    };

    let entries = state
        .store
        .top_arcade_scores(game, &variant, 10)
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    Ok(Json(LeaderboardResponse {
        game,
        variant,
        entries,
    }))
}

async fn authenticate_bearer(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<UserProfile, ApiError> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::Unauthorized("Missing Authorization header.".to_owned()))?;

    let token = raw
        .strip_prefix("Bearer ")
        .ok_or_else(|| ApiError::Unauthorized("Expected Bearer token.".to_owned()))?;

    state
        .store
        .authenticate_token(token)
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .ok_or_else(|| ApiError::Unauthorized("Invalid or revoked session token.".to_owned()))
}

pub(crate) fn extract_client_ip(
    headers: &HeaderMap,
    connect_info: Option<&ConnectInfo<SocketAddr>>,
) -> String {
    if let Some(cf_ip) = headers
        .get("cf-connecting-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return cf_ip.to_owned();
    }
    if let Some(forwarded) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return forwarded.to_owned();
    }
    if let Some(ConnectInfo(addr)) = connect_info {
        return addr.ip().to_string();
    }
    "unknown".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn prefers_cf_connecting_ip_over_x_forwarded_for() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "cf-connecting-ip",
            HeaderValue::from_static("198.51.100.42"),
        );
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.1, 10.0.0.1"),
        );

        assert_eq!(extract_client_ip(&headers, None), "198.51.100.42");
    }

    #[test]
    fn falls_back_to_first_x_forwarded_for_then_connect_info() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static(" 203.0.113.7 , 10.0.0.2"),
        );
        assert_eq!(extract_client_ip(&headers, None), "203.0.113.7");

        let empty = HeaderMap::new();
        let addr: SocketAddr = "127.0.0.1:4321".parse().unwrap();
        let info = ConnectInfo(addr);
        assert_eq!(extract_client_ip(&empty, Some(&info)), "127.0.0.1");
        assert_eq!(extract_client_ip(&empty, None), "unknown");
    }
}

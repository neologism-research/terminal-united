//! WebSocket transport handler: binary MessagePack frames, handshake auth, heartbeats, and room routing.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::Extension;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use shared::{
    ChatChannel, ClientMessage, MAX_CONNECTIONS_PER_ACCOUNT, MAX_FRAME_BYTES, PROTOCOL_VERSION,
    RoomId, ServerMessage, UserProfile, decode_msgpack, encode_msgpack,
};
use tokio::sync::mpsc;
use tracing::{Instrument, debug, info_span};

use crate::AppState;
use crate::http::extract_client_ip;
use crate::rooms::{ConnId, RoomCommand};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const PING_INTERVAL: Duration = Duration::from_secs(15);
const IDLE_TIMEOUT: Duration = Duration::from_secs(45);
const CLIENT_SEND_QUEUE: usize = 128;

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    headers: HeaderMap,
    connect_info: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> impl IntoResponse {
    let ip = extract_client_ip(&headers, connect_info.as_ref().map(|e| &e.0));
    if !state.handshake_limiter.check(ip, Instant::now()) {
        state.metrics.record_ws_attempt("rate_limited");
        return (
            StatusCode::TOO_MANY_REQUESTS,
            "Too many WebSocket handshakes; try again shortly.",
        )
            .into_response();
    }

    ws.max_frame_size(MAX_FRAME_BYTES)
        .max_message_size(MAX_FRAME_BYTES)
        .on_upgrade(move |socket| {
            let span = info_span!("ws_session");
            handle_socket(socket, state).instrument(span)
        })
        .into_response()
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut ws_tx, mut ws_rx) = socket.split();

    // 1. Handshake: first frame must be `hello { token, version }`.
    let first_frame = tokio::time::timeout(HANDSHAKE_TIMEOUT, ws_rx.next()).await;
    let first_msg = match first_frame {
        Ok(Some(Ok(msg))) => msg,
        _ => {
            state.metrics.record_ws_attempt("handshake_timeout");
            return;
        }
    };

    let (client_msg, use_text_debug) = match parse_client_frame(first_msg) {
        Ok(parsed) => parsed,
        Err(reason) => {
            state.metrics.record_ws_attempt("unauthorized");
            let _ = send_direct(&mut ws_tx, &ServerMessage::Unauthorized { reason }, false).await;
            return;
        }
    };

    let (token, version) = match client_msg {
        ClientMessage::Hello { token, version } => (token, version),
        _ => {
            state.metrics.record_ws_attempt("unauthorized");
            let _ = send_direct(
                &mut ws_tx,
                &ServerMessage::Unauthorized {
                    reason: "First frame must be 'hello'.".to_owned(),
                },
                use_text_debug,
            )
            .await;
            return;
        }
    };

    if version != PROTOCOL_VERSION {
        state.metrics.record_ws_attempt("version_mismatch");
        let _ = send_direct(
            &mut ws_tx,
            &ServerMessage::Unauthorized {
                reason: format!(
                    "Unsupported protocol version {version}; expected {PROTOCOL_VERSION}."
                ),
            },
            use_text_debug,
        )
        .await;
        return;
    }

    let user: UserProfile = match state.store.authenticate_token(&token).await {
        Ok(Some(u)) => u,
        Ok(None) => {
            state.metrics.record_ws_attempt("unauthorized");
            let _ = send_direct(
                &mut ws_tx,
                &ServerMessage::Unauthorized {
                    reason: "Invalid or expired session token.".to_owned(),
                },
                use_text_debug,
            )
            .await;
            return;
        }
        Err(_) => {
            state.metrics.record_ws_attempt("error");
            let _ = send_direct(
                &mut ws_tx,
                &ServerMessage::Unauthorized {
                    reason: "Authentication temporarily unavailable.".to_owned(),
                },
                use_text_debug,
            )
            .await;
            return;
        }
    };

    // Enforce max concurrent connections per account.
    if !state.acquire_account_slot(&user.id, MAX_CONNECTIONS_PER_ACCOUNT) {
        state.metrics.record_ws_attempt("cap_exceeded");
        let _ = send_direct(
            &mut ws_tx,
            &ServerMessage::Unauthorized {
                reason: "Maximum concurrent connections for this account reached.".to_owned(),
            },
            use_text_debug,
        )
        .await;
        return;
    }

    state.metrics.ws_connection_opened();
    let _account_guard = AccountSlotGuard {
        state: state.clone(),
        user_id: user.id.clone(),
    };

    if send_direct(
        &mut ws_tx,
        &ServerMessage::HelloOk { you: user.clone() },
        use_text_debug,
    )
    .await
    .is_err()
    {
        return;
    }

    let conn_id: ConnId = state.next_conn_id.fetch_add(1, Ordering::Relaxed);
    let (out_tx, mut out_rx) = mpsc::channel::<ServerMessage>(CLIENT_SEND_QUEUE);

    // Outbound writer task with 15s WS ping heartbeat.
    let writer_shutdown = state.shutdown.clone();
    let writer_task = tokio::spawn(async move {
        let mut ping_ticker = tokio::time::interval(PING_INTERVAL);
        ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ping_ticker.tick().await; // consume immediate tick

        loop {
            tokio::select! {
                _ = writer_shutdown.cancelled() => {
                    let _ = ws_tx.send(Message::Close(None)).await;
                    break;
                }
                _ = ping_ticker.tick() => {
                    if ws_tx.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break;
                    }
                }
                maybe_msg = out_rx.recv() => {
                    let Some(msg) = maybe_msg else {
                        break;
                    };
                    if send_direct(&mut ws_tx, &msg, use_text_debug).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    // Inbound loop.
    let mut current_room: Option<RoomId> = None;
    let mut last_traffic = Instant::now();
    let mut idle_check = tokio::time::interval(Duration::from_secs(5));
    idle_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = state.shutdown.cancelled() => break,
            _ = idle_check.tick() => {
                if last_traffic.elapsed() >= IDLE_TIMEOUT {
                    debug!(conn_id, "dropping idle websocket connection");
                    break;
                }
            }
            maybe_frame = ws_rx.next() => {
                let Some(Ok(frame)) = maybe_frame else {
                    break;
                };
                last_traffic = Instant::now();

                match frame {
                    Message::Pong(_) | Message::Ping(_) => continue,
                    Message::Close(_) => break,
                    other => {
                        let Ok((msg, _)) = parse_client_frame(other) else {
                            let _ = out_tx.try_send(ServerMessage::Error {
                                code: "bad_frame".to_owned(),
                                message: "Malformed or oversized frame.".to_owned(),
                            });
                            continue;
                        };
                        route_client_message(
                            &state,
                            conn_id,
                            &user,
                            &mut current_room,
                            &out_tx,
                            msg,
                        )
                        .await;
                    }
                }
            }
        }
    }

    if let Some(room_id) = current_room
        && let Some(room) = state.rooms.get(room_id)
    {
        let _ = room.send(RoomCommand::Leave { conn_id }).await;
    }

    drop(out_tx);
    let _ = writer_task.await;
}

async fn route_client_message(
    state: &AppState,
    conn_id: ConnId,
    user: &UserProfile,
    current_room: &mut Option<RoomId>,
    out_tx: &mpsc::Sender<ServerMessage>,
    msg: ClientMessage,
) {
    match msg {
        ClientMessage::Hello { .. } => {
            let _ = out_tx.try_send(ServerMessage::Error {
                code: "already_authenticated".to_owned(),
                message: "Already authenticated.".to_owned(),
            });
        }
        ClientMessage::Join { room, spawn } => {
            if let Some(prev) = *current_room
                && prev != room
                && let Some(prev_handle) = state.rooms.get(prev)
            {
                let _ = prev_handle.send(RoomCommand::Leave { conn_id }).await;
            }
            if let Some(target) = state.rooms.get(room) {
                *current_room = Some(room);
                let _ = target
                    .send(RoomCommand::Join {
                        conn_id,
                        user: user.clone(),
                        spawn,
                        tx: out_tx.clone(),
                    })
                    .await;
            }
        }
        ClientMessage::Move { seq, dir } => {
            if let Some(room_id) = *current_room
                && let Some(room) = state.rooms.get(room_id)
            {
                let _ = room.send(RoomCommand::Move { conn_id, seq, dir }).await;
            }
        }
        ClientMessage::Chat { channel, text } => {
            if let Some(room_id) = *current_room
                && let Some(room) = state.rooms.get(room_id)
            {
                let channel_label = match channel {
                    ChatChannel::Room => "room",
                    ChatChannel::Proximity => "proximity",
                };
                state.metrics.record_chat(room_id.as_str(), channel_label);
                let _ = room
                    .send(RoomCommand::Chat {
                        conn_id,
                        channel,
                        text,
                    })
                    .await;
            }
        }
        ClientMessage::Activity { state: activity } => {
            if let Some(room_id) = *current_room
                && let Some(room) = state.rooms.get(room_id)
            {
                let _ = room
                    .send(RoomCommand::Activity {
                        conn_id,
                        state: activity,
                    })
                    .await;
            }
        }
        ClientMessage::Interact => {
            if let Some(room_id) = *current_room
                && let Some(room) = state.rooms.get(room_id)
            {
                let _ = room.send(RoomCommand::Interact { conn_id }).await;
            }
        }
        ClientMessage::CasinoBet { amount } => {
            if let Some(casino) = state.rooms.get(RoomId::Casino) {
                state.metrics.record_casino_round("blackjack");
                let _ = casino
                    .send(RoomCommand::CasinoBet {
                        user_id: user.id.clone(),
                        amount,
                        tx: out_tx.clone(),
                    })
                    .await;
            }
        }
        ClientMessage::CasinoHit => {
            if let Some(casino) = state.rooms.get(RoomId::Casino) {
                let _ = casino
                    .send(RoomCommand::CasinoHit {
                        user_id: user.id.clone(),
                        tx: out_tx.clone(),
                    })
                    .await;
            }
        }
        ClientMessage::CasinoStand => {
            if let Some(casino) = state.rooms.get(RoomId::Casino) {
                let _ = casino
                    .send(RoomCommand::CasinoStand {
                        user_id: user.id.clone(),
                        tx: out_tx.clone(),
                    })
                    .await;
            }
        }
        ClientMessage::CasinoTopUp => {
            if let Some(casino) = state.rooms.get(RoomId::Casino) {
                let _ = casino
                    .send(RoomCommand::CasinoTopUp {
                        user_id: user.id.clone(),
                        tx: out_tx.clone(),
                    })
                    .await;
            }
        }
        ClientMessage::ArcadeStart { game, preset } => {
            if let Some(arcade) = state.rooms.get(RoomId::Arcade) {
                state.metrics.record_arcade_start(game.as_str());
                let _ = arcade
                    .send(RoomCommand::ArcadeStart {
                        user_id: user.id.clone(),
                        game,
                        preset,
                        tx: out_tx.clone(),
                    })
                    .await;
            }
        }
        ClientMessage::ArcadeAction { game, action } => {
            if let Some(arcade) = state.rooms.get(RoomId::Arcade) {
                let _ = arcade
                    .send(RoomCommand::ArcadeAction {
                        user_id: user.id.clone(),
                        game,
                        action,
                        tx: out_tx.clone(),
                    })
                    .await;
            }
        }
        ClientMessage::Ping { t } => {
            let _ = out_tx.try_send(ServerMessage::Pong { t });
        }
    }
}

fn parse_client_frame(frame: Message) -> Result<(ClientMessage, bool), String> {
    match frame {
        Message::Binary(bytes) => {
            let msg = decode_msgpack::<ClientMessage>(&bytes).map_err(|e| e.to_string())?;
            Ok((msg, false))
        }
        Message::Text(text) => {
            if text.len() > MAX_FRAME_BYTES {
                return Err("frame exceeds maximum size".to_owned());
            }
            let msg = serde_json::from_str::<ClientMessage>(&text).map_err(|e| e.to_string())?;
            Ok((msg, true))
        }
        _ => Err("expected binary msgpack or debug JSON text frame".to_owned()),
    }
}

async fn send_direct(
    ws_tx: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    msg: &ServerMessage,
    use_text_debug: bool,
) -> Result<(), ()> {
    let frame = if use_text_debug {
        let json = serde_json::to_string(msg).map_err(|_| ())?;
        Message::Text(json.into())
    } else {
        let bytes = encode_msgpack(msg).map_err(|_| ())?;
        Message::Binary(bytes.into())
    };
    ws_tx.send(frame).await.map_err(|_| ())
}

struct AccountSlotGuard {
    state: AppState,
    user_id: String,
}

impl Drop for AccountSlotGuard {
    fn drop(&mut self) {
        self.state.release_account_slot(&self.user_id);
        self.state.metrics.ws_connection_closed();
    }
}

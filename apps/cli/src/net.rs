//! WebSocket client task with exponential backoff + jitter reconnect (`0.5s -> 30s`).

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use shared::{
    ClientMessage, PROTOCOL_VERSION, RoomId, ServerMessage, decode_msgpack, encode_msgpack,
};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMsg;
use tokio_util::sync::CancellationToken;

/// Events emitted from the WebSocket task to the TUI main loop.
#[derive(Debug, Clone)]
pub enum NetEvent {
    Connected,
    Disconnected { reason: String, retry_ms: u64 },
    AuthFailed(String),
    Message(ServerMessage),
}

/// Commands sent from the TUI main loop to the WebSocket task.
#[derive(Debug, Clone)]
pub enum NetCommand {
    Send(ClientMessage),
    /// Update the target room so automatic reconnects re-join the user's current room.
    SetRoom(RoomId),
}

/// Spawn the reconnecting WebSocket loop for `(ws_url, token)`.
pub fn spawn_ws_client(
    ws_url: String,
    token: String,
    initial_room: RoomId,
    cmd_rx: mpsc::Receiver<NetCommand>,
    event_tx: mpsc::Sender<NetEvent>,
    shutdown: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        run_ws_loop(ws_url, token, initial_room, cmd_rx, event_tx, shutdown).await;
    })
}

async fn run_ws_loop(
    ws_url: String,
    token: String,
    mut current_room: RoomId,
    mut cmd_rx: mpsc::Receiver<NetCommand>,
    event_tx: mpsc::Sender<NetEvent>,
    shutdown: CancellationToken,
) {
    let mut attempt: u32 = 0;

    loop {
        if shutdown.is_cancelled() {
            break;
        }

        match connect_and_run(
            &ws_url,
            &token,
            &mut current_room,
            &mut cmd_rx,
            &event_tx,
            &shutdown,
        )
        .await
        {
            RunOutcome::Shutdown => break,
            RunOutcome::AuthFailed(reason) => {
                let _ = event_tx.send(NetEvent::AuthFailed(reason)).await;
                break;
            }
            RunOutcome::Disconnected(reason, had_connected) => {
                if had_connected {
                    attempt = 0;
                }
                let delay = compute_backoff_ms(attempt);
                attempt = attempt.saturating_add(1);
                let _ = event_tx
                    .send(NetEvent::Disconnected {
                        reason,
                        retry_ms: delay,
                    })
                    .await;

                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_millis(delay)) => {}
                }
            }
        }
    }
}

enum RunOutcome {
    Shutdown,
    AuthFailed(String),
    Disconnected(String, bool),
}

async fn connect_and_run(
    ws_url: &str,
    token: &str,
    current_room: &mut RoomId,
    cmd_rx: &mut mpsc::Receiver<NetCommand>,
    event_tx: &mpsc::Sender<NetEvent>,
    shutdown: &CancellationToken,
) -> RunOutcome {
    let (mut ws, _) = match connect_async(ws_url).await {
        Ok(pair) => pair,
        Err(err) => return RunOutcome::Disconnected(err.to_string(), false),
    };

    // 1. Send Hello
    let hello = ClientMessage::Hello {
        token: token.to_owned(),
        version: PROTOCOL_VERSION,
    };
    let Ok(bytes) = encode_msgpack(&hello) else {
        return RunOutcome::Disconnected("encode failed".to_owned(), false);
    };
    if ws.send(WsMsg::Binary(bytes.into())).await.is_err() {
        return RunOutcome::Disconnected("handshake send failed".to_owned(), false);
    }

    // 2. Wait for HelloOk / Unauthorized
    match ws.next().await {
        Some(Ok(WsMsg::Binary(buf))) => match decode_msgpack::<ServerMessage>(&buf) {
            Ok(msg @ ServerMessage::HelloOk { .. }) => {
                let _ = event_tx.send(NetEvent::Connected).await;
                let _ = event_tx.send(NetEvent::Message(msg)).await;
            }
            Ok(ServerMessage::Unauthorized { reason }) => {
                return RunOutcome::AuthFailed(reason);
            }
            Ok(other) => {
                return RunOutcome::Disconnected(format!("unexpected handshake: {other:?}"), false);
            }
            Err(e) => return RunOutcome::Disconnected(e.to_string(), false),
        },
        _ => {
            return RunOutcome::Disconnected(
                "connection closed during handshake".to_owned(),
                false,
            );
        }
    }

    // 3. Join active room immediately
    let join = ClientMessage::Join {
        room: *current_room,
        spawn: None,
    };
    if let Ok(bytes) = encode_msgpack(&join)
        && ws.send(WsMsg::Binary(bytes.into())).await.is_err()
    {
        return RunOutcome::Disconnected("join send failed".to_owned(), true);
    }

    // 4. Steady-state duplex pump
    let (mut ws_tx, mut ws_rx) = ws.split();
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => {
                let _ = ws_tx.send(WsMsg::Close(None)).await;
                return RunOutcome::Shutdown;
            }
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    return RunOutcome::Shutdown;
                };
                match cmd {
                    NetCommand::SetRoom(room) => {
                        *current_room = room;
                    }
                    NetCommand::Send(msg) => {
                        if let ClientMessage::Join { room, .. } = &msg {
                            *current_room = *room;
                        }
                        if let Ok(bytes) = encode_msgpack(&msg)
                            && ws_tx.send(WsMsg::Binary(bytes.into())).await.is_err()
                        {
                            return RunOutcome::Disconnected("write failed".to_owned(), true);
                        }
                    }
                }
            }
            maybe_frame = ws_rx.next() => {
                let Some(frame_res) = maybe_frame else {
                    return RunOutcome::Disconnected("server closed connection".to_owned(), true);
                };
                let Ok(frame) = frame_res else {
                    return RunOutcome::Disconnected("connection reset".to_owned(), true);
                };
                match frame {
                    WsMsg::Binary(buf) => {
                        if let Ok(msg) = decode_msgpack::<ServerMessage>(&buf) {
                            let _ = event_tx.send(NetEvent::Message(msg)).await;
                        }
                    }
                    WsMsg::Ping(p) => {
                        let _ = ws_tx.send(WsMsg::Pong(p)).await;
                    }
                    WsMsg::Close(_) => {
                        return RunOutcome::Disconnected("server restarting".to_owned(), true);
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Exponential backoff with jitter (`500 ms -> 30_000 ms`, capped).
pub fn compute_backoff_ms(attempt: u32) -> u64 {
    let shift = attempt.min(6);
    let base = 500u64.saturating_mul(1u64 << shift).min(30_000);
    let jitter_max = (base / 4).max(1);
    let jitter = rand::thread_rng().gen_range(0..=jitter_max);
    base.saturating_add(jitter).min(30_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps_at_thirty_seconds() {
        let d0 = compute_backoff_ms(0);
        assert!((500..=625).contains(&d0));
        let d10 = compute_backoff_ms(10);
        assert_eq!(d10, 30_000);
    }
}

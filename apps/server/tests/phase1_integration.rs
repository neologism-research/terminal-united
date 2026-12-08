#![allow(clippy::expect_used, clippy::unwrap_used)]

//! End-to-end Phase 1 integration tests for `tu-server` (HTTP + WebSocket + PostgreSQL).

use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use shared::{
    Activity, ArcadeAction, ArcadeGame, ArcadeRunStatus, ArcadeSnapshot, BbsPostDto,
    BlackjackStatus, ChatChannel, ClaimHandleRequest, ClaimHandleResponse, ClientMessage,
    CreateBbsPostRequest, DEFAULT_WALLET_BALANCE, Dir, HealthResponse, LeaderboardResponse,
    MineCellView, MinesweeperPreset, PROTOCOL_VERSION, RoomId, ServerMessage, decode_msgpack,
    encode_msgpack,
};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMsg;
use tokio_util::sync::CancellationToken;
use tu_server::store::Store;
use tu_server::{AppState, DEFAULT_DATABASE_URL, ServerConfig, serve_with_listener};
use uuid::Uuid;

const RECV_TIMEOUT: Duration = Duration::from_secs(5);

fn test_database_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_DATABASE_URL.to_owned())
}

struct TestServer {
    addr: SocketAddr,
    database_url: String,
    schema: String,
    shutdown: CancellationToken,
    handle: JoinHandle<anyhow::Result<()>>,
}

impl TestServer {
    async fn start() -> Self {
        let schema = format!("tu_it_{}", Uuid::new_v4().simple());
        Self::start_with_schema(schema).await
    }

    async fn start_with_schema(schema: String) -> Self {
        let database_url = test_database_url();
        let config = ServerConfig {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
            database_url: database_url.clone(),
            db_schema: Some(schema.clone()),
            max_claims_per_hour: 100,
            max_handshakes_per_min: 100,
        };
        let shutdown = CancellationToken::new();
        let state = AppState::init(&config, shutdown.clone())
            .await
            .expect("init state (ensure Postgres is running via `docker compose up -d postgres`)");
        let listener = TcpListener::bind(config.bind_addr)
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let handle = tokio::spawn(serve_with_listener(listener, state));

        Self {
            addr,
            database_url,
            schema,
            shutdown,
            handle,
        }
    }

    fn http_url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    fn ws_url(&self) -> String {
        format!("ws://{}/ws", self.addr)
    }

    async fn stop_keep_schema(self) -> String {
        self.shutdown.cancel();
        self.handle
            .await
            .expect("server task panicked")
            .expect("server exited cleanly");
        self.schema
    }

    async fn stop(self) {
        let database_url = self.database_url.clone();
        let schema = self.stop_keep_schema().await;
        Store::drop_schema(&database_url, &schema)
            .await
            .expect("drop test schema");
    }
}

struct WsClient {
    ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
}

impl WsClient {
    async fn connect(url: &str) -> Self {
        let (ws, _) = connect_async(url).await.expect("ws connect");
        Self { ws }
    }

    async fn send(&mut self, msg: &ClientMessage) {
        let bytes = encode_msgpack(msg).expect("encode msgpack");
        self.ws
            .send(WsMsg::Binary(bytes.into()))
            .await
            .expect("send");
    }

    async fn recv(&mut self) -> ServerMessage {
        loop {
            let next = timeout(RECV_TIMEOUT, self.ws.next())
                .await
                .expect("timed out waiting for server frame")
                .expect("ws stream ended")
                .expect("ws read ok");
            match next {
                WsMsg::Binary(bytes) => {
                    return decode_msgpack(&bytes).expect("decode server msgpack");
                }
                WsMsg::Ping(p) => {
                    self.ws.send(WsMsg::Pong(p)).await.expect("pong");
                }
                WsMsg::Pong(_) => continue,
                other => panic!("unexpected ws frame: {other:?}"),
            }
        }
    }

    async fn recv_until<F>(&mut self, mut pred: F) -> ServerMessage
    where
        F: FnMut(&ServerMessage) -> bool,
    {
        for _ in 0..32 {
            let msg = self.recv().await;
            if pred(&msg) {
                return msg;
            }
        }
        panic!("did not receive expected message within 32 frames");
    }

    async fn auth_and_join(url: &str, token: &str, room: RoomId) -> (Self, ServerMessage) {
        let mut client = Self::connect(url).await;
        client
            .send(&ClientMessage::Hello {
                token: token.to_owned(),
                version: PROTOCOL_VERSION,
            })
            .await;
        let hello = client.recv().await;
        assert!(
            matches!(hello, ServerMessage::HelloOk { .. }),
            "got {hello:?}"
        );

        client
            .send(&ClientMessage::Join { room, spawn: None })
            .await;
        let welcome = client
            .recv_until(|m| matches!(m, ServerMessage::Welcome { .. }))
            .await;
        (client, welcome)
    }
}

async fn claim_handle(server: &TestServer, handle: &str) -> ClaimHandleResponse {
    let http = reqwest::Client::new();
    let res = http
        .post(server.http_url("/api/auth/claim"))
        .json(&ClaimHandleRequest {
            handle: handle.to_owned(),
        })
        .send()
        .await
        .expect("claim request");
    assert_eq!(res.status(), reqwest::StatusCode::CREATED);
    res.json().await.expect("claim json")
}

#[tokio::test]
async fn claim_handle_auth_and_health_endpoint() {
    let server = TestServer::start().await;
    let http = reqwest::Client::new();

    // Claim a valid handle
    let kenny = claim_handle(&server, "kenny").await;
    assert_eq!(kenny.user.handle, "kenny");
    assert_eq!(kenny.user.balance, DEFAULT_WALLET_BALANCE);

    // Duplicate handle rejected with 409 Conflict
    let dup = http
        .post(server.http_url("/api/auth/claim"))
        .json(&ClaimHandleRequest {
            handle: "kenny".to_owned(),
        })
        .send()
        .await
        .expect("dup req");
    assert_eq!(dup.status(), reqwest::StatusCode::CONFLICT);

    // Invalid WebSocket token gets Unauthorized
    let mut bad_ws = WsClient::connect(&server.ws_url()).await;
    bad_ws
        .send(&ClientMessage::Hello {
            token: "bogus".to_owned(),
            version: PROTOCOL_VERSION,
        })
        .await;
    let reply = bad_ws.recv().await;
    assert!(matches!(reply, ServerMessage::Unauthorized { .. }));

    // Connect kenny to Plaza and verify /health reflects 1 online player and 4 rooms
    let (_ws, _welcome) =
        WsClient::auth_and_join(&server.ws_url(), &kenny.token, RoomId::Plaza).await;
    let health: HealthResponse = http
        .get(server.http_url("/health"))
        .send()
        .await
        .expect("health")
        .json()
        .await
        .expect("health json");
    assert!(health.ok);
    assert_eq!(health.rooms, 4);
    assert_eq!(health.players, 1);

    server.stop().await;
}

#[tokio::test]
async fn two_clients_walk_collide_and_exchange_room_and_proximity_chat() {
    let server = TestServer::start().await;
    let a = claim_handle(&server, "alice").await;
    let b = claim_handle(&server, "bob").await;

    let (mut ws_a, _) = WsClient::auth_and_join(&server.ws_url(), &a.token, RoomId::Plaza).await;
    let (mut ws_b, _) = WsClient::auth_and_join(&server.ws_url(), &b.token, RoomId::Plaza).await;

    // Alice sees Bob join
    let joined = ws_a
        .recv_until(
            |m| matches!(m, ServerMessage::PlayerJoined { player } if player.handle == "bob"),
        )
        .await;
    assert!(matches!(joined, ServerMessage::PlayerJoined { .. }));

    // Alice moves Right (spawn default is (32, 8) -> (33, 8))
    ws_a.send(&ClientMessage::Move {
        seq: 1,
        dir: Dir::Right,
    })
    .await;
    let moved_b = ws_b
        .recv_until(
            |m| matches!(m, ServerMessage::Moved { id, x: 33, y: 8, .. } if id == &a.user.id),
        )
        .await;
    assert!(matches!(moved_b, ServerMessage::Moved { .. }));

    // Proximity chat while adjacent (distance 1 <= 6): Bob receives it
    ws_a.send(&ClientMessage::Chat {
        channel: ChatChannel::Proximity,
        text: "whisper near fountain".to_owned(),
    })
    .await;
    let prox = ws_b
        .recv_until(|m| matches!(m, ServerMessage::Chat { message } if message.channel == ChatChannel::Proximity))
        .await;
    assert!(matches!(
        prox,
        ServerMessage::Chat { message } if message.text == "whisper near fountain"
    ));

    // Move Bob 8 tiles left so distance > 6 (32 -> 24, Alice is at 33 -> dx = 9)
    for seq in 1..=8 {
        ws_b.send(&ClientMessage::Move {
            seq,
            dir: Dir::Left,
        })
        .await;
        let _ = ws_b
            .recv_until(|m| matches!(m, ServerMessage::Moved { id, .. } if id == &b.user.id))
            .await;
    }

    // Alice sends proximity chat (Bob is out of range) followed by room chat (Bob MUST get room chat, NOT proximity)
    ws_a.send(&ClientMessage::Chat {
        channel: ChatChannel::Proximity,
        text: "secret out of range".to_owned(),
    })
    .await;
    ws_a.send(&ClientMessage::Chat {
        channel: ChatChannel::Room,
        text: "hello whole room".to_owned(),
    })
    .await;

    let next_chat = ws_b
        .recv_until(|m| matches!(m, ServerMessage::Chat { .. }))
        .await;
    match next_chat {
        ServerMessage::Chat { message } => {
            assert_eq!(message.channel, ChatChannel::Room);
            assert_eq!(message.text, "hello whole room");
        }
        other => panic!("expected room chat, got {other:?}"),
    }

    server.stop().await;
}

#[tokio::test]
async fn presence_activity_broadcasts_and_portal_transitions_rooms() {
    let server = TestServer::start().await;
    let a = claim_handle(&server, "kenny").await;
    let b = claim_handle(&server, "ada").await;

    let (mut ws_a, _) = WsClient::auth_and_join(&server.ws_url(), &a.token, RoomId::Plaza).await;
    let (mut ws_b, _) = WsClient::auth_and_join(&server.ws_url(), &b.token, RoomId::Plaza).await;
    let _ = ws_a
        .recv_until(|m| matches!(m, ServerMessage::PlayerJoined { .. }))
        .await;

    // Presence update propagates to other clients in the room
    ws_a.send(&ClientMessage::Activity {
        state: Activity::Blocked,
    })
    .await;
    let act = ws_b
        .recv_until(|m| {
            matches!(
                m,
                ServerMessage::Activity {
                    state: Activity::Blocked,
                    ..
                }
            )
        })
        .await;
    assert!(matches!(
        act,
        ServerMessage::Activity { id, state: Activity::Blocked } if id == a.user.id
    ));

    // Switch Alice to Casino directly via Join (as triggered by Transition)
    ws_a.send(&ClientMessage::Join {
        room: RoomId::Casino,
        spawn: Some("entrance".to_owned()),
    })
    .await;
    let welcome = ws_a
        .recv_until(|m| {
            matches!(
                m,
                ServerMessage::Welcome {
                    room: RoomId::Casino,
                    ..
                }
            )
        })
        .await;
    assert!(matches!(
        welcome,
        ServerMessage::Welcome {
            room: RoomId::Casino,
            ..
        }
    ));

    // Bob in Plaza receives PlayerLeft for Alice
    let left = ws_b
        .recv_until(|m| matches!(m, ServerMessage::PlayerLeft { id } if id == &a.user.id))
        .await;
    assert!(matches!(left, ServerMessage::PlayerLeft { .. }));

    server.stop().await;
}

#[tokio::test]
async fn casino_blackjack_and_arcade_games_work_end_to_end() {
    let server = TestServer::start().await;
    let player = claim_handle(&server, "gambler").await;
    let (mut ws, _) =
        WsClient::auth_and_join(&server.ws_url(), &player.token, RoomId::Casino).await;

    // Bet exceeding balance is rejected
    ws.send(&ClientMessage::CasinoBet { amount: 600 }).await;
    let err = ws
        .recv_until(|m| matches!(m, ServerMessage::Error { .. }))
        .await;
    assert!(matches!(err, ServerMessage::Error { code, .. } if code == "invalid_bet"));

    // Place a valid 50 cr bet and stand if still active
    ws.send(&ClientMessage::CasinoBet { amount: 50 }).await;
    let state = ws
        .recv_until(|m| matches!(m, ServerMessage::CasinoState { .. }))
        .await;
    let ServerMessage::CasinoState { state: bj } = state else {
        panic!("expected casino state");
    };
    assert_eq!(bj.bet, 50);
    if bj.status == BlackjackStatus::PlayerTurn {
        ws.send(&ClientMessage::CasinoStand).await;
        let settled = ws
            .recv_until(|m| matches!(m, ServerMessage::CasinoState { .. }))
            .await;
        let ServerMessage::CasinoState { state: final_bj } = settled else {
            panic!("expected final casino state");
        };
        assert_ne!(final_bj.status, BlackjackStatus::PlayerTurn);
        assert!(final_bj.balance >= 450);
    }

    // Start 2048 and slide left
    ws.send(&ClientMessage::ArcadeStart {
        game: ArcadeGame::Game2048,
        preset: None,
    })
    .await;
    let a2048 = ws
        .recv_until(|m| matches!(m, ServerMessage::ArcadeState { .. }))
        .await;
    assert!(matches!(
        a2048,
        ServerMessage::ArcadeState { state } if matches!(*state, ArcadeSnapshot::Game2048 { .. })
    ));

    ws.send(&ClientMessage::ArcadeAction {
        game: ArcadeGame::Game2048,
        action: ArcadeAction::Slide { dir: Dir::Left },
    })
    .await;
    let _ = ws
        .recv_until(|m| matches!(m, ServerMessage::ArcadeState { .. }))
        .await;

    // Start Minesweeper small and reveal (4, 4) — first click must be safe & fog-of-war enforced
    ws.send(&ClientMessage::ArcadeStart {
        game: ArcadeGame::Minesweeper,
        preset: Some(MinesweeperPreset::Small),
    })
    .await;
    let _ = ws
        .recv_until(|m| matches!(m, ServerMessage::ArcadeState { .. }))
        .await;

    ws.send(&ClientMessage::ArcadeAction {
        game: ArcadeGame::Minesweeper,
        action: ArcadeAction::Reveal { x: 4, y: 4 },
    })
    .await;
    let ms = ws
        .recv_until(|m| matches!(m, ServerMessage::ArcadeState { .. }))
        .await;
    let ServerMessage::ArcadeState { state: ms_snap } = ms else {
        panic!("expected minesweeper state");
    };
    let ArcadeSnapshot::Minesweeper {
        status,
        cells,
        moves,
        ..
    } = *ms_snap
    else {
        panic!("expected minesweeper variant");
    };
    assert_eq!(status, ArcadeRunStatus::Playing);
    assert_eq!(moves, 1);
    assert!(!cells.iter().any(|c| matches!(c, MineCellView::Mine)));

    // Leaderboard endpoint returns 200 JSON
    let http = reqwest::Client::new();
    let lb: LeaderboardResponse = http
        .get(server.http_url("/api/arcade/leaderboard?game=2048"))
        .send()
        .await
        .expect("lb")
        .json()
        .await
        .expect("lb json");
    assert_eq!(lb.game, ArcadeGame::Game2048);

    server.stop().await;
}

#[tokio::test]
async fn bbs_and_plaza_chat_survive_server_restart() {
    let server = TestServer::start().await;
    let http = reqwest::Client::new();
    let user = claim_handle(&server, "mira").await;

    // Post to Clubhouse BBS
    let res = http
        .post(server.http_url("/api/bbs"))
        .bearer_auth(&user.token)
        .json(&CreateBbsPostRequest {
            title: "Welcome to v2".to_owned(),
            body: "The plaza is open.".to_owned(),
        })
        .send()
        .await
        .expect("bbs post");
    assert_eq!(res.status(), reqwest::StatusCode::CREATED);

    // Send a persistent room chat line in Plaza
    let (mut ws, _) = WsClient::auth_and_join(&server.ws_url(), &user.token, RoomId::Plaza).await;
    ws.send(&ClientMessage::Chat {
        channel: ChatChannel::Room,
        text: "persisted across restart".to_owned(),
    })
    .await;
    let _ = ws
        .recv_until(|m| matches!(m, ServerMessage::Chat { .. }))
        .await;
    drop(ws);

    // Restart server against the exact same PostgreSQL schema
    let schema = server.stop_keep_schema().await;
    let restarted = TestServer::start_with_schema(schema).await;

    // Rejoin Plaza with the same saved token and verify chat_tail survived
    let (_ws2, welcome) =
        WsClient::auth_and_join(&restarted.ws_url(), &user.token, RoomId::Plaza).await;
    let ServerMessage::Welcome { chat_tail, .. } = welcome else {
        panic!("expected welcome");
    };
    assert!(
        chat_tail
            .iter()
            .any(|m| m.text == "persisted across restart"),
        "plaza chat tail should survive server restart: {chat_tail:?}"
    );

    // Verify BBS post survived restart
    let posts: Vec<BbsPostDto> = http
        .get(restarted.http_url("/api/bbs"))
        .send()
        .await
        .expect("get bbs")
        .json()
        .await
        .expect("bbs json");
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].title, "Welcome to v2");
    assert_eq!(posts[0].author, "mira");

    restarted.stop().await;
}

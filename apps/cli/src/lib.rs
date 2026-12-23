//! Terminal United CLI & TUI library (`tu`, `tu world`, `tu hook`).

pub mod app;
pub mod hook;
pub mod net;
pub mod osc;
pub mod presence_ipc;
pub mod session;
pub mod terminal;
pub mod ui;

use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{Event, EventStream};
use futures_util::StreamExt;
use shared::{
    Activity, ArcadeGame, BbsPostDto, ClaimHandleResponse, LeaderboardResponse, MinesweeperPreset,
    RoomId,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::app::{App, AppEffect, FocusMode};
use crate::net::{NetCommand, NetEvent, spawn_ws_client};
use crate::osc::emit_osc_7501;
use crate::presence_ipc::{PresenceIpcHandle, default_socket_path};
use crate::session::{
    ApiClient, StoredSession, default_session_path, http_to_ws_url, load_session, save_session,
};
use crate::terminal::TerminalGuard;

/// Configuration for running the interactive `tu` TUI client.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub server_url: String,
    pub session_path: PathBuf,
    pub socket_path: PathBuf,
    pub prefer_world_layout: bool,
    pub no_color: bool,
}

impl ClientConfig {
    pub fn from_env(server_url: String, prefer_world_layout: bool) -> Self {
        let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        Self {
            server_url,
            session_path: default_session_path(),
            socket_path: default_socket_path(),
            prefer_world_layout,
            no_color,
        }
    }
}

enum AsyncResult {
    Claimed(Result<ClaimHandleResponse, String>),
    BbsLoaded(Result<Vec<BbsPostDto>, String>),
    BbsCreated(Result<BbsPostDto, String>),
    LeaderboardLoaded(Result<LeaderboardResponse, String>),
}

/// Run the interactive TUI event loop until the user quits.
pub async fn run_tui(config: ClientConfig) -> anyhow::Result<()> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let api = ApiClient::new(&config.server_url);
    let existing = load_session(&config.session_path, &config.server_url);
    let mut app = App::new(
        existing.is_none(),
        config.prefer_world_layout,
        config.no_color,
    );

    let shutdown = CancellationToken::new();

    // Start local Unix presence listener so `tu hook` can report agent state immediately.
    let (presence_tx, mut presence_rx) = mpsc::channel::<Activity>(32);
    let presence_handle =
        PresenceIpcHandle::spawn(config.socket_path.clone(), presence_tx, shutdown.clone()).ok();

    let (net_event_tx, mut net_event_rx) = mpsc::channel::<NetEvent>(128);
    let (async_tx, mut async_rx) = mpsc::channel::<AsyncResult>(32);

    let mut ws_cmd_tx: Option<mpsc::Sender<NetCommand>> = None;
    let mut ws_task: Option<tokio::task::JoinHandle<()>> = None;
    let mut active_token: Option<String> = None;

    if let Some(sess) = existing {
        active_token = Some(sess.token.clone());
        let (cmd_tx, cmd_rx) = mpsc::channel::<NetCommand>(128);
        let handle = spawn_ws_client(
            http_to_ws_url(&config.server_url),
            sess.token,
            RoomId::Plaza,
            cmd_rx,
            net_event_tx.clone(),
            shutdown.clone(),
        );
        ws_cmd_tx = Some(cmd_tx);
        ws_task = Some(handle);
    }

    let mut term = TerminalGuard::enter()?;
    let mut events = EventStream::new();
    let mut tick_interval = tokio::time::interval(Duration::from_millis(250));
    tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut should_quit = false;

    while !should_quit {
        term.terminal_mut().draw(|frame| ui::render(frame, &app))?;

        let mut effects: Vec<AppEffect> = Vec::new();

        tokio::select! {
            _ = tick_interval.tick() => {
                app.tick(Instant::now());
            }
            maybe_evt = events.next() => {
                match maybe_evt {
                    Some(Ok(Event::Key(key))) => {
                        effects = app.handle_key(key, Instant::now());
                    }
                    Some(Ok(Event::Resize(_, _))) => {}
                    Some(Err(_)) | None => {
                        should_quit = true;
                    }
                    _ => {}
                }
            }
            maybe_act = presence_rx.recv() => {
                if let Some(act) = maybe_act {
                    effects = app.on_local_activity(act);
                }
            }
            maybe_net = net_event_rx.recv() => {
                if let Some(net_evt) = maybe_net {
                    match net_evt {
                        NetEvent::Connected => {
                            app.connected = true;
                            app.connection_note = "online".to_owned();
                            app.status_banner = None;
                        }
                        NetEvent::Disconnected { reason, retry_ms } => {
                            app.connected = false;
                            app.connection_note = format!("reconnecting in {}ms", retry_ms);
                            app.status_banner = Some(format!("Disconnected ({reason}); reconnecting..."));
                        }
                        NetEvent::AuthFailed(reason) => {
                            app.connected = false;
                            app.status_banner = Some(reason);
                            app.focus = FocusMode::HandlePrompt;
                        }
                        NetEvent::Message(msg) => {
                            effects = app.on_server_message(msg, Instant::now());
                        }
                    }
                }
            }
            maybe_res = async_rx.recv() => {
                if let Some(res) = maybe_res {
                    match res {
                        AsyncResult::Claimed(Ok(claimed)) => {
                            app.claiming_handle = false;
                            let stored = StoredSession {
                                server_url: config.server_url.clone(),
                                handle: claimed.user.handle.clone(),
                                token: claimed.token.clone(),
                            };
                            let _ = save_session(&config.session_path, &stored);
                            active_token = Some(claimed.token.clone());
                            app.you = Some(claimed.user);
                            app.focus = FocusMode::World;
                            app.connection_note = "connecting...".to_owned();

                            let (cmd_tx, cmd_rx) = mpsc::channel::<NetCommand>(128);
                            let handle = spawn_ws_client(
                                http_to_ws_url(&config.server_url),
                                claimed.token,
                                RoomId::Plaza,
                                cmd_rx,
                                net_event_tx.clone(),
                                shutdown.clone(),
                            );
                            ws_cmd_tx = Some(cmd_tx);
                            ws_task = Some(handle);
                        }
                        AsyncResult::Claimed(Err(err)) => {
                            app.claiming_handle = false;
                            app.handle_error = Some(err);
                        }
                        AsyncResult::BbsLoaded(Ok(posts)) => {
                            app.bbs_posts = posts;
                            app.bbs_selected = 0;
                        }
                        AsyncResult::BbsLoaded(Err(err)) => {
                            app.status_banner = Some(err);
                        }
                        AsyncResult::BbsCreated(Ok(post)) => {
                            app.bbs_posts.insert(0, post);
                            app.bbs_selected = 0;
                            app.status_banner = Some("BBS post published.".to_owned());
                        }
                        AsyncResult::BbsCreated(Err(err)) => {
                            app.status_banner = Some(err);
                        }
                        AsyncResult::LeaderboardLoaded(Ok(lb)) => {
                            app.leaderboard = Some(lb);
                        }
                        AsyncResult::LeaderboardLoaded(Err(err)) => {
                            app.status_banner = Some(err);
                        }
                    }
                }
            }
        }

        for effect in effects {
            match effect {
                AppEffect::Quit => {
                    should_quit = true;
                }
                AppEffect::ClaimHandle(handle) => {
                    let api_clone = api.clone();
                    let tx = async_tx.clone();
                    tokio::spawn(async move {
                        let res = api_clone.claim_handle(&handle).await;
                        let _ = tx.send(AsyncResult::Claimed(res)).await;
                    });
                }
                AppEffect::SendWs(msg) => {
                    if let Some(tx) = &ws_cmd_tx {
                        let _ = tx.send(NetCommand::Send(msg)).await;
                    }
                }
                AppEffect::EmitOsc7501 {
                    activity,
                    room,
                    players,
                } => {
                    let mut stdout = io::stdout();
                    let _ = emit_osc_7501(&mut stdout, activity, room, players);
                }
                AppEffect::FetchBbs => {
                    let api_clone = api.clone();
                    let tx = async_tx.clone();
                    tokio::spawn(async move {
                        let res = api_clone.fetch_bbs().await;
                        let _ = tx.send(AsyncResult::BbsLoaded(res)).await;
                    });
                }
                AppEffect::CreateBbsPost { title, body } => {
                    if let Some(token) = active_token.clone() {
                        let api_clone = api.clone();
                        let tx = async_tx.clone();
                        tokio::spawn(async move {
                            let res = api_clone.create_bbs_post(&token, &title, &body).await;
                            let _ = tx.send(AsyncResult::BbsCreated(res)).await;
                        });
                    }
                }
                AppEffect::FetchLeaderboard { game, preset } => {
                    let api_clone = api.clone();
                    let tx = async_tx.clone();
                    tokio::spawn(async move {
                        let res = fetch_lb(&api_clone, game, preset).await;
                        let _ = tx.send(AsyncResult::LeaderboardLoaded(res)).await;
                    });
                }
            }
        }
    }

    shutdown.cancel();
    if let Some(handle) = ws_task {
        let _ = handle.await;
    }
    if let Some(ipc) = presence_handle {
        ipc.shutdown().await;
    }
    drop(term);
    Ok(())
}

async fn fetch_lb(
    api: &ApiClient,
    game: ArcadeGame,
    preset: MinesweeperPreset,
) -> Result<LeaderboardResponse, String> {
    api.fetch_leaderboard(game, preset).await
}

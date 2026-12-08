//! Single-room Tokio actor owning movement, chat, ephemeral presence, and room minigames.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use chrono::Utc;
use map_engine::ParsedMap;
use shared::{
    Activity, ArcadeAction, ArcadeGame, ArcadeRunStatus, ChatChannel, ChatMessage, Dir,
    InteractableKind, MAX_BLACKJACK_BET, MAX_CHAT_PER_10_SECS, MAX_STEPS_PER_SEC,
    MIN_BLACKJACK_BET, MinesweeperPreset, PRESENCE_TTL_SECS, PlayerSnapshot, Pos,
    ROOM_CHAT_TAIL_LIMIT, ServerMessage, TRANSIENT_ACTIVITY_SECS, UserProfile, in_proximity_range,
    sanitize_chat_text,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::games::blackjack::{self, BlackjackRound};
use crate::games::game_2048::Game2048;
use crate::games::minesweeper::MinesweeperGame;
use crate::rate_limit::TokenBucket;
use crate::rooms::{ClientTx, ConnId, RoomCommand};
use crate::store::{Store, StoreError};

struct RoomPlayer {
    user_id: String,
    handle: String,
    pos: Pos,
    facing: Dir,
    activity: Activity,
    activity_updated_at: Instant,
    last_seq: u64,
    move_bucket: TokenBucket,
    chat_bucket: TokenBucket,
    tx: ClientTx,
}

impl RoomPlayer {
    fn snapshot(&self) -> PlayerSnapshot {
        PlayerSnapshot {
            id: self.user_id.clone(),
            handle: self.handle.clone(),
            x: self.pos.x,
            y: self.pos.y,
            facing: self.facing,
            activity: self.activity,
        }
    }
}

/// Authoritative actor for a single room (no locks on the hot path).
pub struct RoomActor {
    map: ParsedMap,
    store: Store,
    players: BTreeMap<ConnId, RoomPlayer>,
    chat_tail: VecDeque<ChatMessage>,
    player_count: Arc<AtomicUsize>,
    // In-memory active minigame sessions keyed by user_id (survive brief reconnects).
    blackjack_rounds: HashMap<String, BlackjackRound>,
    games_2048: HashMap<String, Game2048>,
    games_minesweeper: HashMap<String, MinesweeperGame>,
}

impl RoomActor {
    pub fn new(
        map: ParsedMap,
        store: Store,
        initial_chat: Vec<ChatMessage>,
        player_count: Arc<AtomicUsize>,
    ) -> Self {
        let mut chat_tail = VecDeque::with_capacity(ROOM_CHAT_TAIL_LIMIT);
        for msg in initial_chat {
            if chat_tail.len() == ROOM_CHAT_TAIL_LIMIT {
                chat_tail.pop_front();
            }
            chat_tail.push_back(msg);
        }
        Self {
            map,
            store,
            players: BTreeMap::new(),
            chat_tail,
            player_count,
            blackjack_rounds: HashMap::new(),
            games_2048: HashMap::new(),
            games_minesweeper: HashMap::new(),
        }
    }

    pub async fn run(mut self, mut rx: mpsc::Receiver<RoomCommand>, shutdown: CancellationToken) {
        let mut housekeeping = tokio::time::interval(Duration::from_secs(1));
        housekeeping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => {
                    self.refund_active_blackjack_hands().await;
                    break;
                }
                _ = housekeeping.tick() => {
                    self.run_housekeeping(Instant::now());
                }
                maybe_cmd = rx.recv() => {
                    let Some(cmd) = maybe_cmd else {
                        self.refund_active_blackjack_hands().await;
                        break;
                    };
                    self.handle_command(cmd).await;
                }
            }
        }
    }

    async fn refund_active_blackjack_hands(&mut self) {
        for (user_id, round) in self.blackjack_rounds.drain() {
            if round.is_active()
                && let Err(err) = self.store.adjust_wallet(&user_id, round.bet).await
            {
                warn!(%user_id, error = %err, "failed to refund active blackjack wager on shutdown");
            }
        }
    }

    fn run_housekeeping(&mut self, now: Instant) {
        let mut updates = Vec::new();
        for player in self.players.values_mut() {
            let elapsed = now.saturating_duration_since(player.activity_updated_at);
            let should_decay = if player.activity.is_transient() {
                elapsed >= Duration::from_secs(TRANSIENT_ACTIVITY_SECS)
            } else if matches!(player.activity, Activity::Working | Activity::Blocked) {
                elapsed >= Duration::from_secs(PRESENCE_TTL_SECS)
            } else {
                false
            };

            if should_decay {
                player.activity = Activity::Idle;
                player.activity_updated_at = now;
                updates.push(ServerMessage::Activity {
                    id: player.user_id.clone(),
                    state: Activity::Idle,
                });
            }
        }
        for msg in updates {
            self.broadcast(&msg, None);
        }
    }

    async fn handle_command(&mut self, cmd: RoomCommand) {
        match cmd {
            RoomCommand::Join {
                conn_id,
                user,
                spawn,
                tx,
            } => self.on_join(conn_id, user, spawn.as_deref(), tx).await,
            RoomCommand::Leave { conn_id } => self.on_leave(conn_id),
            RoomCommand::Move { conn_id, seq, dir } => self.on_move(conn_id, seq, dir),
            RoomCommand::Chat {
                conn_id,
                channel,
                text,
            } => self.on_chat(conn_id, channel, &text).await,
            RoomCommand::Activity { conn_id, state } => self.on_activity(conn_id, state),
            RoomCommand::Interact { conn_id } => self.on_interact(conn_id).await,
            RoomCommand::CasinoOpen { user_id, tx } => self.on_casino_open(&user_id, &tx).await,
            RoomCommand::CasinoBet {
                user_id,
                amount,
                tx,
            } => self.on_casino_bet(&user_id, amount, &tx).await,
            RoomCommand::CasinoHit { user_id, tx } => self.on_casino_hit(&user_id, &tx).await,
            RoomCommand::CasinoStand { user_id, tx } => self.on_casino_stand(&user_id, &tx).await,
            RoomCommand::CasinoTopUp { user_id, tx } => self.on_casino_top_up(&user_id, &tx).await,
            RoomCommand::ArcadeStart {
                user_id,
                game,
                preset,
                tx,
            } => self.on_arcade_start(&user_id, game, preset, &tx).await,
            RoomCommand::ArcadeAction {
                user_id,
                game,
                action,
                tx,
            } => self.on_arcade_action(&user_id, game, action, &tx).await,
        }
    }

    async fn on_join(
        &mut self,
        conn_id: ConnId,
        mut user: UserProfile,
        spawn: Option<&str>,
        tx: ClientTx,
    ) {
        // Refresh wallet balance from SQLite so `welcome.you` is authoritative.
        if let Ok(Some(fresh)) = self.store.get_user_by_id(&user.id).await {
            user = fresh;
        }

        let now = Instant::now();
        let pos = self.map.resolve_spawn(spawn);
        let player = RoomPlayer {
            user_id: user.id.clone(),
            handle: user.handle.clone(),
            pos,
            facing: Dir::Down,
            activity: Activity::Idle,
            activity_updated_at: now,
            last_seq: 0,
            move_bucket: TokenBucket::new(MAX_STEPS_PER_SEC, f64::from(MAX_STEPS_PER_SEC), now),
            chat_bucket: TokenBucket::new(
                MAX_CHAT_PER_10_SECS,
                f64::from(MAX_CHAT_PER_10_SECS) / 10.0,
                now,
            ),
            tx: tx.clone(),
        };
        let joined_snap = player.snapshot();

        self.players.insert(conn_id, player);
        self.player_count
            .store(self.players.len(), Ordering::Relaxed);

        let roster: Vec<PlayerSnapshot> = self.players.values().map(RoomPlayer::snapshot).collect();
        let welcome = ServerMessage::Welcome {
            room: self.map.id,
            map: Box::new(self.map.to_snapshot()),
            you: user,
            players: roster,
            chat_tail: self.chat_tail.iter().cloned().collect(),
        };
        send_best_effort(&tx, welcome);

        self.broadcast(
            &ServerMessage::PlayerJoined {
                player: joined_snap,
            },
            Some(conn_id),
        );
    }

    fn on_leave(&mut self, conn_id: ConnId) {
        if let Some(removed) = self.players.remove(&conn_id) {
            self.player_count
                .store(self.players.len(), Ordering::Relaxed);
            // Only broadcast PlayerLeft if this account has no other live connection in the room.
            let still_present = self.players.values().any(|p| p.user_id == removed.user_id);
            if !still_present {
                self.broadcast(
                    &ServerMessage::PlayerLeft {
                        id: removed.user_id,
                    },
                    None,
                );
            }
        }
    }

    fn on_move(&mut self, conn_id: ConnId, seq: u64, dir: Dir) {
        let now = Instant::now();
        let (moved_msg, portal_transition) = {
            let Some(player) = self.players.get_mut(&conn_id) else {
                return;
            };
            if seq <= player.last_seq {
                return;
            }
            if !player.move_bucket.try_take(now) {
                return;
            }
            player.last_seq = seq;
            player.facing = dir;

            let Some(next_pos) = self.map.try_step(player.pos, dir) else {
                return;
            };
            player.pos = next_pos;

            let moved = ServerMessage::Moved {
                id: player.user_id.clone(),
                x: next_pos.x,
                y: next_pos.y,
                facing: player.facing,
            };

            let transition = self.map.portal_at(next_pos).map(|p| {
                (
                    player.tx.clone(),
                    ServerMessage::Transition {
                        room: p.room,
                        spawn: p.spawn.clone(),
                    },
                )
            });

            (moved, transition)
        };

        self.broadcast(&moved_msg, None);
        if let Some((tx, trans_msg)) = portal_transition {
            send_best_effort(&tx, trans_msg);
        }
    }

    async fn on_chat(&mut self, conn_id: ConnId, channel: ChatChannel, raw_text: &str) {
        let now = Instant::now();
        let (speaker_handle, speaker_pos, speaker_tx) = {
            let Some(player) = self.players.get_mut(&conn_id) else {
                return;
            };
            if !player.chat_bucket.try_take(now) {
                send_best_effort(
                    &player.tx,
                    ServerMessage::Error {
                        code: "rate_limited".to_owned(),
                        message: "Slow down — chat rate limit reached.".to_owned(),
                    },
                );
                return;
            }
            (player.handle.clone(), player.pos, player.tx.clone())
        };

        let text = match sanitize_chat_text(raw_text) {
            Ok(clean) => clean,
            Err(err) => {
                send_best_effort(
                    &speaker_tx,
                    ServerMessage::Error {
                        code: "invalid_chat".to_owned(),
                        message: err.to_string(),
                    },
                );
                return;
            }
        };

        let now_unix = Utc::now().timestamp();
        let msg = ChatMessage {
            from: speaker_handle.clone(),
            channel,
            text: text.clone(),
            at: now_unix,
        };

        match channel {
            ChatChannel::Room => {
                if let Err(err) = self
                    .store
                    .append_room_chat(self.map.id, &speaker_handle, &text, now_unix)
                    .await
                {
                    warn!(error = %err, "failed to persist room chat message");
                }
                if self.chat_tail.len() == ROOM_CHAT_TAIL_LIMIT {
                    self.chat_tail.pop_front();
                }
                self.chat_tail.push_back(msg.clone());
                self.broadcast(&ServerMessage::Chat { message: msg }, None);
            }
            ChatChannel::Proximity => {
                // Ephemeral and spatial: deliver only to players within Chebyshev radius <= 6.
                let wire = ServerMessage::Chat { message: msg };
                for player in self.players.values() {
                    if in_proximity_range(speaker_pos, player.pos) {
                        send_best_effort(&player.tx, wire.clone());
                    }
                }
            }
        }
    }

    fn on_activity(&mut self, conn_id: ConnId, state: Activity) {
        let now = Instant::now();
        let user_id = {
            let Some(player) = self.players.get_mut(&conn_id) else {
                return;
            };
            player.activity = state;
            player.activity_updated_at = now;
            player.user_id.clone()
        };
        self.broadcast(&ServerMessage::Activity { id: user_id, state }, None);
    }

    async fn on_interact(&mut self, conn_id: ConnId) {
        let Some(player) = self.players.get(&conn_id) else {
            return;
        };
        let user_id = player.user_id.clone();
        let tx = player.tx.clone();
        let Some(item) = self
            .map
            .interactable_for(player.pos, player.facing)
            .cloned()
        else {
            send_best_effort(
                &tx,
                ServerMessage::Error {
                    code: "nothing_nearby".to_owned(),
                    message: "Stand next to a table, cabinet, or BBS terminal to interact."
                        .to_owned(),
                },
            );
            return;
        };

        send_best_effort(
            &tx,
            ServerMessage::Interacted {
                kind: item.kind,
                label: item.label,
            },
        );

        match item.kind {
            InteractableKind::Blackjack => self.on_casino_open(&user_id, &tx).await,
            InteractableKind::Arcade2048 => {
                if let Some(existing) = self.games_2048.get(&user_id) {
                    let best = self
                        .store
                        .user_best_arcade_score(ArcadeGame::Game2048, "standard", &user_id)
                        .await
                        .ok()
                        .flatten()
                        .unwrap_or(0) as u32;
                    send_best_effort(
                        &tx,
                        ServerMessage::ArcadeState {
                            state: Box::new(existing.snapshot(best)),
                        },
                    );
                } else {
                    self.on_arcade_start(&user_id, ArcadeGame::Game2048, None, &tx)
                        .await;
                }
            }
            InteractableKind::ArcadeMinesweeper => {
                if let Some(existing) = self.games_minesweeper.get(&user_id) {
                    let best = self
                        .store
                        .user_best_arcade_score(
                            ArcadeGame::Minesweeper,
                            existing.preset.as_str(),
                            &user_id,
                        )
                        .await
                        .ok()
                        .flatten()
                        .map(|v| v as u32);
                    send_best_effort(
                        &tx,
                        ServerMessage::ArcadeState {
                            state: Box::new(existing.snapshot(best)),
                        },
                    );
                } else {
                    self.on_arcade_start(
                        &user_id,
                        ArcadeGame::Minesweeper,
                        Some(MinesweeperPreset::Small),
                        &tx,
                    )
                    .await;
                }
            }
            InteractableKind::ArcadeLeaderboard | InteractableKind::Bbs => {}
        }
    }

    // -----------------------------------------------------------------------
    // Casino — Blackjack
    // -----------------------------------------------------------------------

    async fn on_casino_open(&self, user_id: &str, tx: &ClientTx) {
        let balance = match self.store.get_user_by_id(user_id).await {
            Ok(Some(u)) => u.balance,
            _ => 0,
        };
        let snap = if let Some(round) = self.blackjack_rounds.get(user_id) {
            round.snapshot(balance, None)
        } else {
            blackjack::idle_snapshot(balance, Some("Place a bet (10-500 cr) to deal.".to_owned()))
        };
        send_best_effort(
            tx,
            ServerMessage::CasinoState {
                state: Box::new(snap),
            },
        );
    }

    async fn on_casino_bet(&mut self, user_id: &str, amount: i64, tx: &ClientTx) {
        if !(MIN_BLACKJACK_BET..=MAX_BLACKJACK_BET).contains(&amount) {
            send_best_effort(
                tx,
                ServerMessage::Error {
                    code: "invalid_bet".to_owned(),
                    message: format!(
                        "Bet must be between {MIN_BLACKJACK_BET} and {MAX_BLACKJACK_BET} credits."
                    ),
                },
            );
            return;
        }
        if self
            .blackjack_rounds
            .get(user_id)
            .is_some_and(BlackjackRound::is_active)
        {
            send_best_effort(
                tx,
                ServerMessage::Error {
                    code: "round_in_progress".to_owned(),
                    message: "Finish your current Blackjack hand first.".to_owned(),
                },
            );
            return;
        }

        // Deduct wager atomically before dealing.
        let mut balance = match self.store.adjust_wallet(user_id, -amount).await {
            Ok(bal) => bal,
            Err(StoreError::InsufficientBalance) => {
                send_best_effort(
                    tx,
                    ServerMessage::Error {
                        code: "insufficient_balance".to_owned(),
                        message: "Not enough credits for that bet.".to_owned(),
                    },
                );
                return;
            }
            Err(err) => {
                warn!(%user_id, error = %err, "failed to deduct blackjack wager");
                send_best_effort(
                    tx,
                    ServerMessage::Error {
                        code: "store_error".to_owned(),
                        message: "Could not place bet.".to_owned(),
                    },
                );
                return;
            }
        };

        let (round, immediate_settlement) = {
            let mut rng = rand::thread_rng();
            BlackjackRound::start(amount, &mut rng)
        };

        let msg = if let Some(settlement) = immediate_settlement {
            if settlement.payout > 0
                && let Ok(updated) = self.store.adjust_wallet(user_id, settlement.payout).await
            {
                balance = updated;
            }
            Some(settlement_message(settlement.status, settlement.net_delta))
        } else {
            None
        };

        let snap = round.snapshot(balance, msg);
        self.blackjack_rounds.insert(user_id.to_owned(), round);
        send_best_effort(
            tx,
            ServerMessage::CasinoState {
                state: Box::new(snap),
            },
        );
    }

    async fn on_casino_hit(&mut self, user_id: &str, tx: &ClientTx) {
        let Some(round) = self.blackjack_rounds.get_mut(user_id) else {
            send_best_effort(
                tx,
                ServerMessage::Error {
                    code: "no_active_hand".to_owned(),
                    message: "No active Blackjack hand.".to_owned(),
                },
            );
            return;
        };
        if !round.is_active() {
            send_best_effort(
                tx,
                ServerMessage::Error {
                    code: "no_active_hand".to_owned(),
                    message: "Hand already finished; place a new bet.".to_owned(),
                },
            );
            return;
        }

        let settlement = {
            let mut rng = rand::thread_rng();
            round.hit(&mut rng)
        };

        let mut balance = self
            .store
            .get_user_by_id(user_id)
            .await
            .ok()
            .flatten()
            .map_or(0, |u| u.balance);

        let msg = if let Some(s) = settlement {
            if s.payout > 0
                && let Ok(updated) = self.store.adjust_wallet(user_id, s.payout).await
            {
                balance = updated;
            }
            Some(settlement_message(s.status, s.net_delta))
        } else {
            None
        };

        let snap = round.snapshot(balance, msg);
        send_best_effort(
            tx,
            ServerMessage::CasinoState {
                state: Box::new(snap),
            },
        );
    }

    async fn on_casino_stand(&mut self, user_id: &str, tx: &ClientTx) {
        let Some(round) = self.blackjack_rounds.get_mut(user_id) else {
            send_best_effort(
                tx,
                ServerMessage::Error {
                    code: "no_active_hand".to_owned(),
                    message: "No active Blackjack hand.".to_owned(),
                },
            );
            return;
        };
        if !round.is_active() {
            send_best_effort(
                tx,
                ServerMessage::Error {
                    code: "no_active_hand".to_owned(),
                    message: "Hand already finished; place a new bet.".to_owned(),
                },
            );
            return;
        }

        let settlement = {
            let mut rng = rand::thread_rng();
            round.stand(&mut rng)
        };

        let balance = if settlement.payout > 0 {
            self.store
                .adjust_wallet(user_id, settlement.payout)
                .await
                .unwrap_or(0)
        } else {
            self.store
                .get_user_by_id(user_id)
                .await
                .ok()
                .flatten()
                .map_or(0, |u| u.balance)
        };

        let msg = Some(settlement_message(settlement.status, settlement.net_delta));
        let snap = round.snapshot(balance, msg);
        send_best_effort(
            tx,
            ServerMessage::CasinoState {
                state: Box::new(snap),
            },
        );
    }

    async fn on_casino_top_up(&self, user_id: &str, tx: &ClientTx) {
        if self
            .blackjack_rounds
            .get(user_id)
            .is_some_and(BlackjackRound::is_active)
        {
            send_best_effort(
                tx,
                ServerMessage::Error {
                    code: "round_in_progress".to_owned(),
                    message: "Finish your active hand before claiming a bailout.".to_owned(),
                },
            );
            return;
        }

        let now = Utc::now().timestamp();
        match self.store.try_bailout(user_id, now).await {
            Ok(balance) => {
                let snap = blackjack::idle_snapshot(
                    balance,
                    Some("House bailout granted: +100 credits.".to_owned()),
                );
                send_best_effort(
                    tx,
                    ServerMessage::CasinoState {
                        state: Box::new(snap),
                    },
                );
            }
            Err(err) => {
                send_best_effort(
                    tx,
                    ServerMessage::Error {
                        code: "bailout_denied".to_owned(),
                        message: err.to_string(),
                    },
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // Arcade — 2048 & Minesweeper
    // -----------------------------------------------------------------------

    async fn on_arcade_start(
        &mut self,
        user_id: &str,
        game: ArcadeGame,
        preset: Option<MinesweeperPreset>,
        tx: &ClientTx,
    ) {
        match game {
            ArcadeGame::Game2048 => {
                let g = {
                    let mut rng = rand::thread_rng();
                    Game2048::new(&mut rng)
                };
                let best = self
                    .store
                    .user_best_arcade_score(ArcadeGame::Game2048, "standard", user_id)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or(0) as u32;
                let snap = g.snapshot(best);
                self.games_2048.insert(user_id.to_owned(), g);
                send_best_effort(
                    tx,
                    ServerMessage::ArcadeState {
                        state: Box::new(snap),
                    },
                );
            }
            ArcadeGame::Minesweeper => {
                let chosen = preset.unwrap_or(MinesweeperPreset::Small);
                let g = MinesweeperGame::new(chosen);
                let best = self
                    .store
                    .user_best_arcade_score(ArcadeGame::Minesweeper, chosen.as_str(), user_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|v| v as u32);
                let snap = g.snapshot(best);
                self.games_minesweeper.insert(user_id.to_owned(), g);
                send_best_effort(
                    tx,
                    ServerMessage::ArcadeState {
                        state: Box::new(snap),
                    },
                );
            }
        }
    }

    async fn on_arcade_action(
        &mut self,
        user_id: &str,
        game: ArcadeGame,
        action: ArcadeAction,
        tx: &ClientTx,
    ) {
        match (game, action) {
            (ArcadeGame::Game2048, ArcadeAction::Slide { dir }) => {
                let g = self
                    .games_2048
                    .entry(user_id.to_owned())
                    .or_insert_with(|| {
                        let mut rng = rand::thread_rng();
                        Game2048::new(&mut rng)
                    });
                let was_finished = g.is_finished();
                let changed = {
                    let mut rng = rand::thread_rng();
                    g.slide(dir, &mut rng)
                };
                let now_finished = g.is_finished();
                let score = g.score;

                if changed && !was_finished && now_finished && score > 0 {
                    let _ = self
                        .store
                        .record_arcade_score(
                            ArcadeGame::Game2048,
                            "standard",
                            user_id,
                            i64::from(score),
                            Utc::now().timestamp(),
                        )
                        .await;
                }

                let best = self
                    .store
                    .user_best_arcade_score(ArcadeGame::Game2048, "standard", user_id)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or(0) as u32;
                let snap = g.snapshot(best);
                send_best_effort(
                    tx,
                    ServerMessage::ArcadeState {
                        state: Box::new(snap),
                    },
                );
            }
            (ArcadeGame::Minesweeper, action) => {
                let g = self
                    .games_minesweeper
                    .entry(user_id.to_owned())
                    .or_insert_with(|| MinesweeperGame::new(MinesweeperPreset::Small));
                let was_finished = g.is_finished();
                let changed = match action {
                    ArcadeAction::Reveal { x, y } => {
                        let mut rng = rand::thread_rng();
                        g.reveal(x, y, &mut rng)
                    }
                    ArcadeAction::Flag { x, y } => g.toggle_flag(x, y),
                    ArcadeAction::Chord { x, y } => g.chord(x, y),
                    ArcadeAction::Slide { .. } => false,
                };
                if changed && !was_finished && g.status == ArcadeRunStatus::Won {
                    let _ = self
                        .store
                        .record_arcade_score(
                            ArcadeGame::Minesweeper,
                            g.preset.as_str(),
                            user_id,
                            i64::from(g.moves),
                            Utc::now().timestamp(),
                        )
                        .await;
                }

                let best = self
                    .store
                    .user_best_arcade_score(ArcadeGame::Minesweeper, g.preset.as_str(), user_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|v| v as u32);
                let snap = g.snapshot(best);
                send_best_effort(
                    tx,
                    ServerMessage::ArcadeState {
                        state: Box::new(snap),
                    },
                );
            }
            _ => {
                send_best_effort(
                    tx,
                    ServerMessage::Error {
                        code: "invalid_arcade_action".to_owned(),
                        message: "Action does not match the selected arcade game.".to_owned(),
                    },
                );
            }
        }
    }

    fn broadcast(&self, msg: &ServerMessage, skip: Option<ConnId>) {
        for (&conn_id, player) in &self.players {
            if skip == Some(conn_id) {
                continue;
            }
            send_best_effort(&player.tx, msg.clone());
        }
    }
}

fn send_best_effort(tx: &ClientTx, msg: ServerMessage) {
    // Bounded queue drop-on-overflow protects room throughput from stalled clients.
    let _ = tx.try_send(msg);
}

fn settlement_message(status: shared::BlackjackStatus, delta: i64) -> String {
    match status {
        shared::BlackjackStatus::Blackjack => format!("Blackjack! +{delta} cr"),
        shared::BlackjackStatus::PlayerWin => format!("You win! +{delta} cr"),
        shared::BlackjackStatus::DealerWin => format!("Dealer wins ({delta} cr)"),
        shared::BlackjackStatus::Bust => format!("Bust ({delta} cr)"),
        shared::BlackjackStatus::Push => "Push — bet returned.".to_owned(),
        shared::BlackjackStatus::Idle | shared::BlackjackStatus::PlayerTurn => String::new(),
    }
}

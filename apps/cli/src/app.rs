//! Pure TUI state machine separating events, state transitions, and side effects.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use shared::{
    Activity, ArcadeAction, ArcadeGame, ArcadeSnapshot, BbsPostDto, BlackjackSnapshot,
    BlackjackStatus, ChatChannel, ChatMessage, ClientMessage, Dir, InteractableKind,
    LeaderboardResponse, MAX_BLACKJACK_BET, MAX_CHAT_CHARS, MIN_BLACKJACK_BET, MapSnapshot,
    MinesweeperPreset, PlayerSnapshot, RoomId, ServerMessage, UserProfile, sanitize_text,
    validate_handle,
};

const MAX_LOCAL_CHAT_HISTORY: usize = 100;
const PROXIMITY_BUBBLE_LIFETIME: Duration = Duration::from_secs(6);

/// Active input/focus mode in the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusMode {
    HandlePrompt,
    World,
    ChatInput,
    Blackjack,
    Arcade2048,
    ArcadeMinesweeper,
    Leaderboard,
    Bbs,
    BbsCompose,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BbsField {
    Title,
    Body,
}

/// Side effects requested by pure state transitions, executed by the async driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEffect {
    ClaimHandle(String),
    SendWs(ClientMessage),
    EmitOsc7501 {
        activity: Activity,
        room: RoomId,
        players: usize,
    },
    FetchBbs,
    CreateBbsPost {
        title: String,
        body: String,
    },
    FetchLeaderboard {
        game: ArcadeGame,
        preset: MinesweeperPreset,
    },
    Quit,
}

/// Complete client application state rendered purely by `ui::render`.
#[derive(Debug, Clone)]
pub struct App {
    pub focus: FocusMode,
    pub prefer_world_layout: bool,
    pub no_color: bool,

    // Connection & identity
    pub connected: bool,
    pub connection_note: String,
    pub you: Option<UserProfile>,
    pub handle_input: String,
    pub handle_error: Option<String>,
    pub claiming_handle: bool,

    // World & room state
    pub room: RoomId,
    pub map: Option<MapSnapshot>,
    pub players: BTreeMap<String, PlayerSnapshot>,
    pub my_activity: Activity,
    pub move_seq: u64,
    pub last_move_at: Option<Instant>,

    // Chat & proximity speech bubbles
    pub chat: VecDeque<ChatMessage>,
    pub chat_channel: ChatChannel,
    pub chat_input: String,
    pub speech_bubbles: HashMap<String, (String, Instant)>,

    // Minigame & BBS state
    pub blackjack: Option<BlackjackSnapshot>,
    pub blackjack_bet_amount: i64,
    pub arcade_2048: Option<ArcadeSnapshot>,
    pub arcade_minesweeper: Option<ArcadeSnapshot>,
    pub ms_cursor: (usize, usize),
    pub ms_preset: MinesweeperPreset,
    pub leaderboard_game: ArcadeGame,
    pub leaderboard: Option<LeaderboardResponse>,

    pub bbs_posts: Vec<BbsPostDto>,
    pub bbs_selected: usize,
    pub bbs_compose_title: String,
    pub bbs_compose_body: String,
    pub bbs_compose_field: BbsField,

    pub status_banner: Option<String>,
}

impl App {
    pub fn new(needs_handle: bool, prefer_world_layout: bool, no_color: bool) -> Self {
        Self {
            focus: if needs_handle {
                FocusMode::HandlePrompt
            } else {
                FocusMode::World
            },
            prefer_world_layout,
            no_color,
            connected: false,
            connection_note: if needs_handle {
                "pick a handle to join".to_owned()
            } else {
                "connecting...".to_owned()
            },
            you: None,
            handle_input: String::new(),
            handle_error: None,
            claiming_handle: false,
            room: RoomId::Plaza,
            map: None,
            players: BTreeMap::new(),
            my_activity: Activity::Idle,
            move_seq: 0,
            last_move_at: None,
            chat: VecDeque::with_capacity(MAX_LOCAL_CHAT_HISTORY),
            chat_channel: ChatChannel::Room,
            chat_input: String::new(),
            speech_bubbles: HashMap::new(),
            blackjack: None,
            blackjack_bet_amount: 50,
            arcade_2048: None,
            arcade_minesweeper: None,
            ms_cursor: (4, 4),
            ms_preset: MinesweeperPreset::Small,
            leaderboard_game: ArcadeGame::Game2048,
            leaderboard: None,
            bbs_posts: Vec::new(),
            bbs_selected: 0,
            bbs_compose_title: String::new(),
            bbs_compose_body: String::new(),
            bbs_compose_field: BbsField::Title,
            status_banner: None,
        }
    }

    pub fn my_player(&self) -> Option<&PlayerSnapshot> {
        let id = &self.you.as_ref()?.id;
        self.players.get(id)
    }

    /// Expire old proximity speech bubbles.
    pub fn tick(&mut self, now: Instant) {
        self.speech_bubbles.retain(|_, (_, created)| {
            now.saturating_duration_since(*created) < PROXIMITY_BUBBLE_LIFETIME
        });
    }

    /// Apply a local coarse presence signal received from `tu hook`.
    pub fn on_local_activity(&mut self, activity: Activity) -> Vec<AppEffect> {
        self.my_activity = activity;
        let mut effects = vec![AppEffect::EmitOsc7501 {
            activity,
            room: self.room,
            players: self.players.len(),
        }];
        if self.connected {
            effects.push(AppEffect::SendWs(ClientMessage::Activity {
                state: activity,
            }));
        }
        effects
    }

    /// Apply an incoming server WebSocket message.
    pub fn on_server_message(&mut self, msg: ServerMessage, now: Instant) -> Vec<AppEffect> {
        let mut effects = Vec::new();
        match msg {
            ServerMessage::HelloOk { you } => {
                self.you = Some(you);
                self.connected = true;
                self.connection_note = "online".to_owned();
                if self.focus == FocusMode::HandlePrompt {
                    self.focus = FocusMode::World;
                }
            }
            ServerMessage::Unauthorized { reason } => {
                self.connected = false;
                self.connection_note = format!("auth failed: {reason}");
                self.status_banner = Some(reason);
            }
            ServerMessage::Welcome {
                room,
                map,
                you,
                players,
                chat_tail,
            } => {
                self.room = room;
                self.map = Some(*map);
                self.you = Some(you);
                self.players.clear();
                for p in players {
                    self.players.insert(p.id.clone(), p);
                }
                self.chat.clear();
                for c in chat_tail {
                    self.push_chat(c);
                }
                self.speech_bubbles.clear();
                self.connected = true;
                self.connection_note = "online".to_owned();
                self.status_banner = Some(format!("Entered {}", room.display_name()));
                effects.push(AppEffect::EmitOsc7501 {
                    activity: self.my_activity,
                    room: self.room,
                    players: self.players.len(),
                });
                if self.my_activity != Activity::Idle {
                    effects.push(AppEffect::SendWs(ClientMessage::Activity {
                        state: self.my_activity,
                    }));
                }
            }
            ServerMessage::PlayerJoined { player } => {
                self.players.insert(player.id.clone(), player);
            }
            ServerMessage::PlayerLeft { id } => {
                self.players.remove(&id);
            }
            ServerMessage::Moved { id, x, y, facing } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.x = x;
                    p.y = y;
                    p.facing = facing;
                }
            }
            ServerMessage::Activity { id, state } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.activity = state;
                }
                if self.you.as_ref().is_some_and(|u| u.id == id) {
                    self.my_activity = state;
                    effects.push(AppEffect::EmitOsc7501 {
                        activity: state,
                        room: self.room,
                        players: self.players.len(),
                    });
                }
            }
            ServerMessage::Chat { message } => {
                if message.channel == ChatChannel::Proximity {
                    self.speech_bubbles
                        .insert(message.from.clone(), (message.text.clone(), now));
                }
                self.push_chat(message);
            }
            ServerMessage::Transition { room, spawn } => {
                self.status_banner = Some(format!("Entering {}...", room.display_name()));
                effects.push(AppEffect::SendWs(ClientMessage::Join {
                    room,
                    spawn: Some(spawn),
                }));
            }
            ServerMessage::Interacted { kind, label } => {
                self.status_banner = Some(label);
                match kind {
                    InteractableKind::Blackjack => self.focus = FocusMode::Blackjack,
                    InteractableKind::Arcade2048 => self.focus = FocusMode::Arcade2048,
                    InteractableKind::ArcadeMinesweeper => {
                        self.focus = FocusMode::ArcadeMinesweeper
                    }
                    InteractableKind::ArcadeLeaderboard => {
                        self.focus = FocusMode::Leaderboard;
                        effects.push(AppEffect::FetchLeaderboard {
                            game: self.leaderboard_game,
                            preset: self.ms_preset,
                        });
                    }
                    InteractableKind::Bbs => {
                        self.focus = FocusMode::Bbs;
                        effects.push(AppEffect::FetchBbs);
                    }
                }
            }
            ServerMessage::CasinoState { state } => {
                if let Some(you) = &mut self.you {
                    you.balance = state.balance;
                }
                self.blackjack = Some(*state);
            }
            ServerMessage::ArcadeState { state } => match *state {
                snap @ ArcadeSnapshot::Game2048 { .. } => {
                    self.arcade_2048 = Some(snap);
                }
                snap @ ArcadeSnapshot::Minesweeper { width, height, .. } => {
                    self.ms_cursor.0 = self.ms_cursor.0.min(width.saturating_sub(1));
                    self.ms_cursor.1 = self.ms_cursor.1.min(height.saturating_sub(1));
                    self.arcade_minesweeper = Some(snap);
                }
            },
            ServerMessage::Pong { .. } => {}
            ServerMessage::Error { message, .. } => {
                self.status_banner = Some(sanitize_text(&message, false));
            }
        }
        effects
    }

    /// Process a keyboard event, returning any side effects to execute.
    pub fn handle_key(&mut self, key: KeyEvent, now: Instant) -> Vec<AppEffect> {
        if key.kind == KeyEventKind::Release {
            return Vec::new();
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return vec![AppEffect::Quit];
        }

        match self.focus {
            FocusMode::HandlePrompt => self.key_handle_prompt(key),
            FocusMode::World => self.key_world(key, now),
            FocusMode::ChatInput => self.key_chat_input(key),
            FocusMode::Blackjack => self.key_blackjack(key),
            FocusMode::Arcade2048 => self.key_arcade_2048(key),
            FocusMode::ArcadeMinesweeper => self.key_arcade_minesweeper(key),
            FocusMode::Leaderboard => self.key_leaderboard(key),
            FocusMode::Bbs => self.key_bbs(key),
            FocusMode::BbsCompose => self.key_bbs_compose(key),
            FocusMode::Help => {
                if matches!(
                    key.code,
                    KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q')
                ) {
                    self.focus = FocusMode::World;
                }
                Vec::new()
            }
        }
    }

    fn key_handle_prompt(&mut self, key: KeyEvent) -> Vec<AppEffect> {
        match key.code {
            KeyCode::Esc => vec![AppEffect::Quit],
            KeyCode::Backspace => {
                self.handle_input.pop();
                self.handle_error = None;
                Vec::new()
            }
            KeyCode::Enter => {
                if self.claiming_handle {
                    return Vec::new();
                }
                match validate_handle(&self.handle_input) {
                    Ok(valid) => {
                        self.handle_error = None;
                        self.claiming_handle = true;
                        vec![AppEffect::ClaimHandle(valid)]
                    }
                    Err(err) => {
                        self.handle_error = Some(err.to_string());
                        Vec::new()
                    }
                }
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                if self.handle_input.len() < 20 {
                    self.handle_input.push(c);
                    self.handle_error = None;
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn key_world(&mut self, key: KeyEvent, now: Instant) -> Vec<AppEffect> {
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => vec![AppEffect::Quit],
            KeyCode::Char('?') => {
                self.focus = FocusMode::Help;
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char('/') => {
                self.focus = FocusMode::ChatInput;
                Vec::new()
            }
            KeyCode::Tab => {
                self.chat_channel = match self.chat_channel {
                    ChatChannel::Room => ChatChannel::Proximity,
                    ChatChannel::Proximity => ChatChannel::Room,
                };
                Vec::new()
            }
            KeyCode::Up | KeyCode::Char('w') | KeyCode::Char('W') => self.try_move(Dir::Up, now),
            KeyCode::Down | KeyCode::Char('s') | KeyCode::Char('S') => {
                self.try_move(Dir::Down, now)
            }
            KeyCode::Left | KeyCode::Char('a') | KeyCode::Char('A') => {
                self.try_move(Dir::Left, now)
            }
            KeyCode::Right | KeyCode::Char('d') | KeyCode::Char('D') => {
                self.try_move(Dir::Right, now)
            }
            KeyCode::Char('e') | KeyCode::Char('E') => {
                vec![AppEffect::SendWs(ClientMessage::Interact)]
            }
            // Pane-first minigame & room shortcuts
            KeyCode::Char('b') | KeyCode::Char('B') => {
                self.focus = FocusMode::Blackjack;
                Vec::new()
            }
            KeyCode::Char('1') => {
                self.focus = FocusMode::Arcade2048;
                if self.arcade_2048.is_none() {
                    vec![AppEffect::SendWs(ClientMessage::ArcadeStart {
                        game: ArcadeGame::Game2048,
                        preset: None,
                    })]
                } else {
                    Vec::new()
                }
            }
            KeyCode::Char('2') => {
                self.focus = FocusMode::ArcadeMinesweeper;
                if self.arcade_minesweeper.is_none() {
                    vec![AppEffect::SendWs(ClientMessage::ArcadeStart {
                        game: ArcadeGame::Minesweeper,
                        preset: Some(self.ms_preset),
                    })]
                } else {
                    Vec::new()
                }
            }
            KeyCode::Char('l') | KeyCode::Char('L') => {
                self.focus = FocusMode::Leaderboard;
                vec![AppEffect::FetchLeaderboard {
                    game: self.leaderboard_game,
                    preset: self.ms_preset,
                }]
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                self.focus = FocusMode::Bbs;
                vec![AppEffect::FetchBbs]
            }
            _ => Vec::new(),
        }
    }

    fn try_move(&mut self, dir: Dir, now: Instant) -> Vec<AppEffect> {
        // Client-side repeat cap (~100ms = 10 steps/sec) matches server bucket.
        if let Some(prev) = self.last_move_at
            && now.saturating_duration_since(prev) < Duration::from_millis(95)
        {
            return Vec::new();
        }
        self.last_move_at = Some(now);
        self.move_seq = self.move_seq.saturating_add(1);
        vec![AppEffect::SendWs(ClientMessage::Move {
            seq: self.move_seq,
            dir,
        })]
    }

    fn key_chat_input(&mut self, key: KeyEvent) -> Vec<AppEffect> {
        match key.code {
            KeyCode::Esc => {
                self.chat_input.clear();
                self.focus = FocusMode::World;
                Vec::new()
            }
            KeyCode::Tab => {
                self.chat_channel = match self.chat_channel {
                    ChatChannel::Room => ChatChannel::Proximity,
                    ChatChannel::Proximity => ChatChannel::Room,
                };
                Vec::new()
            }
            KeyCode::Backspace => {
                self.chat_input.pop();
                Vec::new()
            }
            KeyCode::Enter => {
                let text = self.chat_input.trim().to_owned();
                self.chat_input.clear();
                self.focus = FocusMode::World;
                if text.is_empty() {
                    return Vec::new();
                }
                vec![AppEffect::SendWs(ClientMessage::Chat {
                    channel: self.chat_channel,
                    text,
                })]
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                if self.chat_input.chars().count() < MAX_CHAT_CHARS {
                    self.chat_input.push(c);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn key_blackjack(&mut self, key: KeyEvent) -> Vec<AppEffect> {
        let is_player_turn = self
            .blackjack
            .as_ref()
            .is_some_and(|b| b.status == BlackjackStatus::PlayerTurn);

        match key.code {
            KeyCode::Esc => {
                self.focus = FocusMode::World;
                Vec::new()
            }
            KeyCode::Char('h') | KeyCode::Char('H') if is_player_turn => {
                vec![AppEffect::SendWs(ClientMessage::CasinoHit)]
            }
            KeyCode::Char('s') | KeyCode::Char('S') if is_player_turn => {
                vec![AppEffect::SendWs(ClientMessage::CasinoStand)]
            }
            KeyCode::Up | KeyCode::Char('+') | KeyCode::Char('=') if !is_player_turn => {
                self.blackjack_bet_amount = (self.blackjack_bet_amount + 10).min(MAX_BLACKJACK_BET);
                Vec::new()
            }
            KeyCode::Down | KeyCode::Char('-') if !is_player_turn => {
                self.blackjack_bet_amount = (self.blackjack_bet_amount - 10).max(MIN_BLACKJACK_BET);
                Vec::new()
            }
            KeyCode::Enter | KeyCode::Char('d') | KeyCode::Char('D') if !is_player_turn => {
                vec![AppEffect::SendWs(ClientMessage::CasinoBet {
                    amount: self.blackjack_bet_amount,
                })]
            }
            KeyCode::Char('t') | KeyCode::Char('T') if !is_player_turn => {
                vec![AppEffect::SendWs(ClientMessage::CasinoTopUp)]
            }
            _ => Vec::new(),
        }
    }

    fn key_arcade_2048(&mut self, key: KeyEvent) -> Vec<AppEffect> {
        let dir = match key.code {
            KeyCode::Esc => {
                self.focus = FocusMode::World;
                return Vec::new();
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                return vec![AppEffect::SendWs(ClientMessage::ArcadeStart {
                    game: ArcadeGame::Game2048,
                    preset: None,
                })];
            }
            KeyCode::Char('l') | KeyCode::Char('L') => {
                self.leaderboard_game = ArcadeGame::Game2048;
                self.focus = FocusMode::Leaderboard;
                return vec![AppEffect::FetchLeaderboard {
                    game: ArcadeGame::Game2048,
                    preset: self.ms_preset,
                }];
            }
            KeyCode::Up | KeyCode::Char('w') | KeyCode::Char('W') => Dir::Up,
            KeyCode::Down | KeyCode::Char('s') | KeyCode::Char('S') => Dir::Down,
            KeyCode::Left | KeyCode::Char('a') | KeyCode::Char('A') => Dir::Left,
            KeyCode::Right | KeyCode::Char('d') | KeyCode::Char('D') => Dir::Right,
            _ => return Vec::new(),
        };

        vec![AppEffect::SendWs(ClientMessage::ArcadeAction {
            game: ArcadeGame::Game2048,
            action: ArcadeAction::Slide { dir },
        })]
    }

    fn key_arcade_minesweeper(&mut self, key: KeyEvent) -> Vec<AppEffect> {
        let (w, h, _) = self.ms_preset.dims();
        match key.code {
            KeyCode::Esc => {
                self.focus = FocusMode::World;
                Vec::new()
            }
            KeyCode::Up | KeyCode::Char('w') | KeyCode::Char('W') => {
                self.ms_cursor.1 = self.ms_cursor.1.saturating_sub(1);
                Vec::new()
            }
            KeyCode::Down | KeyCode::Char('s') | KeyCode::Char('S') => {
                self.ms_cursor.1 = (self.ms_cursor.1 + 1).min(h.saturating_sub(1));
                Vec::new()
            }
            KeyCode::Left | KeyCode::Char('a') | KeyCode::Char('A') => {
                self.ms_cursor.0 = self.ms_cursor.0.saturating_sub(1);
                Vec::new()
            }
            KeyCode::Right | KeyCode::Char('d') | KeyCode::Char('D') => {
                self.ms_cursor.0 = (self.ms_cursor.0 + 1).min(w.saturating_sub(1));
                Vec::new()
            }
            KeyCode::Char(' ') | KeyCode::Enter => {
                vec![AppEffect::SendWs(ClientMessage::ArcadeAction {
                    game: ArcadeGame::Minesweeper,
                    action: ArcadeAction::Reveal {
                        x: self.ms_cursor.0,
                        y: self.ms_cursor.1,
                    },
                })]
            }
            KeyCode::Char('f') | KeyCode::Char('F') => {
                vec![AppEffect::SendWs(ClientMessage::ArcadeAction {
                    game: ArcadeGame::Minesweeper,
                    action: ArcadeAction::Flag {
                        x: self.ms_cursor.0,
                        y: self.ms_cursor.1,
                    },
                })]
            }
            KeyCode::Char('c') | KeyCode::Char('C') => {
                vec![AppEffect::SendWs(ClientMessage::ArcadeAction {
                    game: ArcadeGame::Minesweeper,
                    action: ArcadeAction::Chord {
                        x: self.ms_cursor.0,
                        y: self.ms_cursor.1,
                    },
                })]
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                vec![AppEffect::SendWs(ClientMessage::ArcadeStart {
                    game: ArcadeGame::Minesweeper,
                    preset: Some(self.ms_preset),
                })]
            }
            KeyCode::Char('m') | KeyCode::Char('M') => {
                self.ms_preset = match self.ms_preset {
                    MinesweeperPreset::Small => MinesweeperPreset::Medium,
                    MinesweeperPreset::Medium => MinesweeperPreset::Small,
                };
                self.ms_cursor = (0, 0);
                vec![AppEffect::SendWs(ClientMessage::ArcadeStart {
                    game: ArcadeGame::Minesweeper,
                    preset: Some(self.ms_preset),
                })]
            }
            KeyCode::Char('l') | KeyCode::Char('L') => {
                self.leaderboard_game = ArcadeGame::Minesweeper;
                self.focus = FocusMode::Leaderboard;
                vec![AppEffect::FetchLeaderboard {
                    game: ArcadeGame::Minesweeper,
                    preset: self.ms_preset,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn key_leaderboard(&mut self, key: KeyEvent) -> Vec<AppEffect> {
        match key.code {
            KeyCode::Esc => {
                self.focus = FocusMode::World;
                Vec::new()
            }
            KeyCode::Tab => {
                self.leaderboard_game = match self.leaderboard_game {
                    ArcadeGame::Game2048 => ArcadeGame::Minesweeper,
                    ArcadeGame::Minesweeper => ArcadeGame::Game2048,
                };
                vec![AppEffect::FetchLeaderboard {
                    game: self.leaderboard_game,
                    preset: self.ms_preset,
                }]
            }
            KeyCode::Char('r') | KeyCode::Char('R') => vec![AppEffect::FetchLeaderboard {
                game: self.leaderboard_game,
                preset: self.ms_preset,
            }],
            _ => Vec::new(),
        }
    }

    fn key_bbs(&mut self, key: KeyEvent) -> Vec<AppEffect> {
        match key.code {
            KeyCode::Esc => {
                self.focus = FocusMode::World;
                Vec::new()
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.bbs_selected = self.bbs_selected.saturating_sub(1);
                Vec::new()
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.bbs_posts.is_empty() {
                    self.bbs_selected = (self.bbs_selected + 1).min(self.bbs_posts.len() - 1);
                }
                Vec::new()
            }
            KeyCode::Char('r') | KeyCode::Char('R') => vec![AppEffect::FetchBbs],
            KeyCode::Char('n') | KeyCode::Char('N') => {
                self.bbs_compose_title.clear();
                self.bbs_compose_body.clear();
                self.bbs_compose_field = BbsField::Title;
                self.focus = FocusMode::BbsCompose;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn key_bbs_compose(&mut self, key: KeyEvent) -> Vec<AppEffect> {
        match key.code {
            KeyCode::Esc => {
                self.focus = FocusMode::Bbs;
                Vec::new()
            }
            KeyCode::Tab => {
                self.bbs_compose_field = match self.bbs_compose_field {
                    BbsField::Title => BbsField::Body,
                    BbsField::Body => BbsField::Title,
                };
                Vec::new()
            }
            KeyCode::Enter => match self.bbs_compose_field {
                BbsField::Title => {
                    self.bbs_compose_field = BbsField::Body;
                    Vec::new()
                }
                BbsField::Body => {
                    let title = self.bbs_compose_title.trim().to_owned();
                    let body = self.bbs_compose_body.trim().to_owned();
                    if title.is_empty() || body.is_empty() {
                        self.status_banner = Some("Title and body cannot be empty.".to_owned());
                        return Vec::new();
                    }
                    self.focus = FocusMode::Bbs;
                    vec![AppEffect::CreateBbsPost { title, body }]
                }
            },
            KeyCode::Backspace => {
                match self.bbs_compose_field {
                    BbsField::Title => {
                        self.bbs_compose_title.pop();
                    }
                    BbsField::Body => {
                        self.bbs_compose_body.pop();
                    }
                }
                Vec::new()
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                match self.bbs_compose_field {
                    BbsField::Title if self.bbs_compose_title.chars().count() < 80 => {
                        self.bbs_compose_title.push(c);
                    }
                    BbsField::Body if self.bbs_compose_body.chars().count() < 1000 => {
                        self.bbs_compose_body.push(c);
                    }
                    _ => {}
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn push_chat(&mut self, msg: ChatMessage) {
        if self.chat.len() == MAX_LOCAL_CHAT_HISTORY {
            self.chat.pop_front();
        }
        self.chat.push_back(msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn chat_input_does_not_fire_global_shortcuts() {
        let mut app = App::new(false, false, false);
        let now = Instant::now();
        app.handle_key(press(KeyCode::Enter), now);
        assert_eq!(app.focus, FocusMode::ChatInput);

        // Typing 'q' or 'b' edits text instead of quitting or opening blackjack
        let effects = app.handle_key(press(KeyCode::Char('q')), now);
        assert!(effects.is_empty());
        app.handle_key(press(KeyCode::Char('b')), now);
        assert_eq!(app.chat_input, "qb");
        assert_eq!(app.focus, FocusMode::ChatInput);

        // Tab toggles proximity mode, Enter submits
        app.handle_key(press(KeyCode::Tab), now);
        assert_eq!(app.chat_channel, ChatChannel::Proximity);
        let effects = app.handle_key(press(KeyCode::Enter), now);
        assert_eq!(
            effects,
            vec![AppEffect::SendWs(ClientMessage::Chat {
                channel: ChatChannel::Proximity,
                text: "qb".to_owned(),
            })]
        );
        assert_eq!(app.focus, FocusMode::World);
    }

    #[test]
    fn handle_prompt_validates_and_emits_claim_effect() {
        let mut app = App::new(true, false, false);
        let now = Instant::now();
        for ch in "kenny".chars() {
            app.handle_key(press(KeyCode::Char(ch)), now);
        }
        let effects = app.handle_key(press(KeyCode::Enter), now);
        assert_eq!(effects, vec![AppEffect::ClaimHandle("kenny".to_owned())]);
    }
}

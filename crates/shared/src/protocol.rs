//! Wire protocol definitions shared by `tu` (client/hook) and `tu-server`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::MAX_FRAME_BYTES;

/// Wire serialization / deserialization error.
#[derive(Debug, Error)]
pub enum WireError {
    #[error("frame exceeds maximum size of {MAX_FRAME_BYTES} bytes (got {0})")]
    FrameTooLarge(usize),
    #[error("failed to encode msgpack frame: {0}")]
    Encode(#[from] rmp_serde::encode::Error),
    #[error("failed to decode msgpack frame: {0}")]
    Decode(#[from] rmp_serde::decode::Error),
}

/// Encode any serializable wire message as compact MessagePack bytes.
pub fn encode_msgpack<T: Serialize>(msg: &T) -> Result<Vec<u8>, WireError> {
    let bytes = rmp_serde::to_vec_named(msg)?;
    Ok(bytes)
}

/// Decode a MessagePack frame while enforcing `MAX_FRAME_BYTES`.
pub fn decode_msgpack<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, WireError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(WireError::FrameTooLarge(bytes.len()));
    }
    let value = rmp_serde::from_slice(bytes)?;
    Ok(value)
}

/// Stable room identifiers in Phase 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomId {
    Plaza,
    Casino,
    Arcade,
    Clubhouse,
}

impl RoomId {
    /// All rooms shipped in Phase 1.
    pub const ALL: [Self; 4] = [Self::Plaza, Self::Casino, Self::Arcade, Self::Clubhouse];

    /// Canonical string identifier matching map JSON files.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Plaza => "plaza",
            Self::Casino => "casino",
            Self::Arcade => "arcade",
            Self::Clubhouse => "clubhouse",
        }
    }

    /// Parse from canonical room string.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "plaza" => Some(Self::Plaza),
            "casino" => Some(Self::Casino),
            "arcade" => Some(Self::Arcade),
            "clubhouse" => Some(Self::Clubhouse),
            _ => None,
        }
    }

    /// Human-readable title for the TUI header.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Plaza => "PLAZA",
            Self::Casino => "CASINO",
            Self::Arcade => "ARCADE",
            Self::Clubhouse => "CLUBHOUSE",
        }
    }
}

/// Four-way cardinal movement / facing direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    /// Delta `(dx, dy)` in integer tile coordinates (origin top-left).
    pub const fn delta(self) -> (i32, i32) {
        match self {
            Self::Up => (0, -1),
            Self::Down => (0, 1),
            Self::Left => (-1, 0),
            Self::Right => (1, 0),
        }
    }
}

/// Integer tile grid coordinate (origin at top-left, x right, y down).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
}

impl Pos {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Return the adjacent position in direction `dir`.
    pub const fn step(self, dir: Dir) -> Self {
        let (dx, dy) = dir.delta();
        Self {
            x: self.x + dx,
            y: self.y + dy,
        }
    }
}

/// Coarse agent presence activity (ADR-005 / ADR-009).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    Working,
    Blocked,
    #[default]
    Idle,
    Done,
    Error,
    Off,
}

impl Activity {
    /// Compact symbol paired with color so status survives monochrome / `NO_COLOR`.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Working => "*",
            Self::Blocked => "?",
            Self::Done => "✓",
            Self::Error => "!",
            Self::Idle | Self::Off => "·",
        }
    }

    /// Short human-readable label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Idle => "idle",
            Self::Done => "done",
            Self::Error => "error",
            Self::Off => "off",
        }
    }

    /// Map to OSC 7501 Program Status Protocol `state` value.
    pub const fn osc_7501_state(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Done => "finished",
            Self::Error => "failed",
            Self::Idle | Self::Off => "idle",
        }
    }

    /// Whether this activity is transient and should decay to `idle` quickly.
    pub const fn is_transient(self) -> bool {
        matches!(self, Self::Done | Self::Error)
    }
}

/// Text-only chat channel (ADR-017).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatChannel {
    /// Visible to everyone in the current room; last 50 persisted in SQLite.
    Room,
    /// Ephemeral; delivered only to players within Chebyshev distance <= 6 tiles.
    Proximity,
}

/// A single text chat message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub from: String,
    pub channel: ChatChannel,
    pub text: String,
    /// Unix timestamp in seconds.
    pub at: i64,
}

/// Interactive station types placed on room maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractableKind {
    Blackjack,
    #[serde(rename = "arcade_2048")]
    Arcade2048,
    ArcadeMinesweeper,
    ArcadeLeaderboard,
    Bbs,
}

/// An interactive station descriptor sent in the map snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InteractableDto {
    pub x: i32,
    pub y: i32,
    pub kind: InteractableKind,
    pub label: String,
}

/// A portal tile descriptor sent in the map snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalDto {
    pub x: i32,
    pub y: i32,
    pub room: RoomId,
    pub spawn: String,
}

/// Map payload transmitted to clients in `ServerMessage::Welcome`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSnapshot {
    pub id: RoomId,
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub visuals: Vec<String>,
    pub interactables: Vec<InteractableDto>,
    pub portals: Vec<PortalDto>,
}

/// Authenticated user summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub handle: String,
    pub balance: i64,
}

/// Player state inside a room roster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub id: String,
    pub handle: String,
    pub x: i32,
    pub y: i32,
    pub facing: Dir,
    pub activity: Activity,
}

// ---------------------------------------------------------------------------
// Casino (Blackjack) DTOs
// ---------------------------------------------------------------------------

/// Playing card rank & suit for Blackjack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub rank: u8, // 1 = Ace, 2..=10, 11 = J, 12 = Q, 13 = K
    pub suit: Suit,
}

impl Card {
    /// Human-readable short display (e.g. `A♠`, `10♥`, `K♦`).
    pub fn display(self) -> String {
        let rank_str = match self.rank {
            1 => "A",
            2 => "2",
            3 => "3",
            4 => "4",
            5 => "5",
            6 => "6",
            7 => "7",
            8 => "8",
            9 => "9",
            10 => "10",
            11 => "J",
            12 => "Q",
            13 => "K",
            _ => "?",
        };
        format!("{rank_str}{}", self.suit.symbol())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Suit {
    Spades,
    Hearts,
    Diamonds,
    Clubs,
}

impl Suit {
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Spades => "♠",
            Self::Hearts => "♥",
            Self::Diamonds => "♦",
            Self::Clubs => "♣",
        }
    }
}

/// Blackjack round lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlackjackStatus {
    Idle,
    PlayerTurn,
    Blackjack,
    PlayerWin,
    DealerWin,
    Push,
    Bust,
}

/// Authoritative Blackjack table snapshot sent to the active player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlackjackSnapshot {
    pub status: BlackjackStatus,
    pub bet: i64,
    pub balance: i64,
    pub player_cards: Vec<Card>,
    pub player_total: u8,
    /// Only visible dealer cards (hole card omitted while `PlayerTurn`).
    pub dealer_cards: Vec<Card>,
    pub dealer_hidden_count: u8,
    pub dealer_total: u8,
    /// Net credit delta from the last settled round (`0` while active).
    pub last_delta: i64,
    pub message: Option<String>,
}

// ---------------------------------------------------------------------------
// Arcade (2048 & Minesweeper) DTOs
// ---------------------------------------------------------------------------

/// Arcade game identifiers in Phase 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArcadeGame {
    #[serde(rename = "2048")]
    Game2048,
    Minesweeper,
}

impl ArcadeGame {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Game2048 => "2048",
            Self::Minesweeper => "minesweeper",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "2048" => Some(Self::Game2048),
            "minesweeper" => Some(Self::Minesweeper),
            _ => None,
        }
    }
}

/// Minesweeper board presets (`small` fits narrow panes; `medium` fits world mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MinesweeperPreset {
    #[default]
    Small,
    Medium,
}

impl MinesweeperPreset {
    pub const fn dims(self) -> (usize, usize, usize) {
        match self {
            Self::Small => (9, 9, 10),
            Self::Medium => (16, 16, 40),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            _ => None,
        }
    }
}

/// Client action sent to an active Arcade run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArcadeAction {
    Slide { dir: Dir },
    Reveal { x: usize, y: usize },
    Flag { x: usize, y: usize },
    Chord { x: usize, y: usize },
}

/// Visibility state of one Minesweeper cell (fog-of-war enforced server-side).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MineCellView {
    Hidden,
    Flagged,
    Revealed(u8),
    Mine,
    ExplodedMine,
}

/// Arcade run outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArcadeRunStatus {
    Playing,
    Won,
    Lost,
}

/// Authoritative Arcade board snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "game", rename_all = "snake_case")]
pub enum ArcadeSnapshot {
    #[serde(rename = "2048")]
    Game2048 {
        grid: [[u32; 4]; 4],
        score: u32,
        best_score: u32,
        reached_2048: bool,
        status: ArcadeRunStatus,
    },
    Minesweeper {
        preset: MinesweeperPreset,
        width: usize,
        height: usize,
        mines_total: usize,
        flags_placed: usize,
        moves: u32,
        cells: Vec<MineCellView>,
        status: ArcadeRunStatus,
        best_moves: Option<u32>,
    },
}

// ---------------------------------------------------------------------------
// WebSocket Wire Messages
// ---------------------------------------------------------------------------

/// Client -> Server WebSocket frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello {
        token: String,
        version: u16,
    },
    Join {
        room: RoomId,
        #[serde(default)]
        spawn: Option<String>,
    },
    Move {
        seq: u64,
        dir: Dir,
    },
    Chat {
        channel: ChatChannel,
        text: String,
    },
    Interact,
    CasinoBet {
        amount: i64,
    },
    CasinoHit,
    CasinoStand,
    CasinoTopUp,
    ArcadeStart {
        game: ArcadeGame,
        #[serde(default)]
        preset: Option<MinesweeperPreset>,
    },
    ArcadeAction {
        game: ArcadeGame,
        action: ArcadeAction,
    },
    Activity {
        state: Activity,
    },
    Ping {
        t: u64,
    },
}

/// Server -> Client WebSocket frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    HelloOk {
        you: UserProfile,
    },
    Unauthorized {
        reason: String,
    },
    Welcome {
        room: RoomId,
        map: Box<MapSnapshot>,
        you: UserProfile,
        players: Vec<PlayerSnapshot>,
        chat_tail: Vec<ChatMessage>,
    },
    PlayerJoined {
        player: PlayerSnapshot,
    },
    PlayerLeft {
        id: String,
    },
    Moved {
        id: String,
        x: i32,
        y: i32,
        facing: Dir,
    },
    Activity {
        id: String,
        state: Activity,
    },
    Chat {
        message: ChatMessage,
    },
    Transition {
        room: RoomId,
        spawn: String,
    },
    Interacted {
        kind: InteractableKind,
        label: String,
    },
    CasinoState {
        state: Box<BlackjackSnapshot>,
    },
    ArcadeState {
        state: Box<ArcadeSnapshot>,
    },
    Pong {
        t: u64,
    },
    Error {
        code: String,
        message: String,
    },
}

// ---------------------------------------------------------------------------
// Local IPC (tu hook -> tu client)
// ---------------------------------------------------------------------------

/// Single-line JSON message written by `tu hook` to the local presence socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceIpcEvent {
    pub activity: Activity,
}

// ---------------------------------------------------------------------------
// HTTP API DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimHandleRequest {
    pub handle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimHandleResponse {
    pub token: String,
    pub user: UserProfile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BbsPostDto {
    pub id: i64,
    pub author: String,
    pub title: String,
    pub body: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateBbsPostRequest {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaderboardEntryDto {
    pub handle: String,
    pub score: i64,
    pub achieved_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaderboardResponse {
    pub game: ArcadeGame,
    pub variant: String,
    pub entries: Vec<LeaderboardEntryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub ok: bool,
    pub rooms: usize,
    pub players: usize,
    pub uptime_secs: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msgpack_roundtrip_client_and_server_messages() {
        let client_msg = ClientMessage::Chat {
            channel: ChatChannel::Proximity,
            text: "hello nearby".to_owned(),
        };
        let encoded = encode_msgpack(&client_msg).expect("encode client msg");
        let decoded: ClientMessage = decode_msgpack(&encoded).expect("decode client msg");
        assert_eq!(decoded, client_msg);

        let server_msg = ServerMessage::Moved {
            id: "u1".to_owned(),
            x: 10,
            y: 12,
            facing: Dir::Right,
        };
        let encoded = encode_msgpack(&server_msg).expect("encode server msg");
        let decoded: ServerMessage = decode_msgpack(&encoded).expect("decode server msg");
        assert_eq!(decoded, server_msg);
    }

    #[test]
    fn decode_msgpack_rejects_oversized_frames() {
        let huge = vec![0u8; MAX_FRAME_BYTES + 1];
        let err = decode_msgpack::<ClientMessage>(&huge).unwrap_err();
        assert!(matches!(err, WireError::FrameTooLarge(n) if n == MAX_FRAME_BYTES + 1));
    }

    #[test]
    fn activity_osc_7501_mapping_matches_spec() {
        assert_eq!(Activity::Working.osc_7501_state(), "working");
        assert_eq!(Activity::Blocked.osc_7501_state(), "blocked");
        assert_eq!(Activity::Done.osc_7501_state(), "finished");
        assert_eq!(Activity::Error.osc_7501_state(), "failed");
        assert_eq!(Activity::Idle.osc_7501_state(), "idle");
        assert_eq!(Activity::Off.osc_7501_state(), "idle");
    }
}

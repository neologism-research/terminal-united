//! Shared wire types, domain constants, and input validation for Terminal United.

pub mod protocol;
pub mod validation;

pub use protocol::*;
pub use validation::*;

/// Current wire protocol version.
pub const PROTOCOL_VERSION: u16 = 1;

/// Maximum incoming WebSocket frame size in bytes (8 KiB).
pub const MAX_FRAME_BYTES: usize = 8 * 1024;

/// Maximum chat message length in Unicode scalar values.
pub const MAX_CHAT_CHARS: usize = 200;

/// Maximum room chat history lines persisted and replayed on join.
pub const ROOM_CHAT_TAIL_LIMIT: usize = 50;

/// Chebyshev radius (in tiles) for text-only proximity chat.
pub const PROXIMITY_CHAT_RADIUS: i32 = 6;

/// Default wallet balance granted to newly claimed handles.
pub const DEFAULT_WALLET_BALANCE: i64 = 500;

/// Minimum and maximum Blackjack wager in credits.
pub const MIN_BLACKJACK_BET: i64 = 10;
pub const MAX_BLACKJACK_BET: i64 = 500;

/// Free bailout credit balance when a player hits 0 with no active hand.
pub const BAILOUT_CREDIT_BALANCE: i64 = 100;

/// Bailout cooldown in seconds (10 minutes).
pub const BAILOUT_COOLDOWN_SECS: i64 = 600;

/// Presence TTL in seconds before a non-idle activity decays to `idle` (10 minutes).
pub const PRESENCE_TTL_SECS: u64 = 600;

/// Transient activity display duration in seconds (`done` / `error` -> `idle`).
pub const TRANSIENT_ACTIVITY_SECS: u64 = 8;

/// Maximum tile steps per second per connection.
pub const MAX_STEPS_PER_SEC: u32 = 10;

/// Maximum chat messages per 10-second window per connection.
pub const MAX_CHAT_PER_10_SECS: u32 = 5;

/// Maximum concurrent WebSocket connections per account.
pub const MAX_CONNECTIONS_PER_ACCOUNT: usize = 2;

/// Maximum BBS post title length in Unicode scalar values.
pub const MAX_BBS_TITLE_CHARS: usize = 80;

/// Maximum BBS post body length in Unicode scalar values.
pub const MAX_BBS_BODY_CHARS: usize = 1000;

/// Maximum BBS posts returned per fetch.
pub const BBS_LIST_LIMIT: i64 = 50;

---
title: Minigames & economy
description: Phase 1 casino and arcade minigames, turn-based design, credit economy, and leaderboards.
---

Minigames are what keep the world alive when the room is quiet (ADR-008). Every
Phase 1 minigame follows four hard rules:

1. **Turn-based and interruptible.** Agent waits end unpredictably. If your
   build finishes or your agent blocks mid-game, you can drop the pane
   immediately with no timer killing your run.
2. **Complete solo.** Every game is fun with zero other players online; presence
   and spectators are additive.
3. **Pane-viable.** Each game has a compact presentation that remains playable
   in a narrow split (`~36×16` cells) and expands cleanly in world mode.
4. **Server-authoritative.** RNG, validation, credit settlement, and high scores
   live on the server so outcomes and leaderboards cannot be forged.

## Casino — Blackjack

Located in the **Casino** room (`plaza ──C──► casino`), reachable by walking to
a blackjack table and pressing `interact` (or via the pane-mode shortcut `B`).

### Rules

- Standard infinite-shoe (or freshly shuffled 6-deck) dealer blackjack, one
  player vs. the dealer.
- Cards are drawn server-side from a CSPRNG.
- **Round flow:**
  1. Player sends `casino_bet { amount }` (`MIN_BET = 10`, `MAX_BET = 500`,
     integer credits, `amount <= wallet_balance`).
  2. Server reserves the wager atomically in SQLite, deals 2 cards to the player
     and 2 cards to the dealer (one face up, one hidden), and replies with
     `casino_state`.
  3. On natural 21 (blackjack), the round settles immediately (`3:2` payout,
     rounded down; push if dealer also has natural 21).
  4. Otherwise the player chooses `casino_hit` or `casino_stand` until they
     stand, reach 21, or bust (> 21).
  5. When the player stands, the dealer reveals the hole card and **hits on soft
     17** (stands on hard 17+).
  6. Server settles the round (`win` = `+2×bet` returned, `push` = `+bet`
     returned, `lose` = `0` returned), persists the updated balance in SQLite,
     and emits the final `casino_state`.
- **Disconnect handling.** Active hands live in room memory for the player's
  account. If a client disconnects mid-hand (e.g. during a deploy or network
  blip), reconnecting resumes the hand; if the server restarts, any uncommitted
  in-memory hand is refunded cleanly or settled before shutdown. (To keep
  restarts trivial, reserving the bet only on settlement — or refunding on
  timeout/SIGTERM — ensures credits are never silently lost; the exact invariant
  is: *wallet deduction and settlement are atomic per completed round, and a
  player can have at most one open hand at a time*.)

### Credit economy

Credits are a lightweight social toy, not a real-money or grind economy:

- **Starting balance:** `500` credits on account creation.
- **Bailout floor:** If a player's balance hits `0` with no active hand, a
  `top_up` action (or automatic refill at the table) restores them to `100`
  credits once per cooldown window (e.g. 10 minutes), so nobody is ever locked
  out of playing while waiting on a build.
- **Persistence:** `wallet_balance` lives on the user row in SQLite; the server
  never trusts a balance reported by the client.

## Arcade — 2048 & Minesweeper

Located in the **Arcade** room (`plaza ──A──► arcade`), where players walk up to
a cabinet and press `interact` to start a run (or open from the pane-mode
minigame menu). Arcade games do not wager credits — they compete on
server-verified **leaderboards**.

### 2048

- **Board:** Classic `4×4` tile grid — naturally compact, fits effortlessly in a
  narrow terminal pane.
- **Intents:** `arcade_action { game: "2048", move: "up" | "down" | "left" | "right" }`.
- **Authoritative loop:** Server validates the slide, merges tiles, computes the
  score delta, spawns the next tile (`90%` value `2`, `10%` value `4`) on an
  empty cell, checks game-over, and sends `arcade_state`.
- **Scoring:** Standard merge score. Reaching `2048` marks a win, and the player
  may continue endlessly until no legal moves remain.
- **Leaderboard metric:** Highest score (and highest tile reached as tie-breaker).

### Minesweeper

- **Presets:**
  - `small` (`9×9`, 10 mines) — default in **pane mode**.
  - `medium` (`16×16`, 40 mines) — available in **world mode** (or wider panes).
- **Intents:** `arcade_action { game: "minesweeper", op: "reveal" | "flag" | "chord", x, y }`.
- **First-click safety:** Mines are placed server-side *after* the first `reveal`
  so the opening tile (and its immediate neighbours) is always safe.
- **Fog of war:** The server only sends revealed cell counts and player-placed
  flags — unrevealed mine locations never leave the server until the run ends.
- **Leaderboard metric:** Fewest moves / fewest seconds per preset (note: timer
  is tracked for leaderboard tie-breaking only; there is **no** time limit that
  fails a run when you look away at your agent).

### Leaderboards

- Stored in SQLite (`arcade_scores`: `game`, `variant`, `user_id`, `score`,
  `achieved_at`).
- Each Arcade cabinet (and `GET /api/arcade/leaderboard?game=<name>`) shows the
  top 10 all-time runs plus your own personal best.
- Runs are persisted only when a server-authoritative game ends (or reaches a
  win condition), so clients cannot submit arbitrary scores.

## Growth path (post-Phase 1)

Both rooms are structured as thin registries over a shared `Minigame` trait:

- **More Casino games** (Slots, High-Low / Dice, Video Poker) plug into the
  existing wallet repository and `CasinoRoom` tables without changing auth or
  room networking.
- **More Arcade games** (Snake, Block Drop, Typing duels) add a new game module
  and leaderboard key without touching the plaza or presence layer.

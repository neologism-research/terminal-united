---
title: Networking
description: Transport, rooms, movement, and how clients and the server stay in sync.
---

## Model

Server-authoritative, event-driven, room-scoped.

- **No client prediction.** Movement is one tile per intent, so a regional round
  trip (10–60 ms) is below the threshold where prediction helps and far below
  the cost of reconciling it.
- **No fixed simulation tick for movement.** The server validates each input and
  broadcasts the resulting delta immediately. A 1 Hz housekeeping timer handles
  presence TTL, ambient effects, and scheduled events only.
- **Every room is an actor.** A Tokio task owns the room's state and is addressed
  by a channel. No shared mutable state, no locks on the hot path, no
  cross-room races by construction.

This is deliberately the simplest netcode that can still be correct. For a
hangout where the interesting thing is other people, predictable and cheat-proof
beats responsive-but-complex.

## Transport

| Concern | Choice |
| --- | --- |
| Protocol | WebSocket, binary frames |
| Encoding | MessagePack via `serde` (text frames accepted only as a debug mode) |
| Endpoint | `wss://<host>/ws` |
| Auth | First frame is `hello { token, version }` — never a URL parameter, so tokens never reach proxy logs |
| Heartbeat | WS ping every 15 s; a connection with no traffic for 45 s is dropped |

## Handshake

```text
client                          server
  │  ── hello { token, version } ──►
  │  ◄── hello_ok { you } / unauthorized { reason } ──
  │  ── join { room } ──►
  │  ◄── welcome { room, map, you, players[], chat_tail[] } ──
```

`hello` authenticates the opaque session token (obtained via
`POST /api/auth/claim` on first run; see
[Chat & identity](/architecture/chat-and-identity/#first-run-identity--auth)) and
returns `hello_ok { you }` (or `unauthorized { reason }` and closes). `join`
enters a room and returns a full `welcome` snapshot (map, player record,
roster, and room chat tail). There is no separate "lobby" state — once
authenticated, you join straight into a room.

## Rooms

- A room is an isolated simulation: its own map instance, state, and broadcast
  set. Phase 1 ships four rooms: `plaza`, `casino`, `arcade`, and `clubhouse`.
- **The plaza is never disposed**, regardless of player count. It is what makes
  the world feel permanent (ADR-007).
- Rooms are **shardable by design**: room IDs are stable and a registry maps
  room → owning process. Phase 1 runs every room in one process; the shape does
  not change if that stops being true.
- **Transitions** are room switches, not teleports within one simulation. The
  server sends `transition { room, spawn }`, the client joins the target room,
  and the old room removes the player.

## Movement

The client sends intents; it never sends a position.

```text
client ── move { seq, dir } ──► server
                                 ├─ seq ≤ last_seq?  drop
                                 ├─ token bucket empty?  drop
                                 ├─ target tile walkable?  else drop
                                 ├─ apply x/y/facing
                                 ├─ portal tile?  emit transition
                                 └─ broadcast moved { id, x, y, facing }
```

- `seq` is monotonic per connection; duplicates and replays are dropped.
- A token bucket caps steps per second per connection, so held keys and scripts
  cannot outrun the server.
- The client repeats held keys at the same cap, so it never generates
  guaranteed-rejected traffic.
- **Players may share a tile.** It removes contention in a social space and
  avoids a whole class of blocking bugs. Collision is against terrain only.
- **Anti-cheat is structural:** the client has no way to assert a position. The
  worst a modified client can do is send `move` quickly, which the bucket caps.

## Messages

Client → server:

| Message | Fields | Notes |
| --- | --- | --- |
| `hello` | `token`, `version` | First frame; authenticates the connection. |
| `join` | `room`, `spawn?` | Idempotent per connection; `spawn` is validated against the room map. |
| `move` | `seq`, `dir` | `up`/`down`/`left`/`right`. |
| `chat` | `channel`, `text` | Text-only: `room` or `proximity` (≤ 6 tiles); max 200 UTF-8 chars. |
| `interact` | — | Use the adjacent blackjack table, arcade cabinet, or BBS terminal. |
| `casino_bet` | `amount` | Start a Blackjack hand (Casino room). |
| `casino_hit` / `casino_stand` | — | Interactive Blackjack turn actions. |
| `casino_top_up` | — | Claim bailout credits when balance is 0 with no active hand. |
| `arcade_start` | `game`, `variant?` | Start a `2048` or `minesweeper` (`small` / `medium`) run. |
| `arcade_action` | `game`, `action` | Slide direction (`2048`) or `reveal`/`flag`/`chord` + `(x, y)` (`minesweeper`). |
| `activity` | `state` | Sent by the client, sourced from `tu hook` (see below). |
| `ping` | `t` | Mirrored as `pong`. |

Server → client:

| Message | Fields | Notes |
| --- | --- | --- |
| `hello_ok` | `you` | Auth succeeded; client may now send `join`. |
| `unauthorized` | `reason` | Auth failed; server closes the socket. |
| `welcome` | `room`, `map`, `you`, `players[]`, `chat_tail[]` | Full room snapshot on `join`. |
| `player_joined` / `player_left` | `player` / `id` | Roster deltas. |
| `moved` | `id`, `x`, `y`, `facing` | Sent to everyone in the room, including the mover. |
| `activity` | `id`, `state` | Coarse presence only. |
| `chat` | `from`, `channel`, `text`, `at` | Delivered room-wide (`room`) or within radius (`proximity`). |
| `transition` | `room`, `spawn` | Portal crossed. |
| `casino_state` | `hand`, `dealer`, `bet`, `status`, `balance` | Authoritative Blackjack state and updated wallet balance. |
| `arcade_state` | `game`, `board`, `score`, `status`, `best?` | Authoritative 2048 or Minesweeper board snapshot. |
| `pong` | `t` | Mirrors client `ping`. |
| `error` | `code`, `message` | Non-fatal, connection survives. |

## Presence path: local IPC, not HTTP

Earlier drafts had the hook `POST` to the server. That is now rejected: it
requires the hook to hold a token, exposes a public write endpoint, and pays a
network round trip for a signal that originates on the same machine.

The revised path:

```text
agent ── hook ──► unix socket ──► tu (client) ──WS──► server ──► room
```

1. The running `tu` client listens on `$XDG_RUNTIME_DIR/tu/presence.sock`
   (mode 0600; a localhost TCP port only on platforms without unix sockets).
2. `tu hook --agent <name>` reads the hook payload, reduces it to one activity
   value, writes a single line to that socket, and exits 0.
3. If the socket is missing or refused — the client is not running — the hook
   still exits 0 and does nothing. **A hook must never fail the agent.**
4. The client forwards `activity { state }` over its existing socket, and the
   server updates the room.

Presence is therefore room-scoped and connection-scoped by construction: no
avatar exists when the client is not connected, so there is nothing to update.

## Reconnect and resume

Restarts and deploys are made invisible rather than avoided.

- The client reconnects with exponential backoff and jitter (0.5 s → 30 s,
  capped), re-authenticates with the stored token, and re-`join`s the same room.
- The server holds no durable per-client position state, so a reconnect is a
  fresh snapshot. Presence is re-derived from the next hook or reset to `idle`.
- A room that dies with the process is recreated on the next join; the plaza is
  recreated on boot with its recent `room` chat tail hydrated from SQLite.

## Limits and backpressure

| Limit | Value (initial) | Reason |
| --- | --- | --- |
| Frame size | 8 KiB | Chat is 200 chars; nothing legitimate is larger. |
| Steps per second | 10 | Matches realistic key repeat. |
| Chat messages | 5 per 10 s | Prevents chat spam while allowing natural conversation. |
| Connections per account | 2 | One client plus a reconnect overlap. |
| Handshakes per IP | 10/min | Blunt but effective against connection floods. |
| Send queue per client | bounded; drop on overflow | A stalled client must not slow a room. |

## Capacity envelope

One shared vCPU handles this workload comfortably: messages are small, rooms are
idle when nobody moves, and broadcasts are O(players) per event. At 200 players
and 10 events/s that is ~2,000 outbound messages/s — well within a single Tokio
process. Measure before adding processes, Redis, or pub/sub; none of those are
in the Phase 1 design.

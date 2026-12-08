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
| Auth | First frame is `hello { token }` — never a URL parameter, so tokens never reach proxy logs |
| Heartbeat | WS ping every 15 s; a connection with no traffic for 45 s is dropped |

## Handshake

```text
client                          server
  │  ── hello { token, v } ──►
  │  ◄── welcome { you } / unauthorized ──
  │  ── join { room } ──►
  │  ◄── welcome { room, map, players[], chat_tail[] } ──
```

`hello` authenticates; `join` enters a room and returns a full snapshot (map,
roster, chat tail). There is no separate "lobby" state — you are always in
exactly one room.

## Rooms

- A room is an isolated simulation: its own map instance, state, and broadcast
  set.
- **The plaza is never disposed**, regardless of player count. It is what makes
  the world feel permanent (ADR-007).
- Rooms are **shardable by design**: room IDs are stable and a registry maps
  room → owning process. v2.0 runs every room in one process; the shape does not
  change if that stops being true.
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
| `hello` | `token`, `version` | First frame. |
| `join` | `room` | Idempotent per connection. |
| `move` | `seq`, `dir` | `up`/`down`/`left`/`right`. |
| `chat` | `channel`, `text` | `global` or `proximity`; length-capped. |
| `interact` | — | Use the terminal/table you are adjacent to. |
| `bet`, `hit`, `stand` | — | Blackjack only. |
| `activity` | `state` | Sent by the client, sourced from `tu hook` (see below). |
| `ping` | `t` | Mirrored as `pong`. |

Server → client:

| Message | Fields | Notes |
| --- | --- | --- |
| `welcome` | `room`, `map`, `you`, `players[]`, `chat_tail[]` | Full snapshot on join. |
| `player_joined` / `player_left` | `player` / `id` | Roster deltas. |
| `moved` | `id`, `x`, `y`, `facing` | Sent to everyone in the room, including the mover. |
| `activity` | `id`, `state` | Coarse presence only. |
| `chat` | `from`, `channel`, `text`, `at` | Room-scoped. |
| `transition` | `room`, `spawn` | Portal crossed. |
| `casino` | game state | Betting/round results. |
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
- The server holds no durable per-client state, so a reconnect is just a fresh
  snapshot. Presence is re-derived from the next hook or reset to `idle`.
- A room that dies with the process is recreated on the next join; the plaza is
  recreated on boot.

## Limits and backpressure

| Limit | Value (initial) | Reason |
| --- | --- | --- |
| Frame size | 8 KiB | Chat is 200 chars; nothing legitimate is larger. |
| Steps per second | 10 | Matches realistic key repeat. |
| Connections per account | 2 | One client plus a reconnect overlap. |
| Handshakes per IP | 10/min | Blunt but effective against connection floods. |
| Send queue per client | bounded; drop on overflow | A stalled client must not slow a room. |

## Capacity envelope

One shared vCPU handles this workload comfortably: messages are small, rooms are
idle when nobody moves, and broadcasts are O(players) per event. At 200 players
and 10 events/s that is ~2,000 outbound messages/s — well within a single Tokio
process. Measure before adding processes, Redis, or pub/sub; none of those are
in the v2.0 design.

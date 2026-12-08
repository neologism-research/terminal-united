---
title: System architecture
description: The runtime topology, the components, and why the server is authoritative.
---

## Topology

```text
   ┌─────────────────┐   lifecycle hook   ┌──────────────────────────────┐
   │  Agent CLI      │──────────┐         │  Server (single process)     │
   │  Claude / Codex │          ▼         │                              │
   │  opencode / AG  │      tu hook       │  HTTP (axum)                 │
   └────────┬────────┘          │         │   /api/auth/claim            │
            │                   │         │   /api/bbs                   │
            │ (agent pane,      │ local   │   /api/arcade/leaderboard    │
            │  untouched)       │ socket  │   /health                    │
            │                   ▼         │                              │
   ┌────────▼────────┐   ┌──────────────┐ │  Rooms (authoritative)       │
   │  Client TUI     │   │  tu (client) │ │   plaza     (always alive)   │
   │  tu / tu world  │◄──┤  presence    │ │   casino    (blackjack)      │
   │                 │   │  listener    │ │   arcade    (2048/mines)     │
   └────────┬────────┘   └──────────────┘ │   clubhouse (BBS)            │
            │  WebSocket (MessagePack)    │                              │
            └─────────────────────────────┤  SQLite (WAL)                │
                                          └──────────────────────────────┘
```

## Components

### Client (`tu`)

One ratatui terminal app with two layouts:

- **Pane** — chosen automatically from the terminal width. Mini-map, roster with
  per-player activity, room & proximity chat tail, and shortcuts to open a
  minigame (Blackjack, 2048, Minesweeper) full-pane.
- **World** — the full map and room set at fullscreen.

The client only sends intents (move, chat, interact, casino/arcade actions) and
renders published state. It never computes authoritative outcomes. On first run
it prompts once for a handle, claims an opaque session token via HTTP, and saves
it locally (`0600`). It also emits an OSC 7501 status report on connect and on
state change, so terminals that understand the protocol can show presence in
their own chrome.

### Server

A single process exposing both HTTP and a WebSocket transport:

- **HTTP** — instant handle claim (`/api/auth/claim`), Clubhouse BBS
  (`/api/bbs`), arcade leaderboards (`/api/arcade/leaderboard`), and `/health`.
- **Rooms** — authoritative movement, room & text proximity chat, presence, and
  minigames (Casino Blackjack, Arcade 2048 & Minesweeper), one Tokio task per
  room.
- **Store** — accounts, hashed session tokens, wallets, recent room chat,
  arcade high scores, and BBS posts in SQLite (WAL). Presence, proximity chat,
  and room entity state are transient and live in memory, not the database.

### Presence path

Presence never touches the network from the agent's side:

1. The running `tu` client listens on a local unix socket
   (`$XDG_RUNTIME_DIR/tu/presence.sock`).
2. `tu hook` reads the agent's hook payload, reduces it to one activity value,
   writes a single line to that socket, and exits 0. If the client is not
   running, it exits 0 and does nothing.
3. The client forwards `activity { state }` over its existing WebSocket, and the
   server updates the room state.

This keeps the hook free of tokens and network calls, removes a public write
endpoint, and makes presence connection-scoped: no connected client means no
avatar, so there is nothing to report. Details in
[Networking](/architecture/networking/#presence-path-local-ipc-not-http).

## Why the server is authoritative

- **Consistency.** Minigame results, wallets, leaderboards, and presence must
  agree across clients; only one place can own them.
- **Fairness.** Blackjack, 2048 tile spawns, Minesweeper mine placement, and
  any economy cannot be computed on the client.
- **Presence semantics.** Activity is a per-user fact; it should not depend on
  which pane or device is open.
- **Simplicity of the client.** The client stays a renderer plus an input
  source, which is what makes a pane-sized layout feasible.

## Stack (target)

| Layer | Choice | Why |
| --- | --- | --- |
| Language | Rust | Single static binary, no runtime dependency; strong terminal and async ecosystems. |
| Client TUI | ratatui | Immediate-mode rendering with constraint-based layout, so one binary serves both pane and fullscreen widths. |
| Runtime | Tokio | Async runtime shared by the client socket, the HTTP routes, and room tasks. |
| Transport | WebSocket | Room state over one persistent connection; deltas, not polling. |
| HTTP | axum | Handle claim, BBS, leaderboards, and `/health`, in the same process as the rooms. |
| Auth | Opaque session tokens | Instant handle claim on first run, stored locally by `tu` only (`0600`); hashed at rest in SQLite. `tu hook` holds no token. |
| Store | SQLite (WAL) via sqlx | Single-process, zero-ops; a repository layer keeps Postgres as the escape hatch. |
| Serde | serde | Wire types shared between client, server, and hook. |

The exact crates are an implementation decision, not a product one; the
constraints above are what matter.

## Repository shape (target)

A single Cargo workspace:

```text
crates/
  shared/     wire types, presence enum, protocol constants
  map-engine/ map parsing and collision
apps/
  server/     axum + WebSocket rooms, minigames, store
  cli/        tu, tu world, tu hook (one binary, subcommands)
docs/         this site (tooling, not part of the shipped product)
```

The client and hook ship as one binary: `tu` with subcommands. The server is a
separate binary from the same workspace.

## Growth path

The topology is chosen so later work does not force a rewrite:

- New rooms (a dungeon, an arena) are extra room definitions, not new services.
- New casino or arcade minigames are server-side modules with a client screen.
- New terminal integrations are client-side emitters; the server does not care.

## See also

- [Networking](/architecture/networking/) — transport, rooms, movement, presence
  transport, reconnect, and limits.
- [World and maps](/architecture/world/) — the tile grid, map format, camera, and
  portals.
- [Chat & identity](/architecture/chat-and-identity/) — text-only room and
  proximity chat, BBS, and first-run handle claim.
- [Minigames & economy](/architecture/minigames/) — Blackjack, 2048,
  Minesweeper, wallets, and leaderboards.
- [Operations](/operations/) — hosting, deploys, backups, and monitoring.

---
title: System architecture
description: The runtime topology, the components, and why the server is authoritative.
---

## Topology

```text
   ┌─────────────────┐   lifecycle hook    ┌──────────────────────────────┐
   │  Agent CLI      │──────────────┐      │  Server (single process)     │
   │  Claude / Codex │              ▼      │                              │
   │  opencode / AG  │         tu hook ───► │  HTTP                        │
   └────────┬────────┘   coarse state only │   POST /presence             │
            │                              │   auth (sessions)            │
            │ (agent pane, untouched)      │   BBS                        │
            │                              │                              │
   ┌────────▼────────┐   WebSocket          │  Rooms (authoritative)       │
   │  Client TUI     │◄────────────────────►│   plaza  (always alive)      │
   │  tu / tu world  │                      │   casino                     │
   └─────────────────┘                      │   clubhouse                  │
                                            │                              │
                                            │  Store (Postgres)            │
                                            └──────────────────────────────┘
```

## Components

### Client (`tu`)

One ratatui terminal app with two layouts:

- **Pane** — chosen automatically from the terminal width. Mini-map, roster with
  per-player activity, chat tail, and a key to expand a minigame.
- **World** — the full map and room set at fullscreen.

The client only sends intents (move, chat, bet) and renders published state. It
never computes authoritative outcomes. It also emits an OSC 7501 status report
on connect and on state change, so terminals that understand the protocol can
show presence in their own chrome.

### Server

A single process exposing both HTTP and a WebSocket transport:

- **HTTP** — session auth, the BBS, and `POST /presence` for hooks.
- **Rooms** — authoritative movement, chat, presence, and minigames.
- **Store** — accounts, wallets, forum posts. Presence is transient and lives in
  memory, not the database.

### Presence path

Hooks are one-shot processes, so they use HTTP rather than opening a socket:

1. `tu hook` reads the agent's hook payload, reduces it to coarse categories,
   and `POST`s `/presence` with the user's session token.
2. The server updates an in-memory map of `userId → activity`.
3. Every live room that holds that user pushes the change to its state, so
   every client sees the avatar change immediately.

This is deliberately the smallest possible join between the two systems: the
agent's process never talks to a room, and the room never parses agent output.

## Why the server is authoritative

- **Consistency.** Minigame results, wallets, and presence must agree across
  clients; only one place can own them.
- **Fairness.** Blackjack and any economy cannot be computed on the client.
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
| HTTP | axum | Auth, the BBS, and `POST /presence`, in the same process as the rooms. |
| Auth | Session tokens | One identity shared by the client and the hook binary. |
| Store | Postgres via sqlx | Accounts, wallets, and posts. Presence stays in memory, never in the database. |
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
  server/     axum + WebSocket rooms, store
  cli/        tu, tu world, tu hook (one binary, subcommands)
docs/         this site (tooling, not part of the shipped product)
```

The client and hook ship as one binary: `tu` with subcommands. The server is a
separate binary from the same workspace.

## Growth path

The topology is chosen so later work does not force a rewrite:

- New rooms (a dungeon, an arena) are extra room definitions, not new services.
- New minigames are server-side modules with a client screen.
- New terminal integrations are client-side emitters; the server does not care.

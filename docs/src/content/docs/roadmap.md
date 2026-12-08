---
title: Roadmap
description: The Phase 1 slices we intend to build, in order, and what Phase 1 explicitly excludes.
---

Phase 1 delivers the complete v2.0 hangout: **chat room**, **walkable map with
text proximity chat**, **Casino (Blackjack)**, **Arcade (2048 & Minesweeper)**,
**Clubhouse BBS**, and **simple agent presence synergy**.

Work proceeds in thin vertical slices. Each slice ends with something verifiable
end to end, not a layer that is "done" in isolation.

## Slice 0 — Design record (complete)

This site. Vision, architecture, networking, world, chat & identity, minigames,
operations, and ADRs 001–017. No product code.

## Slice 1 — Walking skeleton, identity & chat

The first thing that must be true: two people pick handles, walk around the
same map, see each other, and talk in room and text proximity chat.

- Cargo workspace: `crates/shared`, `crates/map-engine`, `apps/server`,
  `apps/cli`.
- Instant first-run identity: `POST /api/auth/claim`, opaque session token saved
  locally (`0600`), SQLite (WAL) accounts and hashed sessions.
- Map format plus startup validation (border walls, walkable spawns, resolvable
  portals, reachable interactables) covered by tests.
- Server: persistent `plaza` room, `hello` → `hello_ok` and `join` → `welcome`
  handshake, `move` with server-side collision, delta broadcast, and text-only
  `room` (persisted tail) + `proximity` (≤ 6 tiles, ephemeral) chat.
- Client: `ratatui` viewport with a clamped camera, WASD, roster, chat tail,
  and room/proximity chat input.

**Done when** two clients on one machine claim handles, see each other walk,
get blocked by walls, and exchange both room-wide and proximity text messages.

## Slice 2 — Simple agent synergy (presence, end to end)

The riskiest assumption, tested once there is a room to see it in: does an
agent's coarse state actually make the room feel alive?

- Local Unix presence socket (`$XDG_RUNTIME_DIR/tu/presence.sock`) in `tu` plus
  `tu hook --agent <name>` for Claude Code and Codex (their hook configs are
  already in the known shape).
- `activity` on player state (`working`, `blocked`, `idle`, `done`, `error`,
  `off`), room-scoped and ephemeral, with 10-minute TTL to `idle`.
- Activity shown on the roster, as a subtle indicator over the avatar, and
  emitted via OSC 7501 so supporting terminals show presence in their chrome.

**Done when** a second client sees your activity change within a second of the
agent blocking or finishing, without any agent payload leaving your machine.

## Slice 3 — Pane mode, Casino & Arcade minigames

Make the world genuinely fun during solo waits in a narrow split beside an
agent.

- Responsive `ratatui` layout: pane mode (`tu`) and world mode (`tu world`)
  from one binary, plus portal room transitions (`plaza` ↔ `casino` / `arcade`).
- **Casino room — Blackjack:** server-authoritative interactive hit/stand
  against the dealer, SQLite credit wallet (`500` starting credits, `100`
  bailout floor), and compact pane UI.
- **Arcade room — 2048 & Minesweeper:** server-authoritative turn-based runs
  (pane-sized `9×9` and world-sized `16×16` Minesweeper; `4×4` 2048) with
  SQLite high-score leaderboards (`GET /api/arcade/leaderboard`).

**Done when** you can split a pane next to a running agent, play a full hand of
Blackjack or a run of 2048/Minesweeper, pause mid-move when the agent finishes,
and never lose the agent's output.

## Slice 4 — A world worth returning to (production hardening)

- Persistent plaza that survives being empty and replays recent `room` chat on
  boot.
- **Clubhouse room & BBS:** read/post over HTTP (`GET/POST /api/bbs`) from the
  in-world terminal.
- Reconnect with exponential backoff + jitter so a deploy is invisible.
- `/health`, rate limits, external monitoring, Docker Compose + Caddy deploy,
  and a verified SQLite backup/restore drill.

**Done when** the server can be restarted mid-session, clients recover without
losing their place, and the plaza, wallets, leaderboards, and BBS are all
intact.

## Later (post-Phase 1)

- opencode and Antigravity hook/plugin adapters, verified against their docs.
- Additional Casino games (Slots, Roulette / Dice, Video Poker) and Arcade
  games (Snake, Block Drop, Typing duels).
- Optional account recovery (passphrase or SSH-key handle claim).
- Distribution: prebuilt binaries for common platforms, so a Rust toolchain is
  not a prerequisite.
- herdr verification and any portable polish it needs.

## Explicit non-goals for Phase 1

- Agent-driven play (no MCP game tools, no ACP observer).
- Voice chat or audio.
- Offline mode.
- Rex-specific control-API features (layout sync, pane introspection).
- Presence history, streaks, or analytics.
- Progression systems that gate play behind grinding.

## Open questions (implementation polish only — nothing blocks Slice 1)

| Question | Blocks |
| --- | --- |
| Exact event names and payloads for opencode plugins and Antigravity plugin events | Post-Phase 1 adapters |
| Whether `blocked` should be debounced or thresholded | Slice 2 polish |
| Hosting: Hetzner VPS with Docker Compose, or Fly.io with a volume | Slice 4 |
| Diagonal movement: worth it, or does four-direction feel fine? | Slice 1 polish |

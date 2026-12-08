---
title: Roadmap
description: The slices we intend to build, in order, and what v2.0 explicitly excludes.
---

Work proceeds in thin vertical slices. Each slice ends with something verifiable
end to end, not a layer that is "done" in isolation.

## Slice 0 — Design record

This site. Vision, architecture, networking, world, operations, and decisions. No
code.

## Slice 1 — Walking skeleton

The first thing that must be true: two people walk around the same map and see
each other.

- Cargo workspace: `crates/shared`, `crates/map-engine`, `apps/server`,
  `apps/cli`.
- Map format plus startup validation (border walls, walkable spawns, resolvable
  portals) covered by tests.
- Server: one plaza room, `hello`/`join` handshake, snapshot on join, `move`
  with server-side collision, delta broadcast.
- Client: ratatui viewport with a clamped camera, WASD, roster, chat tail.

**Done when** two clients on one machine see each other walk, and a wall blocks
both of them.

## Slice 2 — Presence, end to end

The riskiest assumption, tested once there is a room to see it in: does an
agent's state actually make the room feel alive?

- Presence socket in the client plus `tu hook --agent <name>` for Claude and
  Codex (their hook configs are already in the known shape).
- `activity` on player state, room-scoped and ephemeral, with TTL to `idle`.
- Activity shown on the roster and as a bubble over the avatar.

**Done when** a second client sees your activity change within a second of the
agent blocking or finishing.

## Slice 3 — Pane mode and a playable minigame

- Responsive ratatui layout: pane mode and world mode from one binary.
- Blackjack playable in a narrow split against the dealer.
- Proximity chat.

**Done when** you can split a pane next to a running agent, play a full hand, and
never lose the agent's output.

## Slice 4 — A world worth returning to

- Persistent plaza that survives being empty.
- BBS read/post in the client.
- Reconnect with backoff, so a deploy is not an outage.
- `/health`, external monitoring, and a working backup/restore drill.
- OSC 7501 status so supporting terminals show presence in their chrome.

**Done when** the server can be restarted mid-session, clients recover without
losing their place, and the plaza is still there.

## Later (post v2.0)

- opencode and Antigravity hook/plugin adapters, verified against their docs.
- Additional rooms and minigames.
- Distribution: prebuilt binaries for the common platforms, so a Rust toolchain
  is not a prerequisite.
- herdr verification and any portable polish it needs.

## Explicit non-goals for v2.0

- Agent-driven play (no MCP game tools, no ACP observer).
- Offline mode.
- Rex-specific control-API features (layout sync, pane introspection).
- Presence history, streaks, or analytics.
- Progression systems that gate play behind grinding.

## Open questions

| Question | Blocks |
| --- | --- |
| Exact event names and payloads for opencode plugins and Antigravity plugin events | Slice beyond Claude/Codex |
| Whether `blocked` should be debounced or thresholded | Slice 2 polish |
| Identity: token storage, and how the client authenticates on first run | Slice 1 |
| Hosting: VPS with Compose, or Fly.io with a volume | Slice 4 |
| Diagonal movement: worth it, or does four-direction feel fine? | Slice 1 polish |

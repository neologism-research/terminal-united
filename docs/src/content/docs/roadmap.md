---
title: Roadmap
description: The slices we intend to build, in order, and what v2.0 explicitly excludes.
---

Work proceeds in thin vertical slices. Each slice ends with something verifiable
end to end, not a layer that is "done" in isolation.

## Slice 0 — Design record

This site. Vision, architecture, presence model, decisions. No code.

## Slice 1 — Presence, end to end

The riskiest assumption, tested first: does an agent's state actually make the
room feel alive?

- `POST /presence` accepting coarse activity with a session token.
- `activity` on player state, room-scoped and ephemeral.
- `tu hook --agent <name>` for Claude and Codex (their hook configs are already
  in the known shape).
- Verify: run a real agent in a pane, watch the avatar change in the room.

**Done when** a second client sees your activity change within a second of the
agent blocking or finishing.

## Slice 2 — Pane client and a playable minigame

- Responsive ratatui layout: pane mode and world mode from one app.
- Blackjack playable in a narrow split against the dealer.
- Roster with per-player activity, and a chat tail.

**Done when** you can split a pane next to a running agent, play a full hand,
and never lose the agent's output.

## Slice 3 — Make the room worth returning to

- Persistent plaza that survives being empty.
- BBS read/post in the client.
- OSC 7501 status so supporting terminals show presence in their chrome.
- Proximity chat, if not already in Slice 2.

**Done when** two people can be in the room with no agent running, be
entertained, and see each other's presence when they start work again.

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
| Whether `blocked` should be debounced or thresholded | Slice 1 polish |
| Identity: how a user authenticates the CLI and the hook with one token | Slice 1 |
| How much of the v1 map engine and blackjack logic is worth reusing | Slice 2 |

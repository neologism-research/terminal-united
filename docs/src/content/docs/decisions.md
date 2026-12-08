---
title: Decisions
description: The choices already locked in for v2, in ADR form.
---

Each decision below is settled. If one is reopened, record why in a new entry
rather than editing history.

## ADR-001 — Rewrite v2 docs-first, preserve v1 on `legacy/v1`

**Context.** v1 was written twice (a Rust implementation, then a Node one) and
carried a large uncommitted refactor. The product direction changed from
"destination MMORPG" to "companion that lives beside an agent."

**Decision.** Freeze v1 on a `legacy/v1` branch, including all uncommitted work.
Build v2 from documentation first; no code until the design is written down.

**Consequences.** History is preserved and recoverable. v2's first artifact is
this site, not a repository skeleton. Reuse from v1 is allowed but must be
re-justified against the new thesis.

## ADR-002 — Online-only

**Context.** A local single-player fallback was considered.

**Decision.** No offline mode. The world is server-authoritative and shared.

**Consequences.** A connection is required to play. Presence, chat, and
minigames all assume a server. Cold start becomes a first-class design problem
rather than something a local mode hides.

## ADR-003 — Pane-first, responsive client

**Context.** v1 was a fullscreen TUI you switched into, which conflicts with
running beside an agent.

**Decision.** One client with layouts chosen by pane width. `tu` opens the pane
layout; `tu world` is the fullscreen layout of the same app.

**Consequences.** The game never takes over the terminal by default. Layout work
must keep both widths usable. Minigames need a compact presentation.

## ADR-004 — Portable integration only

**Context.** Rex exposes a rich server API, and some agents expose ACP.

**Decision.** Integrate via generic terminal protocols (OSC 7501) and agent
lifecycle hooks. Do not depend on a specific terminal's control API.

**Consequences.** Works across Rex, herdr, tmux, and others, with graceful
degradation. Some per-terminal polish (layout sync, pane introspection) is
deliberately left out.

## ADR-005 — Shared-coarse presence

**Context.** Presence could be private, detailed, or coarse-and-shared.

**Decision.** Nearby players see coarse activity only
(`working` / `blocked` / `idle` / `done` / `error` / `off`). No tool names, no
content.

**Consequences.** Coordination becomes possible without surveillance. The
privacy contract in [Presence model](/architecture/presence/) is binding.

## ADR-006 — The agent is not a player

**Context.** An MCP surface could let the agent act in the world.

**Decision.** No agent-driven actions. The agent influences only how the player
appears.

**Consequences.** The game stays about people. MCP/ACP may be revisited only if
the thesis changes.

## ADR-007 — One persistent plaza

**Context.** Per-instance rooms are the default in many room frameworks and make
the world feel empty.

**Decision.** The main plaza is always alive server-side, independent of player
count.

**Consequences.** Room lifecycle is managed explicitly. Chat history and
presence survive quiet periods.

## ADR-008 — Minigames must work solo

**Context.** A social-only game has nothing to offer a lone early player.

**Decision.** Every minigame is complete and fun with one player.

**Consequences.** Blackjack is dealer-based; the BBS is read-and-post without
requiring a crowd. Presence is additive, never required.

## ADR-009 — Presence is ephemeral

**Context.** Persisting activity could enable history, streaks, or analytics.

**Decision.** Presence is in-memory only and dropped on disconnect.

**Consequences.** No presence history, no analytics. This is what makes the
privacy contract defensible.

## ADR-010 — Rust for all product code

**Context.** v1 was implemented in Rust, then rewritten in Node/TypeScript. v2
rejects JavaScript/TypeScript for the product.

**Decision.** All product code is Rust, in one Cargo workspace. `tu` (client and
world layouts) and `tu hook` are one binary; the server is a second binary. The
documentation site is Astro and built with pnpm — that is tooling, not part of
the shipped product.

**Consequences.** Users need no Node runtime, and prebuilt binaries are
straightforward. The Node-only room framework used in v1 cannot be reused, so
the authoritative room server is written in Rust on Tokio and WebSocket. v1's
Rust code is not ported either: v2 is written clean against this design.

## ADR-011 — Presence travels over local IPC, not HTTP

**Context.** An earlier draft had `tu hook` `POST` coarse activity to the server
with a session token.

**Decision.** The hook writes to a unix socket owned by the running client, which
forwards activity over its existing WebSocket.

**Consequences.** No public write endpoint, no token in the hook, no network round
trip for a same-machine signal, and presence becomes connection-scoped for free.
The trade-off: presence only works while the client is running, which is exactly
when an avatar exists. See [Networking](/architecture/networking/#presence-path-local-ipc-not-http).

## ADR-012 — Authoritative tile stepping; no prediction, no movement tick

**Context.** Real-time netcode often uses client prediction, reconciliation, and a
fixed simulation tick.

**Decision.** Movement is one tile per validated intent. The server applies it
immediately and broadcasts the delta. A 1 Hz timer does housekeeping only.

**Consequences.** No reconciliation code and no divergence bugs. Positions cannot
be forged. Movement has one round trip of latency, which is imperceptible for tile
steps on a regional connection. Revisit only if the game grows continuous
movement.

## ADR-013 — SQLite before Postgres

**Context.** v1 planned Postgres. v2.0 is a single process on a single machine.

**Decision.** Use SQLite in WAL mode behind a repository layer. Move to Postgres
only when rooms span processes.

**Consequences.** No database server to run, back up, or patch; backups are a file
copy. The repository boundary keeps the migration mechanical. Constraint: never
run two server processes against one SQLite file.

## ADR-014 — One region, one process; make restarts invisible

**Context.** High availability usually means rolling deploys and multiple
instances.

**Decision.** Run a single process in one region, and invest in client reconnect
and resync instead of in orchestration.

**Consequences.** A deploy is a 1–3 second connection drop that the client hides.
No load balancer, no session affinity, no distributed state. Scaling up later
requires room-affinity routing plus Postgres — both already anticipated.

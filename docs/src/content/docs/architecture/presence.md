---
title: Presence model
description: The coarse activity state, who can see it, and the privacy contract.
---

Presence is the one thing this game has that a normal hangout does not. It is
also the only part that touches real work, so it is defined narrowly on purpose.

## The state

A player's activity is one of five values:

| Value | Meaning | Avatar |
| --- | --- | --- |
| `working` | The agent is busy. | At the desk, animated. |
| `blocked` | The agent is waiting on the user (a permission or approval prompt). | Hand raised, `?` bubble. |
| `idle` | No recent agent activity. | Wandering. |
| `done` | A turn just finished. | Brief spark, then `idle`. |
| `error` | The agent failed. | Brief droop, then `idle`. |
| `off` | The player opted out of sharing. | Neutral; indistinguishable from a player with no agent. |

`done` and `error` are transient decorations; the durable states are `working`,
`blocked`, `idle`, and `off`.

## Transitions

```text
        hook:start / tool use
idle ──────────────────────────► working
 ▲                                  │
 │      no update for TTL           │ hook:permission prompt
 ├──────────────────────────────────┤ ◄──────────────► blocked
 │                                  │
 │      hook:turn finished          │
 └──────────── done / error ◄───────┘
```

- **TTL.** If no hook has reported for a player in a fixed window (target:
  ten minutes), the server moves them to `idle`. This prevents "stuck working"
  avatars after a crash or a closed agent.
- **Explicit stop.** A turn-finished hook moves to `done` and then `idle` on the
  next interval or the next hook.

## Visibility: shared-coarse

**Nearby players see your coarse activity and nothing else.** They see
`blocked`; they do not see what tool, what file, or what the prompt says.

| Watcher | Sees |
| --- | --- |
| Other players in the same room | `working` / `blocked` / `idle` / `done` / `error`, plus `off` as neutral. |
| Players in other rooms | Nothing. Presence is room-scoped. |
| The server | The current activity value only, in memory. |
| Anyone outside the game | Nothing. Nothing is exported. |

This is the product's differentiator (you can see who is stuck) and its biggest
risk (it can read as surveillance). The narrowness above is what keeps it
social rather than creepy.

## Privacy contract

1. **Only categories leave the machine.** `tu hook` reduces the agent payload
   before sending and discards prompts, tool input, paths, and diffs.
2. **Nothing is persisted.** Presence lives in server memory and is dropped when
   the player disconnects or the room is torn down.
3. **Opt-out is total.** `off` is a first-class state; a player who opts out is
   indistinguishable from a player who has no agent at all.
4. **Room-scoped, not global.** No cross-room or cross-server presence feed.

## Wire shape

Three hops, all coarse:

```text
tu hook ──unix socket──► tu (client)      local; no token, no network
{ "activity": "blocked" }

tu (client) ──WebSocket──► server         the existing connection
{ "activity": "blocked" }

room state:                               server → clients in the room
PlayerState.activity = "blocked"
```

The room never receives hook payloads, and the hook never joins a room or holds
a token. The client is the only component that sees both sides, and the server
keeps only the enum value.

## Open questions

- **Debounce.** Turning a chatty agent into a stable avatar may need a small
  debounce so `working` does not flicker between tool calls.
- **`blocked` prominence.** It is the most useful signal and the most
  potentially annoying. Start subtle; revisit only with evidence.

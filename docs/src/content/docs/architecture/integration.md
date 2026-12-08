---
title: Integration surfaces
description: How the game attaches to an agent and to a terminal without wrapping either.
---

Two independent surfaces. Either can be absent; the game degrades rather than
breaks.

## 1. Agent → game: lifecycle hooks

Every agent here can run a shell command at lifecycle points. That is the only
integration we need, and it is one shape across all of them.

| Agent | Config location | Status |
| --- | --- | --- |
| Claude Code | `~/.claude/settings.json` → `hooks` | Verified: already populated by another tool, same shape we would write. |
| Codex | `~/.codex/hooks.json` → `hooks` | Verified: identical structure. |
| opencode | Plugins | Plugin entry points exist; exact event names to verify at implementation. |
| Antigravity | `antigravity plugin` | Plugin management exists; event surface to verify. |

The installed command is always the same:

```sh
tu hook --agent <name>
```

It reads the hook payload from stdin, keeps only coarse categories, forwards
them, and exits. It must be fast, silent, and never fail the agent: a hook that
errors or hangs is worse than no hook.

### What we read from a hook payload

| Field | Example | Use |
| --- | --- | --- |
| `activity` | `working`, `blocked`, `idle`, `done`, `error` | The avatar's state. The only value that leaves the machine. |
| `at` | timestamp | Staleness and TTL, handled locally. |

Nothing else is read. Tool inputs, prompts, file paths, command text, and diffs
are discarded inside `tu hook` before anything leaves the machine. This is a
hard rule, not a guideline — see [Presence model](/architecture/presence/).

## 2. Game → terminal: OSC 7501

The Program Status Protocol is a **generic** terminal escape sequence: a
program reports `state=idle|working|blocked|finished|failed` plus arbitrary
`key=value` pairs, and the terminal decides how to display it. Rex surfaces it
in tab headers and the session picker; the protocol itself is not
Rex-specific.

Two properties make it the right choice:

- **It is ignorable.** Terminals that do not implement it discard the sequence,
  so the same binary runs everywhere.
- **It is extensible.** The specification requires unknown keys to be ignored,
  and says so explicitly: *"Unknown keys MUST be ignored. This is how the
  protocol is extended."* We can add game-specific keys without breaking any
  terminal.

The client emits a status on connect and whenever activity changes. When the
agent is blocked, that is a natural fit for the protocol's own `blocked` state;
the game's presence and the terminal's status reinforce each other rather than
duplicating.

## 3. Not used, deliberately

| Surface | Why not |
| --- | --- |
| ACP (Agent Client Protocol) | Gives a rich event stream, but only opencode and Antigravity expose it today. It would make the game terminal- and agent-specific for no product gain — the game does not need to observe agent reasoning. |
| MCP (agent calls game tools) | This would make the agent a player. We decided the agent is texture, not a participant. Revisit only if the product thesis changes. |
| Wrapping or proxying the agent process | Brittle, and it puts the game on the critical path of the user's work. |

## Degradation ladder

| Environment | Behaviour |
| --- | --- |
| Terminal with OSC 7501 + hooks configured | Presence in chrome and in the room. Full experience. |
| Terminal without OSC 7501 | Presence in the room only. |
| Hooks not configured | Manual play; your avatar shows `idle`; other players' presence still visible. |
| Offline | Not supported by design. The client explains and exits rather than starting a local world. |

## Security

- The hook path is **local-only by construction**: `tu hook` writes one line to a
  unix socket owned by the running client. It makes no network request, holds no
  session token, and keeps no listening socket.
- Hook installation must be **opt-in and reversible**: merge into existing
  config, do not overwrite, and provide an uninstall that removes only our
  entries.
- Never send agent content off the machine. Only the coarse categories above.

---
title: Chat & identity
description: Text-only room and proximity chat, the Clubhouse BBS, and zero-friction first-run identity.
---

Phase 1 social interaction is strictly **text-only** (no voice, no audio). It
splits into three cadences — immediate spatial talk, room-wide conversation, and
asynchronous notes — backed by a zero-friction handle identity so a new user is
in the room in seconds.

## Chat channels

Every walkable room supports two live text channels over the existing WebSocket:

| Channel | Scope | Persistence | Purpose |
| --- | --- | --- | --- |
| `room` | Everyone in the same room | Last 50 messages in SQLite, replayed on `join` | Shared hangout conversation; gives newcomers context so the room feels lived-in. |
| `proximity` | Players within Chebyshev distance ≤ 6 tiles in the same room | Ephemeral (in-memory only) | Side conversations at a blackjack table, arcade cabinet, or corner of the plaza. |

### Proximity mechanics

- Distance is measured on the tile grid using Chebyshev distance:
  `max(|x1 - x2|, |y1 - y2|) <= 6` (a 13×13 square centred on the speaker).
- The server computes recipients from authoritative tile positions and delivers
  the `chat` frame only to players inside that radius (plus the speaker).
- In the client, proximity messages appear in the chat tail prefixed with
  `[near]` and render as a brief text bubble above the speaker's avatar on the
  map.
- Proximity messages are never persisted to SQLite.

### Input UX and limits

- Movement is the default mode (WASD / arrow keys).
- Press `Enter` (or `/`) to focus the chat input bar; press `Tab` while typing
  to toggle between `[room]` and `[near]`; press `Esc` to cancel and return to
  movement.
- Messages are capped at **200 UTF-8 characters**, trimmed of leading/trailing
  whitespace, and stripped of ANSI escapes and control characters on the server.
- Empty messages are dropped. Per-connection rate limit: **5 messages / 10 s**
  (token bucket) to prevent chat floods.

## Clubhouse BBS

The **Clubhouse** room hosts an asynchronous bulletin board for posts that
outlive a single session — announcements, bug reports, high-score banter, or
leaving a note for teammates in another time zone.

- Served over HTTP (`GET /api/bbs`, `POST /api/bbs`) authenticated with
  `Authorization: Bearer <token>`.
- Accessed in-world by walking up to the BBS terminal in the Clubhouse and
  pressing `interact` (`E` / `Enter`), or via a shortcut in pane mode.
- Plain text only (title up to 80 chars, body up to 1,000 chars); no URLs,
  Markdown rendering, or file attachments in Phase 1.

## First-run identity & auth

Design Principle #1 says *fill the wait, don't add to it*: no email
verification, no password form, and no setup wizard between running `tu` and
landing in the plaza.

### Flow

```text
first run (no session file)
  tu ── prompt: "pick a handle:" ──► POST /api/auth/claim { handle }
                                            │
                                            ├─ handle valid & unused?
                                            ├─ create user (500 credits)
                                            ├─ generate 256-bit opaque token
                                            ├─ store SHA-256(token) in SQLite
                                            ▼
  save ~/.config/tu/session (0600) ◄── 201 { token, user }
  connect wss://<host>/ws ── hello { token, version } ──►
```

1. **Lookup.** On startup, `tu` reads `$XDG_CONFIG_HOME/tu/session` (fallback
   `~/.config/tu/session`, permissions `0600`).
2. **Instant claim.** If no session file exists, `tu` shows a single inline
   prompt for a handle (`3–20` characters, lowercase ASCII `[a-z0-9_-]`,
   starting with a letter or digit).
3. **Token issuance.** `POST /api/auth/claim` validates the handle, inserts the
   account with the default starting balance (`500` credits), generates a
   cryptographically random 256-bit opaque session token, stores its SHA-256
   hash in SQLite (`sessions`), and returns `{ token, user }`.
4. **Persistence.** `tu` saves `{ server_url, handle, token }` to the session
   file (`0600`) and immediately opens the WebSocket connection.
5. **Subsequent runs.** `tu` skips the prompt completely and connects straight
   into the plaza.

### Security boundaries

- **Client-only token.** Only `tu` reads the session file. `tu hook` never reads
  it, never holds a token, and never talks to the network (ADR-011).
- **Hashed at rest.** The server stores only `SHA-256(token)`. Revoking an
  account or session is a single row delete in SQLite.
- **Abuse controls.** `POST /api/auth/claim` is rate-limited per IP (e.g.
  `5/hour`) to prevent handle squatting. Reserved handles (`admin`, `system`,
  `dealer`, `server`, `mod`) are rejected.
- **No recovery in Phase 1.** If you lose your local session file, you claim a
  new handle. Optional passphrase or SSH-key handle recovery is deferred to
  post-Phase 1.

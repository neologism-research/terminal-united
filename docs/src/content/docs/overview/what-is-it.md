---
title: What it is
description: The product in concrete terms — commands, faces, and portability.
---

## What you do

You install one CLI. During a wait you run `tu` — or split a pane beside your
agent and run it there. On your very first run you pick a handle (saved as a
local session token, no password or email), and land straight in the plaza with
whoever else is online. You walk around, chat in the room or whisper via text
proximity chat, play Blackjack in the Casino, chase a high score in 2048 or
Minesweeper in the Arcade, read the Clubhouse BBS, or just watch your own
avatar change state as your agent works.

Nothing here requires you to stop what you were doing. The game is a pane, not
a destination.

## The three faces

| Face | Command | Purpose |
| --- | --- | --- |
| **Pane** (default) | `tu` | Fits whatever pane it occupies: mini-map, who is here and what their agent is doing, room & proximity chat tail, and shortcuts to open Blackjack, 2048, Minesweeper, or the BBS full-pane. |
| **World** | `tu world` | The same client at fullscreen: the larger map, rooms, and the full Plaza, Casino, Arcade, and Clubhouse layouts. |
| **Presence** | `tu hook --agent <name>` | One-shot, non-interactive. Run by an agent lifecycle hook; forwards coarse state to the local client socket and exits immediately. |

All three speak to the same online world. There is no local-only mode by
design.

## What runs where

```text
your agent (Claude / Codex / opencode / Antigravity)
        │  lifecycle hook
        ▼
     tu hook ──local socket──► tu (client) ──WebSocket──► server
                                                          rooms, presence,
                                                          chat, casino, arcade,
                                                          BBS
```

- The **client** is a terminal UI plus a one-shot hook command.
- The **server** is authoritative for movement, presence, chat, minigame
  outcomes, credits, and arcade leaderboards.
- The **agent** is untouched: we add a hook entry, we do not wrap or proxy it.

## Portability

| Terminal | In-chrome presence | Notes |
| --- | --- | --- |
| Rex | Tab status via OSC 7501 | Verified against the Rex docs and CLI. |
| herdr | To verify | The design assumes nothing Rex-specific. |
| tmux, iTerm2, others | None — pane only | Graceful degradation; the game still works. |

The pane layout adapts to width, so the same build is usable in a narrow split
and at fullscreen. See [Integration surfaces](/architecture/integration/) for
the protocol details and the degradation ladder.

## Requirements

- An online connection. The world is shared and server-authoritative.
- A terminal that can render ANSI colour and run an interactive TUI in a pane.
- A prebuilt `tu` binary, or a Rust toolchain to build from source. (Packaged
  binaries are a post-Phase 1 goal, not a Phase 1 requirement.)

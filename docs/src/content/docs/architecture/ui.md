---
title: UI & layouts
description: Responsive pane and world layouts, minigame screens, visual palette, and keybindings.
---

One `ratatui` client serves both narrow splits beside a coding agent and
fullscreen play. Layout selection is purely width-driven:

| Width | Layout | Behaviour |
| --- | --- | --- |
| `< 88 cols` | **Pane mode** (`tu` default) | Stacked vertical layout: clamped mini-map, 1-line inline roster, compact chat tail, and full-pane minigame overlays. |
| `≥ 88 cols` | **World mode** (`tu world`) | Two-column layout: full room viewport on the left (up to `64×24`), 32-column sidebar on the right for status, roster, and chat; centered modals for minigames. |

Zero-sized or tiny transient areas during terminal resizing are handled without
erroring or losing state.

## Visual principles

- **Muted terrain, clear people.** Walls, floors, grass, and water use dim ANSI
  tones so player avatars (`@`), coarse presence markers, and `[near]` bubbles
  stand out without distracting from the adjacent agent pane.
- **Color paired with shape.** Every status has a distinct ASCII/Unicode
  symbol so the UI works in monochrome and respects `NO_COLOR`:
  - `*` `working`
  - `?` `blocked`
  - `✓` `done`
  - `!` `error`
  - `·` `idle` / `off`
- **Untrusted remote text is sanitized.** All chat lines, handles, and BBS
  content have control characters and ANSI escapes stripped before rendering.

## Mode & focus rules

- **Navigation (default):** `WASD` / arrow keys move one tile; `E` interacts
  with adjacent tables, arcade cabinets, or BBS terminals; `Enter` or `/` opens
  chat input; `B` / `A` / `C` jump or open pane shortcuts; `?` toggles help;
  `Ctrl+C` or `Q` quits cleanly and restores terminal state.
- **Text input (chat / handle prompt / BBS compose):** Printable keys always
  edit text — global shortcuts (`q`, `w`, `a`, `s`, `d`, `b`) never fire while
  typing. `Tab` toggles `[room]` vs `[near]` channel in chat; `Esc` cancels and
  returns to navigation.
- **Minigame overlay:** Input routes exclusively to the active minigame
  (Blackjack `H`/`S`/bet keys; 2048 `WASD`/arrows; Minesweeper `WASD` + `Space`
  reveal + `F` flag). `Esc` closes the overlay and restores map focus without
  destroying an in-progress turn.

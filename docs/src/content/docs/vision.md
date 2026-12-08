---
title: Vision & product thesis
description: Why a social terminal hangout belongs next to a coding agent, and what it is not.
---

## The gap

Terminals are being rebuilt around the agent. Rex, herdr, and the apps built
on the libghostty core organise everything around sessions, panes, status and
resume, and they make it easy to run Claude Code, Codex, opencode, or
Antigravity beside each other.

What they do not provide is a **place to be**.

Agent work is bursty. You write one line and then wait: a build, a long turn, a
permission prompt you did not expect. Across a day those waits add up, and they
are socially dead. You are at the keyboard, unoccupied, often with teammates in
exactly the same situation.

## The bet

A small shared world that lives in a single pane, which is both:

1. **Worth sitting in on its own** — a walkable plaza, room and text proximity
   chat, turn-based casino and arcade minigames, and a BBS.
2. **Made more alive by your real work** — your agent's coarse state becomes
   your character's state, so presence is legible without anyone typing.

The agent never plays. It makes no decisions in the game and holds no
in-game authority. It supplies one coarse signal — *what it is doing* — and the
world renders that as your character. Everything else is people.

## What it is

- An **online-only** terminal hangout: one shared plaza, rooms (Casino, Arcade,
  Clubhouse), text-only room and proximity chat, turn-based minigames, and a
  BBS.
- A **pane-first** client that fits beside an agent in a split, and expands to
  fullscreen when you want it.
- A **presence layer** fed by agent lifecycle hooks, carrying coarse categories
  only.

## What it is not

| Not this | Why |
| --- | --- |
| An agent orchestrator or multiplexer | Rex, herdr, and the terminals themselves do that. Do not compete. |
| An agent playground | The agent would need to act in-world; we deliberately decided it is texture, not a player. |
| An offline single-player game | Social presence is the product. An empty world is a failure, not a fallback. |
| An agent dashboard | Token counts, costs and diffs belong in the agent's own UI, not here. |
| A voice chat app | Chat is strictly text-only (room + spatial proximity), keeping the hangout quiet and unobtrusive. |
| A fullscreen-only experience | It has to coexist with the pane your agent is running in. |

## Design principles

1. **Fill the wait, don't add to it.** One command, pick a handle once, straight
   into the room. No setup wizard between you and other people.
2. **Never in the way.** It lives in a pane, adapts to its size, and never takes
   over the terminal or steals keys from the agent.
3. **Presence is coarse.** `working`, `blocked`, `idle`. Never prompts, file
   contents, paths, or diffs.
4. **Social by default.** Online-only, one shared plaza (not per-user
   instances), so the room is the product.
5. **Minigames stand alone and pause effortlessly.** Blackjack, 2048,
   Minesweeper, and the BBS are turn-based and fun solo, so a lone arrival
   still has something great to do — and can drop their hands the moment a build
   finishes.
6. **Portable first.** Generic terminal protocols and agent lifecycle hooks.
   No dependency on one terminal application.

## What success looks like

- Opening the game during a wait becomes a reflex.
- The plaza usually has someone in it.
- You can tell who is blocked on a permission prompt without asking them.
- Agents keep working normally; the game never interferes with a build or a turn.

## Failure modes to watch

- **Empty room at first login.** The most likely cause of churn. See
  [the cold-start problem](/overview/session-loop/#the-cold-start-problem).
- **Presence that feels like surveillance.** Coarse state only, opt-out, and
  never shared beyond people in the room.
- **Interference.** If it eats keys or repaints at the wrong moment, it is worse
  than nothing.
- **Thin minigames.** If Blackjack, 2048, Minesweeper, and the BBS do not carry
  a pane on their own, the rest does not matter.

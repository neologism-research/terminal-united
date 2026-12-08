---
title: A session
description: What using Terminal United during real work actually looks like, and the cold-start problem.
---

## The loop

```text
$ claude                        # agent in its pane
$ rex split -- tu               # the hangout opens beside it

  plaza · 4 here · you are: working
  ┌────────────────────────────────────────────┐
  │  @kenny  ?? ada  ·  @mira  ~  ·  @jo  .    │
  │                                            │
  │  ada: morning. build is stuck again        │
  │  [near] you: same. third time on that test │
  └────────────────────────────────────────────┘
  B blackjack   A arcade   C casino   ? help

... your agent finishes its turn ...

  plaza · 4 here · you are: done
```

The sequence that matters:

1. **You start work.** The agent's `SessionStart` hook (or the first tool use)
   moves your avatar to `working`.
2. **You wait.** You are already in the plaza. Someone says hello in room chat
   or walks over for proximity chat; you play a hand of Blackjack or slide a
   few moves of 2048 / Minesweeper because every minigame works solo and pauses
   at any moment.
3. **Your agent blocks.** It asks for permission on a tool call. Your avatar
   raises a hand. Nearby players can see it without you typing anything.
4. **You answer, it finishes.** The hand lowers; a small `done` effect plays.
   You leave your 2048 board right where it is and go back to reading the diff.

At no point did the agent make a choice in the game. It changed *how you appear*
to other people, which is exactly what a shared room needs.

## The cold-start problem

Social games die on an empty room. Two design answers, both non-negotiable:

- **One persistent plaza.** The main room is always alive server-side, even with
  zero players, so the world does not vanish and room chat history does not
  reset between visitors.
- **Minigames are complete solo.** Blackjack against the dealer, 2048 and
  Minesweeper against the leaderboard, and the Clubhouse BBS are fun alone.
  Presence is the bonus, never the requirement.

If a first-time user can log in with one handle prompt, find a running
blackjack table and arcade cabinets, and see that the room exists even when
quiet, they come back. If they see a void, they do not.

## What it feels like to play

- **Low commitment.** No levels to grind, no tutorial, no real-time timers
  punishing you for returning to your code. Sit down, make a few moves, leave
  when your build finishes.
- **Ambient, not demanding.** The room's liveliness comes from other people and
  from presence, not from notifications pulling you back.
- **Quiet by default.** Text-only chat, no voice, no pings. A blocked agent is
  shown as a subtle indicator in the room and, where supported, in the
  terminal's own tab chrome.

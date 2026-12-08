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
  │  you: same. third time on that flaky test  │
  └────────────────────────────────────────────┘
  B blackjack   C casino   ? help

... your agent finishes its turn ...

  plaza · 4 here · you are: done
```

The sequence that matters:

1. **You start work.** The agent's `SessionStart` hook (or the first tool use)
   moves your avatar to `working`.
2. **You wait.** You are already in the plaza. Someone says hello; you play a
   hand of blackjack because the dealer works with nobody else around.
3. **Your agent blocks.** It asks for permission on a tool call. Your avatar
   raises a hand. Nearby players can see it without you typing anything.
4. **You answer, it finishes.** The hand lowers; a small `done` effect plays.
   You go back to reading the diff.

At no point did the agent make a choice in the game. It changed *how you appear*
to other people, which is exactly what a shared room needs.

## The cold-start problem

Social games die on an empty room. Two design answers, both non-negotiable:

- **One persistent plaza.** The main room is always alive server-side, even with
  zero players, so the world does not vanish and chat history does not reset
  between visitors.
- **Minigames are complete solo.** Blackjack against the dealer and the BBS are
  fun alone. Presence is the bonus, never the requirement.

If a first-time user can log in, find a running blackjack table, and see that
the room exists even when quiet, they come back. If they see a void, they do
not.

## What it feels like to play

- **Low commitment.** No levels to grind, no tutorial. Sit down, play a hand,
  leave when your build finishes.
- **Ambient, not demanding.** The room's liveliness comes from other people and
  from presence, not from notifications pulling you back.
- **Quiet by default.** No pings. A blocked agent is shown as a subtle indicator
  in the room and, where supported, in the terminal's own tab chrome.

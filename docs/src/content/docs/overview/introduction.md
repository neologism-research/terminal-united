---
title: Introduction
description: What Terminal United is and how this codebase is structured.
---

**Terminal United** is a low-stakes, high-vibe terminal hangout for developers.
Players load into a centralized hub map, walk around with WASD, chat in a
sidebar, enter walkable social rooms, browse a 90s-style BBS, and sit down at
the casino table to play blackjack.

This repository contains the playable Phase 1–4 scope from the project
roadmap:

- **Phase 1 — Engine & Netcode Foundation.** pnpm workspace, Vitest, a
  Colyseus `HubRoom`, and an Ink terminal client that renders the player
  token and responds to WASD input.
- **Phase 2 — Persistence & Player Accounts.** Drizzle + Postgres, Better Auth,
  an Ink login prompt, and wallet balance hydration on room join.
- **Phase 3 — Map Parsing & Visual UI Layout.** Normalized LDtk-like JSON maps,
  a parser in `@tu/map-engine`, server-authoritative collision, and an Ink map
  canvas with a chat sidebar.
- **Phase 4 — Economy & Asynchronous Social.** Walkable casino and clubhouse
  rooms, server-side blackjack with wallet deductions, global/proximity chat,
  and an HTTP-backed Clubhouse BBS.

Phases 5 (Dungeons & PvE) and 6 (Monetization & Polish) are out of scope for
this build and are summarized in [Future: Phases 5–6](/phases/future/).

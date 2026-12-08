---
title: Packages
description: What each workspace package contains and how they depend on each other.
---

## `@tu/shared` (`packages/shared`)

Single source of truth for everything both apps need:

- `schemas.ts` — Colyseus `RoomState`, `PlayerState`, `ChatMessageState`
  defined with the `@colyseus/schema` v3 `schema()` builder. No decorators,
  so no special TypeScript or runtime configuration is required.
- `constants.ts` — tick rate, default wallet balance, room names, tile
  codes, chat limits, bet limits.
- `messages.ts` — TypeScript interfaces for every client↔server message
  (`MoveMessage`, `ChatSendMessage`, `BetMessage`, `BbsPostMessage`,
  `CasinoResultEvent`, `WelcomeEvent`, ...).

## `@tu/map-engine` (`packages/map-engine`)

Room map assets plus parsing/collision helpers.

- `maps/*.json` — LDtk-like hub, casino, and clubhouse maps shipped with the
  app.
- `src/types.ts` — `ParsedMap`, `LdtkLikeMap`, glyph → tile-code table.
- `src/ldtk-parser.ts` — `parseLdtkMap(raw)`.
- `src/collision.ts` — `isWalkable`, `portalAt`, `applyDir`, `stepOrThrow`.

## `@tu/server` (`apps/server`)

Hono + Colyseus. Composed from small modules so a phase can move without
touching unrelated code:

- `index.ts` — wires the Hono request listener, the Colyseus `Server`, and the
  room definitions.
- `env.ts` — zero-dependency `.env` loader.
- `db/schema.ts` — Drizzle table definitions for Better Auth, users, items,
  inventory, and forum posts.
- `db/client.ts` — Drizzle/Postgres client bootstrap from `DATABASE_URL`.
- `db/users.ts`, `db/forum-posts.ts` — persistence functions used by auth,
  rooms, and HTTP routes.
- `auth.ts`, `auth-validation.ts` — Better Auth configuration plus terminal
  username/password compatibility helpers.
- `http/app.ts`, `http/auth-router.ts`, `http/bbs-router.ts` — Hono app and
  compatibility HTTP routes.
- `maps.ts` — caches parsed room maps.
- `rooms/base-room.ts` — auth + global/proximity chat behavior shared by
  walkable rooms.
- `rooms/walkable-room.ts` — movement, collision, portal transitions.
- `rooms/hub-room.ts`, `rooms/casino-room.ts`, `rooms/clubhouse-room.ts` — room
  entry points and room-specific interactions.
- `rooms/casino-room.ts` — blackjack betting + wallet writes.
- `games/blackjack.ts` — pure blackjack engine, easy to unit test.

## `@tu/client` (`apps/client`)

Terminal UI driven by Ink and React.

- `config.ts` — server endpoints from env (`TU_SERVER_HTTP`, `TU_SERVER_WS`).
- `api.ts` — small typed fetch wrappers for auth + BBS.
- `app.tsx` — top-level Ink app state, Colyseus bindings, and key handling.
- `login-prompt.tsx` — login/register screen.
- `renderer.tsx` — map, sidebar, chat tail, and status bar components.
- `casino-ui.tsx`, `bbs-ui.tsx` — casino and BBS screens.
- `input-keys.ts` — WASD/arrow mapping and shared text-entry helpers.
- `index.ts` — mounts the Ink app.

## `@tu/docs` (`docs/`)

This Astro Starlight site.

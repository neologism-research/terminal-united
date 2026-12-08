---
title: Phase 3 — Persistence & Player Accounts
description: Drizzle schemas, CLI login, wallet bootstrap.
---

## Goals

- Initialize Drizzle with the local Docker Postgres database.
- Persist Better Auth `User`, `Session`, `Account`, `Verification`, plus game
   tables for items, inventory, and `ForumPost`.
- Add an Ink login/register prompt before the WebSocket connection.
- Have Colyseus rooms hydrate `walletBalance` from the database on join.

## Drizzle schema

See `apps/server/src/db/schema.ts`.
Key fields:

```ts
export const users = pgTable("users", {
  id: text("id").primaryKey(),
   name: text("name").notNull(),
   email: text("email").notNull().unique(),
  username: text("username").notNull().unique(),
   displayUsername: text("display_username").notNull(),
  walletBalance: integer("wallet_balance").notNull().default(500),
  createdAt: timestamp("created_at", { withTimezone: true })
    .notNull()
    .defaultNow(),
});
```

`DEFAULT_WALLET_BALANCE` lives in `@tu/shared/constants` so the server and
docs can't drift.

## Auth flow

1. The client renders the login prompt (`apps/client/src/login-prompt.tsx`)
   and `POST`s to `/auth/login` or `/auth/register`.
2. The compatibility route calls Better Auth's email/password + username APIs.
3. Better Auth issues a session token persisted in the `sessions` table.
4. The client passes the token in `client.joinOrCreate("hub", { token })`.
5. `BaseRoom.onAuth` resolves the session token, loads the `User`, and Colyseus
   attaches that record as `client.auth`. `onJoin` reads `walletBalance` and
   seeds `PlayerState.balance`.

## AI validation

`apps/server/tests/auth.test.ts` exercises:

- Username/password validators.
- Deterministic terminal username to Better Auth email mapping.

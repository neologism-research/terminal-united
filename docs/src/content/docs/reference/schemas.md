---
title: Schemas & Messages
description: The wire shapes between client and server.
---

## Colyseus state

```ts
PlayerState {
  username: string
  x: number
  y: number
  facing: "up" | "down" | "left" | "right"
  balance: number   // Credits; hydrated from User.walletBalance
}

ChatMessageState { from: string; text: string; at: number; channel: string }

RoomState {
  roomName: "hub" | "casino" | "clubhouse"
  players: MapSchema<PlayerState>
  chat: ArraySchema<ChatMessageState>  // capped at CHAT_HISTORY=50
}
```

## Client → Server

- `move` — `{ dir: "up"|"down"|"left"|"right" }` to walkable rooms.
- `chat` — `{ text: string, channel?: "global"|"proximity" }` to walkable
  rooms.
- `interact` — `{}` to casino and clubhouse room interactions.
- `bet` — `{ amount: number }` to the casino room.

## Server → Client

- `welcome` — `WelcomeEvent`, sent on join.
- `transition` — `{ room: string }`, triggered by portal tiles.
- `chat:event` — `ChatEvent`, local proximity chat delivery.
- `casino:tables` — `{ tables: CasinoTable[] }`, sent when near a blackjack
  table.
- `bbs:open` — `{}`, sent when near the BBS terminal.
- `casino:result` — `CasinoResultEvent`, win/lose/push plus new balance.
- `error` — `{ error: string }`, bet validation failures.

### Event shapes

```ts
WelcomeEvent       { sessionId, username, balance }
CasinoResultEvent  { outcome: "win"|"lose"|"push", delta, balance,
                     player: number[], dealer: number[] }
```

Card integers use `1..13` where `1 = ace`, `11/12/13` are face cards. The
client mirrors `handTotal()` purely for display.

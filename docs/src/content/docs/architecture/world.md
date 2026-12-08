---
title: World and maps
description: The tile grid, the map format, the camera, portals, and how content reaches clients.
---

The walkable map is the core of the product, not a rendering detail. Every other
system — presence, text proximity chat, minigames, portals — is anchored to a
tile.

## Coordinates and tiles

- Integer grid, origin at the top-left, `x` right, `y` down.
- One tile is one cell. A player occupies exactly one tile.
- Tiles are glyphs plus optional style (colour, bold). No image layers, no
  sub-tile positioning — this is what makes the game cheap to render in a pane.

## Map format

Maps are JSON, live in the repository, and are compiled into the server binary.

```json
{
  "id": "plaza",
  "name": "Plaza",
  "width": 64,
  "height": 24,
  "layers": {
    "visuals": ["#####.....", "....."],
    "collision": ["###########", "..."]
  },
  "spawns": {
    "default": { "x": 12, "y": 12 },
    "from_casino": { "x": 61, "y": 12 },
    "from_arcade": { "x": 32, "y": 21 },
    "from_clubhouse": { "x": 3, "y": 12 }
  },
  "portals": [
    { "x": 62, "y": 12, "room": "casino", "spawn": "entrance" },
    { "x": 32, "y": 22, "room": "arcade", "spawn": "entrance" },
    { "x": 2, "y": 12, "room": "clubhouse", "spawn": "entrance" }
  ],
  "interactables": []
}
```

| Glyph | Collision | Visual |
| --- | --- | --- |
| `.` / space | walkable | floor |
| `,` | walkable | grass / carpet |
| `#` | wall | wall |
| `~` | wall | water |
| `+` | walkable | door / return portal |
| `C` | walkable | portal marker — Casino |
| `A` | walkable | portal marker — Arcade |
| `B` | walkable | portal marker — Clubhouse |
| `T` | wall | interactive station (blackjack table, arcade cabinet, or BBS terminal) |

Interactive stations (`T`) are listed in `interactables` with `{ x, y, kind, label }`
(e.g. `blackjack`, `arcade_2048`, `arcade_minesweeper`, `bbs`). Standing
adjacent to a station (or facing it) and pressing `interact` opens that screen.

The map is validated at startup, not at runtime:

- the outer border is walls,
- every spawn is walkable and in bounds,
- every portal target exists and its spawn is walkable,
- every interactable is in bounds and has at least one walkable adjacent tile,
- `visuals` and `collision` have identical dimensions.

These are tests. A malformed map fails the build, not a player's session.

## Why the server sends the map

The server owns collision, so it must own the map. Clients receive it on join
rather than embedding their own copy:

- one source of truth; the client can never disagree with the server about walls,
- map edits ship with a server deploy, with no client release,
- the client renders exactly what it is told, which keeps it a renderer.

Costs are trivial: a 64×24 map is a few kilobytes, sent once per room join.

## Camera and viewport

The client never renders the whole map; it renders a window around the player,
clamped to the map bounds.

```text
map 64 × 24
┌──────────────────────────────────────────────┐
│                                              │
│        ┌────────────────────┐                │
│        │   viewport 35 × 12 │  ← pane mode   │
│        │        @           │                │
│        └────────────────────┘                │
│                                              │
└──────────────────────────────────────────────┘
```

- **Pane mode** and **world mode** are the same renderer with different viewport
  sizes. Nothing else in the client changes.
- The camera follows the player and clamps at the edges, so the map feels larger
  than the pane without needing scrolling UI.
- A map of 64×24 is one screen at full width and explorable in a pane — the
  target size for the plaza.

## Movement feel

- Four directions (WASD / arrows). Eight-direction movement is a later option and
  does not change the protocol.
- One keypress is one tile. The client slides the glyph over ~80 ms for
  readability; the authoritative position is always the tile.
- Held keys repeat at the server's step cap, so movement feels continuous
  without clients racing the server.
- Facing is part of player state: it drives the glyph and is the direction used
  by `interact`.

## Rooms and portals

Each room has its own map and its own simulation. Portals link a tile to
`(room, spawn)`.

```text
plaza ──C──► casino      (blackjack tables)
plaza ──A──► arcade      (2048 & minesweeper cabinets, leaderboards)
plaza ──B──► clubhouse   (BBS terminal & social space)
casino / arcade / clubhouse ──+──► plaza (spawn "from_<room>")
```

Crossing a portal is a room switch (see
[Networking](/architecture/networking/#rooms)), not a position update. The client
tears down one viewport and opens another; the roster and chat tail are replaced
by the target room's.

## Render layers

Bottom to top:

1. terrain glyphs from `visuals`
2. static objects — blackjack tables, arcade cabinets, BBS terminal
3. other players
4. your own player
5. overhead overlays — coarse activity indicators (`?` for blocked, etc.) and
   brief proximity text chat bubbles
6. UI chrome — sidebar / roster, chat tail, input prompt

Keeping the world map under a pure-function renderer (state in, cells out) makes
it testable without a terminal: a fixed state should produce a fixed grid.

## Content pipeline

```text
maps/*.json ──► compile (include_bytes!) ──► validate ──► serve on join
```

- Maps are versioned with the code, so a map and the collision rules that assume
  it can never drift apart.
- Adding a room is a new map file plus a room definition — no asset service, no
  CDN, no client update.
- Because the map travels in the snapshot, a stale client still renders the
  correct world.

## Sizing guidance

| Room | Size | Reason |
| --- | --- | --- |
| Plaza | 64 × 24 | One screen in world mode, explorable in a pane; room for 20+ players without crowding. |
| Casino | 40 × 16 | Small, focused; blackjack tables are the destination. |
| Arcade | 44 × 18 | Cabinets for 2048 and Minesweeper plus a shared high-score board. |
| Clubhouse | 48 × 18 | BBS terminal plus quiet social space. |

Bigger is not better: a map you cannot see at once is a map you get lost in.

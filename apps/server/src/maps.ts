import { parseLdtkMap, type ParsedMap } from "@tu/map-engine";
import { ROOM_NAMES, type RoomName } from "@tu/shared";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));

const MAP_PATHS = {
  [ROOM_NAMES.hub]: resolve(here, "../../../packages/map-engine/maps/hub.json"),
  [ROOM_NAMES.casino]: resolve(
    here,
    "../../../packages/map-engine/maps/casino.json",
  ),
  [ROOM_NAMES.clubhouse]: resolve(
    here,
    "../../../packages/map-engine/maps/clubhouse.json",
  ),
} satisfies Record<RoomName, string>;

const cached = new Map<RoomName, ParsedMap>();

export function getRoomMap(roomName: RoomName): ParsedMap {
  const existing = cached.get(roomName);
  if (existing) return existing;
  const raw = JSON.parse(readFileSync(MAP_PATHS[roomName], "utf-8"));
  const parsed = parseLdtkMap(raw);
  cached.set(roomName, parsed);
  return parsed;
}

export function getHubMap(): ParsedMap {
  return getRoomMap(ROOM_NAMES.hub);
}

export function getCasinoMap(): ParsedMap {
  return getRoomMap(ROOM_NAMES.casino);
}

export function getClubhouseMap(): ParsedMap {
  return getRoomMap(ROOM_NAMES.clubhouse);
}

import { parseLdtkMap, type ParsedMap } from "@tu/map-engine";
import { ROOM_NAMES, type RoomName, type RoomState } from "@tu/shared";
import type { Room } from "colyseus.js";
import { SERVER_HTTP } from "./config.js";

const roomMaps = new Map<RoomName, ParsedMap>();

export async function fetchRoomMap(roomName: RoomName): Promise<ParsedMap> {
  const cached = roomMaps.get(roomName);
  if (cached) return cached;

  if (roomMaps.size === 0) {
    const res = await fetch(`${SERVER_HTTP}/health`);
    if (!res.ok) throw new Error("server unreachable");
  }

  const { readFileSync } = await import("node:fs");
  const { fileURLToPath } = await import("node:url");
  const { dirname, resolve } = await import("node:path");
  const here = dirname(fileURLToPath(import.meta.url));
  const path = resolve(
    here,
    `../../../packages/map-engine/maps/${roomName}.json`,
  );
  const parsed = parseLdtkMap(JSON.parse(readFileSync(path, "utf-8")));
  roomMaps.set(roomName, parsed);
  return parsed;
}

export function isRoomName(roomName: string): roomName is RoomName {
  return Object.values(ROOM_NAMES).includes(roomName as RoomName);
}

export function hasInitialRoomState(state: RoomState | undefined): boolean {
  return Boolean(state?.players && state?.chat);
}

export async function waitForInitialState(
  room: Room<RoomState>,
): Promise<void> {
  if (hasInitialRoomState(room.state)) return;
  await new Promise<void>((resolve) => {
    room.onStateChange.once(() => resolve());
  });
  if (!hasInitialRoomState(room.state)) {
    throw new Error("room state was not initialized by the server");
  }
}

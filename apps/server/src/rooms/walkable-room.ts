import type { Client } from "@colyseus/core";
import { applyDir, isWalkable, portalAt, type ParsedMap } from "@tu/map-engine";
import { RoomState, type MoveMessage, type RoomName } from "@tu/shared";
import { BaseRoom } from "./base-room.js";

export interface AuthedUser {
  id: string;
  username: string;
  walletBalance: number;
}

export abstract class WalkableRoom extends BaseRoom {
  protected map!: ParsedMap;

  protected configureWalkableRoom(roomName: RoomName, map: ParsedMap) {
    Reflect.set(this, "state", new RoomState());
    this.state.roomName = roomName;
    this.map = map;
    this.registerChatHandler();

    this.onMessage<MoveMessage>("move", (client, msg) => {
      this.handleMove(client, msg);
    });
  }

  /** Exposed for tests. */
  handleMove(client: Client, msg: MoveMessage) {
    const player = this.state.players.get(client.sessionId);
    if (!player) return;
    const dir = msg?.dir;
    if (dir !== "up" && dir !== "down" && dir !== "left" && dir !== "right") {
      return;
    }
    const next = applyDir(player.x, player.y, dir);
    if (!isWalkable(this.map, next.x, next.y)) return;

    player.x = next.x;
    player.y = next.y;
    player.facing = dir;

    const portal = portalAt(this.map, next.x, next.y);
    if (portal) {
      client.send("transition", { room: portal });
    }
  }
}

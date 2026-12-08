import type { Client } from "@colyseus/core";
import { ROOM_NAMES, type WelcomeEvent } from "@tu/shared";
import { getClubhouseMap } from "../maps.js";
import { WalkableRoom, type AuthedUser } from "./walkable-room.js";

const BBS_TERMINAL = { minX: 6, maxX: 17, minY: 4, maxY: 6 };

export class ClubhouseRoom extends WalkableRoom {
  onCreate() {
    this.configureWalkableRoom(ROOM_NAMES.clubhouse, getClubhouseMap());

    this.onMessage("interact", (client) => {
      this.handleInteract(client);
    });
  }

  async onJoin(client: Client, _options: unknown, user: AuthedUser) {
    this.userIds.set(client.sessionId, user.id);
    this.addPlayer(
      client,
      user.username,
      user.walletBalance,
      this.map.spawn.x,
      this.map.spawn.y,
    );
    const welcome: WelcomeEvent = {
      sessionId: client.sessionId,
      username: user.username,
      balance: user.walletBalance,
    };
    client.send("welcome", welcome);
  }

  onLeave(client: Client) {
    this.removePlayer(client);
  }

  handleInteract(client: Client) {
    const player = this.state.players.get(client.sessionId);
    if (!player) return;
    if (!isNearRect(player.x, player.y, BBS_TERMINAL)) return;
    client.send("bbs:open", {});
  }
}

function isNearRect(
  x: number,
  y: number,
  rect: { minX: number; maxX: number; minY: number; maxY: number },
): boolean {
  return (
    x >= rect.minX - 1 &&
    x <= rect.maxX + 1 &&
    y >= rect.minY - 1 &&
    y <= rect.maxY + 1
  );
}

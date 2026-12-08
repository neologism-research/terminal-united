import type { Client } from "@colyseus/core";
import { ROOM_NAMES, type WelcomeEvent } from "@tu/shared";
import { getHubMap } from "../maps.js";
import { WalkableRoom, type AuthedUser } from "./walkable-room.js";

export class HubRoom extends WalkableRoom {
  onCreate() {
    this.configureWalkableRoom(ROOM_NAMES.hub, getHubMap());
  }

  async onJoin(client: Client, _options: unknown, user: AuthedUser) {
    this.userIds.set(client.sessionId, user.id);
    const spawn = this.map.spawn;
    this.addPlayer(client, user.username, user.walletBalance, spawn.x, spawn.y);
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
}

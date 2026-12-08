import type { Client } from "@colyseus/core";
import {
  MAX_BET,
  MIN_BET,
  ROOM_NAMES,
  type BetMessage,
  type CasinoResultEvent,
  type WelcomeEvent,
} from "@tu/shared";
import { findUserById, updateUserWalletBalance } from "../db/users.js";
import { playRound, randomDraw, settle } from "../games/blackjack.js";
import { getCasinoMap } from "../maps.js";
import { WalkableRoom, type AuthedUser } from "./walkable-room.js";

const BLACKJACK_TABLE = { minX: 7, maxX: 17, minY: 4, maxY: 6 };

export class CasinoRoom extends WalkableRoom {
  onCreate() {
    this.configureWalkableRoom(ROOM_NAMES.casino, getCasinoMap());

    this.onMessage<BetMessage>("bet", async (client, msg) => {
      await this.handleBet(client, msg);
    });
    this.onMessage("interact", (client) => {
      this.handleInteract(client);
    });
  }

  async onJoin(client: Client, _opts: unknown, user: AuthedUser) {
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
    if (!isNearRect(player.x, player.y, BLACKJACK_TABLE)) return;
    client.send("casino:tables", {
      tables: [
        {
          id: "main",
          name: "Main Blackjack",
          minBet: MIN_BET,
          maxBet: MAX_BET,
        },
        {
          id: "quiet",
          name: "Quiet Blackjack",
          minBet: MIN_BET,
          maxBet: MAX_BET,
        },
      ],
    });
  }

  /** Exposed for tests. */
  async handleBet(client: Client, msg: BetMessage) {
    const amount = Number(msg?.amount);
    if (!Number.isInteger(amount) || amount < MIN_BET || amount > MAX_BET) {
      client.send("error", { error: "invalid bet" });
      return;
    }
    const userId = this.userIds.get(client.sessionId);
    const player = this.state.players.get(client.sessionId);
    if (!userId || !player) return;

    // Authoritative balance read.
    const dbUser = await findUserById(userId);
    if (!dbUser) return;
    if (dbUser.walletBalance < amount) {
      client.send("error", { error: "insufficient balance" });
      return;
    }

    const round = playRound(randomDraw());
    const delta = settle(amount, round.outcome);
    const newBalance = dbUser.walletBalance + delta;
    if (newBalance < 0) {
      // Defensive: should never happen, since delta is bounded by bet ≤ balance.
      client.send("error", { error: "balance constraint violated" });
      return;
    }

    await updateUserWalletBalance(userId, newBalance);
    player.balance = newBalance;

    const result: CasinoResultEvent = {
      outcome: round.outcome,
      delta,
      balance: newBalance,
      player: round.player,
      dealer: round.dealer,
    };
    client.send("casino:result", result);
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

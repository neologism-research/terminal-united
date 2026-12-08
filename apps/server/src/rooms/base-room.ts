import { Room, type Client } from "@colyseus/core";
import { ArraySchema } from "@colyseus/schema";
import {
  CHAT_HISTORY,
  CHAT_MAX_LEN,
  ChatMessageState,
  PlayerState,
  PROXIMITY_CHAT_RADIUS,
  RoomState,
  type ChatEvent,
  type ChatSendMessage,
} from "@tu/shared";
import { resolveToken } from "../auth.js";
import { findUserById } from "../db/users.js";

interface GlobalChatSnapshot {
  from: string;
  text: string;
  at: number;
  channel: "global" | "system";
}

/** Base behavior shared by HubRoom + CasinoRoom: auth, chat, state. */
export abstract class BaseRoom extends Room<RoomState> {
  private static readonly liveRooms = new Set<BaseRoom>();
  private static readonly globalChatHistory: GlobalChatSnapshot[] = [];

  /** Map of sessionId → DB userId. */
  protected readonly userIds = new Map<string, string>();

  async onAuth(_client: Client, options: { token?: string }) {
    const token = options?.token ?? "";
    const userId = await resolveToken(token);
    if (!userId) throw new Error("unauthenticated");
    const user = await findUserById(userId);
    if (!user) throw new Error("user not found");
    return user; // attached to client.auth
  }

  protected registerChatHandler() {
    BaseRoom.liveRooms.add(this);
    this.hydrateGlobalChat();

    this.onMessage<ChatSendMessage>("chat", (client, msg) => {
      const text = String(msg?.text ?? "")
        .slice(0, CHAT_MAX_LEN)
        .trim();
      if (!text) return;
      const player = this.state.players.get(client.sessionId);
      if (!player) return;
      const channel = msg?.channel === "proximity" ? "proximity" : "global";
      const chat: ChatEvent = {
        from: player.username,
        text,
        at: Date.now(),
        channel,
      };
      if (channel === "proximity") {
        this.sendProximityChat(client, chat);
      } else {
        BaseRoom.appendGlobalChat(chat);
      }
    });
  }

  onDispose() {
    BaseRoom.liveRooms.delete(this);
  }

  protected addPlayer(
    client: Client,
    username: string,
    balance: number,
    x: number,
    y: number,
  ): PlayerState {
    const p = new PlayerState();
    p.username = username;
    p.balance = balance;
    p.x = x;
    p.y = y;
    this.state.players.set(client.sessionId, p);
    return p;
  }

  protected removePlayer(client: Client) {
    this.state.players.delete(client.sessionId);
    this.userIds.delete(client.sessionId);
  }

  private hydrateGlobalChat() {
    for (const chat of BaseRoom.globalChatHistory) {
      this.pushChatToState(chat);
    }
  }

  private static appendGlobalChat(chat: ChatEvent) {
    const snapshot: GlobalChatSnapshot = {
      from: chat.from,
      text: chat.text,
      at: chat.at,
      channel: chat.channel === "system" ? "system" : "global",
    };
    BaseRoom.globalChatHistory.push(snapshot);
    while (BaseRoom.globalChatHistory.length > CHAT_HISTORY) {
      BaseRoom.globalChatHistory.shift();
    }
    for (const room of BaseRoom.liveRooms) {
      room.pushChatToState(snapshot);
    }
  }

  private pushChatToState(chat: GlobalChatSnapshot) {
    const stateChat = new ChatMessageState();
    stateChat.from = chat.from;
    stateChat.text = chat.text;
    stateChat.at = chat.at;
    stateChat.channel = chat.channel;
    const arr = this.state.chat as ArraySchema<ChatMessageState>;
    arr.push(stateChat);
    while (arr.length > CHAT_HISTORY) arr.shift();
  }

  private sendProximityChat(client: Client, chat: ChatEvent) {
    const player = this.state.players.get(client.sessionId);
    if (!player) return;
    for (const recipient of this.clients) {
      const other = this.state.players.get(recipient.sessionId);
      if (!other) continue;
      const distance = Math.hypot(player.x - other.x, player.y - other.y);
      if (distance <= PROXIMITY_CHAT_RADIUS) {
        recipient.send("chat:event", chat);
      }
    }
  }
}

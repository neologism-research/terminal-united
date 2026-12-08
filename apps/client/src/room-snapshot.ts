import type {
  ChatEvent,
  ChatMessageState,
  PlayerState,
  RoomState,
} from "@tu/shared";

export interface PlayerView {
  sessionId: string;
  username: string;
  x: number;
  y: number;
  facing: string;
  balance: number;
}

export interface ChatView {
  from: string;
  text: string;
  at: number;
  channel: ChatEvent["channel"];
}

export interface RoomSnapshot {
  roomName: string;
  players: PlayerView[];
  chat: ChatView[];
}

export function snapshotRoomState(state: RoomState): RoomSnapshot {
  const players: PlayerView[] = [];
  state.players.forEach((player: PlayerState, sessionId: string) => {
    players.push({
      sessionId,
      username: player.username,
      x: player.x,
      y: player.y,
      facing: player.facing,
      balance: player.balance,
    });
  });

  const chat: ChatView[] = [];
  for (const line of Array.from(state.chat)) chat.push(snapshotChatLine(line));

  return { roomName: state.roomName, players, chat };
}

export function sliceChatLines(
  chat: ChatView[],
  localChat: ChatEvent[],
  max: number,
): string[] {
  const lines = [...chat, ...localChat]
    .sort((a, b) => a.at - b.at)
    .slice(-Math.max(0, max));
  return lines.map(
    (line) => `${channelTag(line.channel)} ${line.from}: ${line.text}`,
  );
}

function snapshotChatLine(line: ChatMessageState): ChatView {
  return {
    from: line.from,
    text: line.text,
    at: line.at,
    channel: normalizeChannel(line.channel),
  };
}

function normalizeChannel(channel: string): ChatEvent["channel"] {
  if (channel === "proximity" || channel === "system") return channel;
  return "global";
}

function channelTag(channel: ChatEvent["channel"]): string {
  if (channel === "proximity") return "[N]";
  if (channel === "system") return "[*]";
  return "[G]";
}

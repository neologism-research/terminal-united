import type { ParsedMap } from "@tu/map-engine";
import type { ChatEvent } from "@tu/shared";
import { CHAT_HISTORY } from "@tu/shared";
import chalk from "chalk";
import { Box, Text } from "ink";
import type { PlayerView, RoomSnapshot } from "./room-snapshot.js";
import { sliceChatLines } from "./room-snapshot.js";

const SIDEBAR_WIDTH = 32;
const MAP_COLORS = {
  wall: "#64748b",
  floor: "#1f2937",
  portalCasino: "#f59e0b",
  portalClubhouse: "#38bdf8",
  label: "#cbd5e1",
  me: "#22c55e",
  other: "#a78bfa",
} as const;

export function HudView({
  map,
  snapshot,
  mySessionId,
  localChat,
  status,
  prompt,
  columns,
  rows,
}: Readonly<{
  map: ParsedMap | null;
  snapshot: RoomSnapshot | null;
  mySessionId: string | null;
  localChat: ChatEvent[];
  status: string;
  prompt: string | null;
  columns: number;
  rows: number;
}>) {
  const mapWidth = Math.max(20, columns - SIDEBAR_WIDTH - 2);
  const contentHeight = Math.max(8, rows - 2);
  return (
    <Box flexDirection="column">
      <Box flexDirection="row" height={contentHeight}>
        <MapView
          map={map}
          snapshot={snapshot}
          mySessionId={mySessionId}
          width={mapWidth}
          height={contentHeight}
        />
        <Sidebar
          snapshot={snapshot}
          mySessionId={mySessionId}
          localChat={localChat}
          height={contentHeight}
        />
      </Box>
      <Box backgroundColor="blue" width={columns}>
        <Text color="white" wrap="truncate">
          {prompt ?? status}
        </Text>
      </Box>
    </Box>
  );
}

function MapView({
  map,
  snapshot,
  mySessionId,
  width,
  height,
}: Readonly<{
  map: ParsedMap | null;
  snapshot: RoomSnapshot | null;
  mySessionId: string | null;
  width: number;
  height: number;
}>) {
  const mapText = buildMapText(
    map,
    snapshot?.players ?? [],
    mySessionId,
    width,
    height,
  );
  return (
    <Box borderStyle="round" borderColor="cyan" width={width} height={height}>
      <Text>{mapText}</Text>
    </Box>
  );
}

function Sidebar({
  snapshot,
  mySessionId,
  localChat,
  height,
}: Readonly<{
  snapshot: RoomSnapshot | null;
  mySessionId: string | null;
  localChat: ChatEvent[];
  height: number;
}>) {
  const players = snapshot?.players ?? [];
  const me = players.find((player) => player.sessionId === mySessionId);
  const reserved = 8 + players.length;
  const chatLines = sliceChatLines(
    snapshot?.chat ?? [],
    localChat,
    Math.max(0, height - reserved),
  );

  return (
    <Box
      borderStyle="round"
      borderColor="blue"
      flexDirection="column"
      width={SIDEBAR_WIDTH}
      height={height}
    >
      <Text bold color="cyan" wrap="truncate">
        # {(snapshot?.roomName ?? "connecting").toUpperCase()}
      </Text>
      <Text color="yellow" wrap="truncate">
        {me ? `${me.username} ${me.balance} Credits` : "joining..."}
      </Text>
      <Text color="gray">{"-".repeat(SIDEBAR_WIDTH)}</Text>
      <Text bold>PLAYERS</Text>
      {players.map((player) => (
        <Text key={player.sessionId} wrap="truncate">
          {" "}
          {player.username}
        </Text>
      ))}
      <Text color="gray">{"-".repeat(SIDEBAR_WIDTH)}</Text>
      <Text bold>CHAT (T global, Y near)</Text>
      {chatLines.slice(-CHAT_HISTORY).map((line, index) => (
        <Text key={`${line}-${index}`} wrap="truncate">
          {line}
        </Text>
      ))}
    </Box>
  );
}

function buildMapText(
  map: ParsedMap | null,
  players: PlayerView[],
  mySessionId: string | null,
  width: number,
  height: number,
): string {
  const contentWidth = Math.max(1, width - 2);
  const contentHeight = Math.max(1, height - 2);
  if (!map) return "Loading map...".padEnd(contentWidth, " ");

  const output: string[][] = [];
  for (let y = 0; y < contentHeight; y++) {
    const source = map.visuals[y] ?? [];
    const row = Array.from(
      { length: contentWidth },
      (_, x) => source[x] ?? " ",
    );
    output.push(row);
  }

  for (const player of players) {
    if (
      player.x < 0 ||
      player.y < 0 ||
      player.x >= contentWidth ||
      player.y >= contentHeight
    )
      continue;
    output[player.y][player.x] = player.sessionId === mySessionId ? "@" : "&";
  }

  return output
    .map((row) => row.map((glyph) => colorizeGlyph(glyph)).join(""))
    .join("\n");
}

function colorizeGlyph(glyph: string): string {
  if (glyph === "@") return chalk.hex(MAP_COLORS.me).bold(glyph);
  if (glyph === "&") return chalk.hex(MAP_COLORS.other).bold(glyph);
  if (glyph === "#") return chalk.hex(MAP_COLORS.wall)(glyph);
  if (glyph === "C") return chalk.hex(MAP_COLORS.portalCasino).bold(glyph);
  if (glyph === "B") return chalk.hex(MAP_COLORS.portalClubhouse).bold(glyph);
  if (glyph === "." || glyph === " ") return chalk.hex(MAP_COLORS.floor)(glyph);
  return chalk.hex(MAP_COLORS.label).bold(glyph);
}

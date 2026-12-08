import type { CasinoResultEvent } from "@tu/shared";
import { Box, Text } from "ink";

export interface CasinoTable {
  id: string;
  name: string;
  minBet: number;
  maxBet: number;
}

export type CasinoScreenState =
  | { kind: "tables"; tables: CasinoTable[]; message: string | null }
  | {
      kind: "blackjack";
      table: CasinoTable;
      betInput: string | null;
      message: string | null;
      results: CasinoResultEvent[];
    };

const DEFAULT_TABLES: CasinoTable[] = [
  { id: "main", name: "Main Blackjack", minBet: 1, maxBet: 500 },
];

type CasinoScreenProps = Readonly<{ state: CasinoScreenState }>;
type CasinoTablesProps = Readonly<{
  state: Extract<CasinoScreenState, { kind: "tables" }>;
}>;
type BlackjackTableProps = Readonly<{
  state: Extract<CasinoScreenState, { kind: "blackjack" }>;
}>;
type RoundResultProps = Readonly<{ result: CasinoResultEvent }>;

export function CasinoScreen({ state }: CasinoScreenProps) {
  if (state.kind === "tables") return <CasinoTables state={state} />;
  return <BlackjackTable state={state} />;
}

export function parseTables(rawTables: unknown[] | undefined): CasinoTable[] {
  const tables = (rawTables ?? DEFAULT_TABLES).filter(isCasinoTable);
  return tables.length > 0 ? tables : DEFAULT_TABLES;
}

function CasinoTables({ state }: CasinoTablesProps) {
  return (
    <Box flexDirection="column" paddingX={1} paddingY={1}>
      <Text bold color="magenta">
        BLACKJACK TABLES
      </Text>
      <Text color="gray">Press a table number to sit, Esc return</Text>
      {state.message ? <Text color="yellow">{state.message}</Text> : null}
      <Box marginTop={1} flexDirection="column">
        {state.tables.map((table, index) => (
          <Text key={table.id}>
            {index + 1}. {table.name} {table.minBet}-{table.maxBet} Credits
          </Text>
        ))}
      </Box>
    </Box>
  );
}

function BlackjackTable({ state }: BlackjackTableProps) {
  const betPrompt =
    state.betInput === null ? null : (
      <Text color="yellow">Bet amount: {state.betInput}_</Text>
    );
  return (
    <Box flexDirection="column" paddingX={1} paddingY={1}>
      <Text bold color="magenta">
        {state.table.name.toUpperCase()}
      </Text>
      <Text color="gray">B bet, Esc leave table</Text>
      {state.message ? <Text color="yellow">{state.message}</Text> : null}
      {betPrompt}
      <Box marginTop={1} flexDirection="column">
        {state.results.length === 0 ? (
          <Text color="gray">No hands played yet.</Text>
        ) : null}
        {state.results.slice(-12).map((result, index) => (
          <RoundResult key={resultKey(result)} result={result} />
        ))}
      </Box>
    </Box>
  );
}

function RoundResult({ result }: RoundResultProps) {
  const color = outcomeColor(result.outcome);
  const delta = formatDelta(result.delta);
  return (
    <Box flexDirection="column" marginBottom={1}>
      <Text>
        Player {result.player.join(",")} (={total(result.player)}) | Dealer{" "}
        {result.dealer.join(",")} (={total(result.dealer)})
      </Text>
      <Text color={color}>
        {result.outcome.toUpperCase()} Delta {delta} Balance {result.balance}
      </Text>
    </Box>
  );
}

function outcomeColor(
  outcome: CasinoResultEvent["outcome"],
): "green" | "red" | "yellow" {
  switch (outcome) {
    case "win":
      return "green";
    case "lose":
      return "red";
    case "push":
      return "yellow";
  }
}

function formatDelta(delta: number): string {
  if (delta >= 0) return `+${delta}`;
  return String(delta);
}

function resultKey(result: CasinoResultEvent): string {
  return `${result.outcome}-${result.delta}-${result.balance}-${result.player.join(".")}-${result.dealer.join(".")}`;
}

function isCasinoTable(value: unknown): value is CasinoTable {
  if (!value || typeof value !== "object") return false;
  const table = value as Record<string, unknown>;
  return (
    typeof table.id === "string" &&
    typeof table.name === "string" &&
    typeof table.minBet === "number" &&
    typeof table.maxBet === "number"
  );
}

function total(cards: number[]): number {
  let totalValue = cards.reduce((sum, card) => sum + cardValue(card), 0);
  let aces = cards.filter((card) => card === 1).length;
  while (totalValue > 21 && aces > 0) {
    totalValue -= 10;
    aces -= 1;
  }
  return totalValue;
}

function cardValue(card: number): number {
  if (card === 1) return 11;
  return Math.min(card, 10);
}

import type { ParsedMap } from "@tu/map-engine";
import {
  ROOM_NAMES,
  type CasinoResultEvent,
  type ChatEvent,
  type ChatSendMessage,
  type RoomName,
  type RoomState,
} from "@tu/shared";
import { Client, Room } from "colyseus.js";
import { Box, Text, useApp, useInput } from "ink";
import Gradient from "ink-gradient";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  createPost,
  listPosts,
  login,
  register,
  type AuthResult,
} from "./api.js";
import { BbsScreen, emptyBbsState, type BbsScreenState } from "./bbs-ui.js";
import {
  CasinoScreen,
  parseTables,
  type CasinoScreenState,
} from "./casino-ui.js";
import { SERVER_WS } from "./config.js";
import { appendTextInput, directionFromInput } from "./input-keys.js";
import {
  AuthScreen,
  initialAuthForm,
  type AuthFormState,
} from "./login-prompt.js";
import { HudView } from "./renderer.js";
import {
  fetchRoomMap,
  hasInitialRoomState,
  isRoomName,
  waitForInitialState,
} from "./room-maps.js";
import { snapshotRoomState, type RoomSnapshot } from "./room-snapshot.js";

type ClientRoom = Room<RoomState>;
type ScreenMode =
  | "auth"
  | "connecting"
  | "world"
  | "chat"
  | "bbs"
  | "casino"
  | "fatal";

interface ChatDraft {
  channel: NonNullable<ChatSendMessage["channel"]>;
  text: string;
}

const HOTKEY_STATUS =
  "WASD/arrows move. T global chat. Y nearby chat. P play/use. C casino. B clubhouse. Q quit.";

export function TerminalUnitedApp() {
  const { exit } = useApp();
  const { columns, rows } = useTerminalSize();
  const [screen, setScreen] = useState<ScreenMode>("auth");
  const [fatal, setFatal] = useState<string | null>(null);
  const [authForm, setAuthForm] = useState<AuthFormState>(initialAuthForm);
  const [auth, setAuth] = useState<AuthResult | null>(null);
  const [snapshot, setSnapshot] = useState<RoomSnapshot | null>(null);
  const [map, setMap] = useState<ParsedMap | null>(null);
  const [mySessionId, setMySessionId] = useState<string | null>(null);
  const [status, setStatus] = useState(HOTKEY_STATUS);
  const [localChat, setLocalChat] = useState<ChatEvent[]>([]);
  const [chatDraft, setChatDraft] = useState<ChatDraft>({
    channel: "global",
    text: "",
  });
  const [bbs, setBbs] = useState<BbsScreenState>(emptyBbsState);
  const [casino, setCasino] = useState<CasinoScreenState | null>(null);
  const activeChatLabel =
    chatDraft.channel === "proximity" ? "nearby" : "global";
  const hudPrompt =
    screen === "chat" ? `${activeChatLabel} > ${chatDraft.text}_` : null;

  const clientRef = useRef<Client | null>(null);
  const roomRef = useRef<ClientRoom | null>(null);
  const authRef = useRef<AuthResult | null>(null);
  const transitioningRef = useRef(false);
  const transitionToRoomRef = useRef<(roomName: RoomName) => Promise<void>>(
    async () => undefined,
  );

  useEffect(() => {
    authRef.current = auth;
  }, [auth]);

  const showFatal = useCallback((error: unknown) => {
    process.exitCode = 1;
    setFatal(error instanceof Error ? error.message : String(error));
    setScreen("fatal");
  }, []);

  const refreshBbsPosts = useCallback(async (nextStatus = "Loaded posts.") => {
    setBbs((current) => ({
      ...current,
      loading: true,
      status: "Loading posts...",
    }));
    try {
      const posts = await listPosts();
      setBbs({ posts, loading: false, status: nextStatus, compose: null });
    } catch (error) {
      setBbs((current) => ({
        ...current,
        loading: false,
        status: error instanceof Error ? error.message : String(error),
      }));
    }
  }, []);

  const loadBbs = useCallback(async () => {
    setScreen("bbs");
    setBbs({ ...emptyBbsState, loading: true, status: "Loading posts..." });
    await refreshBbsPosts("Loaded posts.");
  }, [refreshBbsPosts]);

  const attachRoom = useCallback(
    (joined: ClientRoom) => {
      roomRef.current = joined;
      setMySessionId(joined.sessionId);
      if (hasInitialRoomState(joined.state))
        setSnapshot(snapshotRoomState(joined.state));

      joined.onStateChange((state) => setSnapshot(snapshotRoomState(state)));
      joined.onMessage("welcome", () => setStatus(HOTKEY_STATUS));
      joined.onMessage("transition", (message: { room: string }) => {
        if (isRoomName(message.room))
          void transitionToRoomRef.current(message.room);
      });
      joined.onMessage("casino:tables", (message: { tables?: unknown[] }) => {
        setCasino({
          kind: "tables",
          tables: parseTables(message.tables),
          message: null,
        });
        setScreen("casino");
      });
      joined.onMessage("bbs:open", () => {
        void loadBbs();
      });
      joined.onMessage("chat:event", (message: ChatEvent) => {
        setLocalChat((current) => [...current.slice(-20), message]);
      });
      joined.onMessage("casino:result", (message: CasinoResultEvent) => {
        setCasino((current) =>
          current?.kind === "blackjack"
            ? {
                ...current,
                results: [...current.results, message],
                message: null,
              }
            : current,
        );
      });
      joined.onMessage("error", (message: { error?: string }) => {
        const error = message.error ?? "Unknown server error";
        setStatus(error);
        setCasino((current) =>
          current?.kind === "blackjack"
            ? { ...current, message: error }
            : current,
        );
      });
    },
    [loadBbs],
  );

  const transitionToRoom = useCallback(
    async (roomName: RoomName) => {
      const currentRoom = roomRef.current;
      const client = clientRef.current;
      const currentAuth = authRef.current;
      if (!currentRoom || !client || !currentAuth || transitioningRef.current)
        return;
      if (snapshot?.roomName === roomName) return;

      transitioningRef.current = true;
      setScreen("connecting");
      setStatus(`Traveling to ${roomName}...`);
      setLocalChat([]);
      setCasino(null);
      try {
        currentRoom.removeAllListeners();
        await currentRoom.leave(true);
        const joined = await client.joinOrCreate<RoomState>(roomName, {
          token: currentAuth.token,
        });
        attachRoom(joined);
        await waitForInitialState(joined);
        setSnapshot(snapshotRoomState(joined.state));
        const loadedRoom = isRoomName(joined.state.roomName)
          ? joined.state.roomName
          : roomName;
        setMap(await fetchRoomMap(loadedRoom));
        setScreen("world");
        setStatus(HOTKEY_STATUS);
      } catch (error) {
        showFatal(error);
      } finally {
        transitioningRef.current = false;
      }
    },
    [attachRoom, showFatal, snapshot?.roomName],
  );

  useEffect(() => {
    transitionToRoomRef.current = transitionToRoom;
  }, [transitionToRoom]);

  useEffect(() => {
    if (!auth) return undefined;
    let cancelled = false;
    const client = new Client(SERVER_WS);
    clientRef.current = client;

    setScreen("connecting");
    setStatus("Joining hub...");
    void (async () => {
      const joined = await client.joinOrCreate<RoomState>(ROOM_NAMES.hub, {
        token: auth.token,
      });
      if (cancelled) {
        await joined.leave(true);
        return;
      }
      attachRoom(joined);
      await waitForInitialState(joined);
      setSnapshot(snapshotRoomState(joined.state));
      setMap(await fetchRoomMap(ROOM_NAMES.hub));
      setScreen("world");
      setStatus(HOTKEY_STATUS);
    })().catch(showFatal);

    return () => {
      cancelled = true;
      const room = roomRef.current;
      room?.removeAllListeners();
      void room?.leave(true);
    };
  }, [attachRoom, auth, showFatal]);

  useInput((input, key) => {
    if (key.ctrl && input.toLowerCase() === "c") {
      exit();
      return;
    }

    if (screen === "fatal") {
      if (input.toLowerCase() === "q" || key.return || key.escape) exit();
      return;
    }

    if (screen === "auth") {
      void handleAuthInput(input, key);
      return;
    }

    if (screen === "connecting") return;
    if (screen === "chat") {
      handleChatInput(input, key);
      return;
    }
    if (screen === "bbs") {
      void handleBbsInput(input, key);
      return;
    }
    if (screen === "casino") {
      handleCasinoInput(input, key);
      return;
    }

    handleWorldInput(input, key, exit);
  });

  if (screen === "auth") return <AuthScreen form={authForm} />;
  if (screen === "fatal")
    return <FatalScreen message={fatal ?? "Unknown error"} />;
  if (screen === "connecting") return <LoadingScreen status={status} />;
  if (screen === "bbs") return <BbsScreen state={bbs} />;
  if (screen === "casino" && casino) return <CasinoScreen state={casino} />;

  return (
    <HudView
      map={map}
      snapshot={snapshot}
      mySessionId={mySessionId}
      localChat={localChat}
      status={status}
      prompt={hudPrompt}
      columns={columns}
      rows={rows}
    />
  );

  async function handleAuthInput(
    input: string,
    key: {
      return: boolean;
      escape: boolean;
      backspace: boolean;
      delete: boolean;
      tab: boolean;
      ctrl: boolean;
    },
  ) {
    if (authForm.busy) return;

    if (authForm.step === "choice") {
      const nextMode = input.toLowerCase();
      if (nextMode === "l" || nextMode === "r") {
        setAuthForm((current) => ({
          ...current,
          mode: nextMode === "r" ? "register" : "login",
          step: "username",
          error: null,
        }));
      }
      return;
    }

    if (key.escape) {
      setAuthForm((current) => ({
        ...current,
        step: "choice",
        password: "",
        error: null,
      }));
      return;
    }

    if (authForm.step === "username") {
      if (key.return) {
        setAuthForm((current) => ({
          ...current,
          step: "password",
          error: null,
        }));
        return;
      }
      setAuthForm((current) => ({
        ...current,
        username: appendTextInput(current.username, input, key, {
          maxLength: 20,
        }),
        error: null,
      }));
      return;
    }

    if (key.return) {
      await submitAuth();
      return;
    }
    setAuthForm((current) => ({
      ...current,
      password: appendTextInput(current.password, input, key, {
        maxLength: 200,
      }),
      error: null,
    }));
  }

  async function submitAuth() {
    const username = authForm.username.trim();
    const password = authForm.password;
    if (!username || !password) {
      setAuthForm((current) => ({
        ...current,
        error: "Username and password are required.",
      }));
      return;
    }

    setAuthForm((current) => ({ ...current, busy: true, error: null }));
    try {
      const action = authForm.mode === "register" ? register : login;
      const result = await action(username, password);
      setAuth(result);
      setStatus(
        `Welcome, ${result.user.username}. Balance: ${result.user.walletBalance} Credits`,
      );
    } catch (error) {
      setAuthForm((current) => ({
        ...current,
        busy: false,
        error: error instanceof Error ? error.message : String(error),
      }));
    }
  }

  function handleWorldInput(
    input: string,
    key: { return: boolean; escape: boolean },
    close: () => void,
  ) {
    const normalized = input.toLowerCase();
    const room = roomRef.current;
    if (!room) return;
    if (normalized === "q") {
      close();
      return;
    }
    if (normalized === "t" || normalized === "y") {
      setChatDraft({
        channel: normalized === "y" ? "proximity" : "global",
        text: "",
      });
      setScreen("chat");
      return;
    }
    if (normalized === "p" || key.return) {
      room.send("interact", {});
      return;
    }
    if (normalized === "c") {
      void transitionToRoom(ROOM_NAMES.casino);
      return;
    }
    if (normalized === "b") {
      void transitionToRoom(ROOM_NAMES.clubhouse);
      return;
    }
    const dir = directionFromInput(input, key);
    if (dir) room.send("move", { dir });
  }

  function handleChatInput(
    input: string,
    key: {
      return: boolean;
      escape: boolean;
      backspace: boolean;
      delete: boolean;
      tab: boolean;
      ctrl: boolean;
    },
  ) {
    if (key.escape) {
      setScreen("world");
      return;
    }
    if (key.return) {
      const text = chatDraft.text.trim();
      if (text)
        roomRef.current?.send("chat", { text, channel: chatDraft.channel });
      setChatDraft((current) => ({ ...current, text: "" }));
      setScreen("world");
      return;
    }
    setChatDraft((current) => ({
      ...current,
      text: appendTextInput(current.text, input, key, { maxLength: 180 }),
    }));
  }

  async function handleBbsInput(
    input: string,
    key: {
      return: boolean;
      escape: boolean;
      backspace: boolean;
      delete: boolean;
      tab: boolean;
      ctrl: boolean;
    },
  ) {
    if (bbs.compose) {
      await handleBbsComposeInput(input, key, bbs.compose);
      return;
    }

    await handleBbsBrowsingInput(input, key);
  }

  async function handleBbsComposeInput(
    input: string,
    key: {
      return: boolean;
      escape: boolean;
      backspace: boolean;
      delete: boolean;
      tab: boolean;
      ctrl: boolean;
    },
    compose: NonNullable<BbsScreenState["compose"]>,
  ) {
    if (key.escape) {
      setBbs((current) => ({ ...current, compose: null, status: null }));
      return;
    }

    if (key.return) {
      await submitBbsCompose(compose);
      return;
    }

    setBbs((current) => ({
      ...current,
      status: null,
      compose: current.compose
        ? {
            ...current.compose,
            input: appendTextInput(current.compose.input, input, key, {
              maxLength: 500,
            }),
          }
        : null,
    }));
  }

  async function submitBbsCompose(
    compose: NonNullable<BbsScreenState["compose"]>,
  ) {
    if (compose.field === "title") {
      const title = compose.input.trim();
      if (title) {
        setBbs((current) => ({
          ...current,
          status: null,
          compose: { field: "body", title, input: "" },
        }));
      } else {
        setBbs((current) => ({ ...current, status: "Title is required." }));
      }
      return;
    }

    const body = compose.input.trim();
    if (!body) {
      setBbs((current) => ({ ...current, status: "Body is required." }));
      return;
    }
    await submitBbsPost(compose.title, body);
  }

  async function handleBbsBrowsingInput(
    input: string,
    key: { escape: boolean },
  ) {
    if (key.escape) {
      setScreen("world");
      setStatus(HOTKEY_STATUS);
      return;
    }

    const normalized = input.toLowerCase();
    if (normalized === "n") {
      setBbs((current) => ({
        ...current,
        status: null,
        compose: { field: "title", title: "", input: "" },
      }));
      return;
    }
    if (normalized === "r") await refreshBbsPosts("Refreshed posts.");
  }

  async function submitBbsPost(title: string, body: string) {
    const currentAuth = authRef.current;
    if (!currentAuth) return;
    setBbs((current) => ({ ...current, loading: true, status: "Posting..." }));
    try {
      await createPost(currentAuth.token, title, body);
      await refreshBbsPosts("Posted.");
    } catch (error) {
      setBbs((current) => ({
        ...current,
        loading: false,
        status: error instanceof Error ? error.message : String(error),
      }));
    }
  }

  function handleCasinoInput(
    input: string,
    key: {
      return: boolean;
      escape: boolean;
      backspace: boolean;
      delete: boolean;
      tab: boolean;
      ctrl: boolean;
    },
  ) {
    if (!casino) {
      setScreen("world");
      return;
    }

    if (casino.kind === "tables") {
      handleCasinoTablesInput(input, key, casino);
      return;
    }

    handleBlackjackInput(input, key, casino);
  }

  function handleCasinoTablesInput(
    input: string,
    key: { escape: boolean },
    tablesState: Extract<CasinoScreenState, { kind: "tables" }>,
  ) {
    if (key.escape) {
      setCasino(null);
      setScreen("world");
      return;
    }

    const index = Number(input) - 1;
    if (Number.isInteger(index) && tablesState.tables[index]) {
      setCasino({
        kind: "blackjack",
        table: tablesState.tables[index],
        betInput: null,
        message: null,
        results: [],
      });
    }
  }

  function handleBlackjackInput(
    input: string,
    key: {
      return: boolean;
      escape: boolean;
      backspace: boolean;
      delete: boolean;
      tab: boolean;
      ctrl: boolean;
    },
    blackjack: Extract<CasinoScreenState, { kind: "blackjack" }>,
  ) {
    if (blackjack.betInput === null) {
      handleBlackjackCommand(input, key, blackjack);
      return;
    }

    if (key.escape) {
      setCasino({ ...blackjack, betInput: null, message: null });
      return;
    }

    if (key.return) {
      submitBetInput(blackjack);
      return;
    }

    setCasino({
      ...blackjack,
      betInput: appendTextInput(blackjack.betInput, input, key, {
        maxLength: 8,
        numbersOnly: true,
      }),
    });
  }

  function handleBlackjackCommand(
    input: string,
    key: { escape: boolean },
    blackjack: Extract<CasinoScreenState, { kind: "blackjack" }>,
  ) {
    if (key.escape) {
      setCasino(null);
      setScreen("world");
      return;
    }

    if (input.toLowerCase() === "b")
      setCasino({ ...blackjack, betInput: "", message: null });
  }

  function submitBetInput(
    blackjack: Extract<CasinoScreenState, { kind: "blackjack" }>,
  ) {
    const amount = Number(blackjack.betInput?.trim());
    if (Number.isFinite(amount) && amount > 0) {
      roomRef.current?.send("bet", { amount });
      setCasino({
        ...blackjack,
        betInput: null,
        message: `Bet ${amount} sent.`,
      });
      return;
    }

    setCasino({ ...blackjack, message: "Invalid amount." });
  }
}

function LoadingScreen({ status }: Readonly<{ status: string }>) {
  return (
    <Box paddingX={2} paddingY={1} flexDirection="column" borderStyle="round" borderColor="cyan">
      <Gradient name="teen">
        <Text bold>Terminal United</Text>
      </Gradient>
      <Text>{status}</Text>
    </Box>
  );
}

function FatalScreen({ message }: Readonly<{ message: string }>) {
  return (
    <Box paddingX={2} paddingY={1} flexDirection="column">
      <Text bold color="red">
        Fatal error
      </Text>
      <Text color="red">{message}</Text>
      <Text color="gray">Press Q, Enter, or Esc to quit.</Text>
    </Box>
  );
}

function useTerminalSize() {
  const [size, setSize] = useState({
    columns: process.stdout.columns ?? 100,
    rows: process.stdout.rows ?? 30,
  });

  useEffect(() => {
    const onResize = () => {
      setSize({
        columns: process.stdout.columns ?? 100,
        rows: process.stdout.rows ?? 30,
      });
    };
    process.stdout.on("resize", onResize);
    return () => {
      process.stdout.off("resize", onResize);
    };
  }, []);

  return size;
}

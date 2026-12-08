import { Server } from "@colyseus/core";
import { WebSocketTransport } from "@colyseus/ws-transport";
import { getRequestListener } from "@hono/node-server";
import { ROOM_NAMES } from "@tu/shared";
import { createServer } from "node:http";
import { loadEnv } from "./env.js";
import { createHttpApp } from "./http/app.js";
import { CasinoRoom } from "./rooms/casino-room.js";
import { ClubhouseRoom } from "./rooms/clubhouse-room.js";
import { HubRoom } from "./rooms/hub-room.js";

loadEnv();

const PORT = Number(process.env.PORT ?? 2567);

const httpApp = createHttpApp();
const httpServer = createServer(getRequestListener(httpApp.fetch));

const gameServer = new Server({
  transport: new WebSocketTransport({ server: httpServer }),
});

gameServer.define(ROOM_NAMES.hub, HubRoom);
gameServer.define(ROOM_NAMES.casino, CasinoRoom);
gameServer.define(ROOM_NAMES.clubhouse, ClubhouseRoom);

await gameServer.listen(PORT);
// eslint-disable-next-line no-console
console.log(`[terminal-united] server listening on :${PORT}`);

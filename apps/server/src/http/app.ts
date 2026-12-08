import { Hono } from "hono";
import { auth } from "../auth.js";
import { authRouter } from "./auth-router.js";
import { bbsRouter } from "./bbs-router.js";

export function createHttpApp(): Hono {
  const app = new Hono();

  app.on(["GET", "POST"], "/api/auth/*", (context) =>
    auth.handler(context.req.raw),
  );
  app.route("/auth", authRouter);
  app.route("/bbs", bbsRouter);
  app.get("/health", (context) => context.json({ ok: true }));

  return app;
}
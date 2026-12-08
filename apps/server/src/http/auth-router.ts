import { Hono } from "hono";
import { loginUser, registerUser } from "../auth.js";

interface AuthBody {
  username?: string;
  password?: string;
}

export const authRouter = new Hono();

authRouter.post("/register", async (context) => {
  try {
    const { username, password } = parseAuthBody(
      await readJsonBody<AuthBody>(context.req),
    );
    return context.json(await registerUser(username, password));
  } catch (error) {
    return context.json({ error: (error as Error).message }, 400);
  }
});

authRouter.post("/login", async (context) => {
  try {
    const { username, password } = parseAuthBody(
      await readJsonBody<AuthBody>(context.req),
    );
    return context.json(await loginUser(username, password));
  } catch (error) {
    return context.json({ error: (error as Error).message }, 401);
  }
});

function parseAuthBody(body: AuthBody): { username: string; password: string } {
  return {
    username: String(body.username ?? ""),
    password: String(body.password ?? ""),
  };
}

async function readJsonBody<T extends object>(req: {
  json(): Promise<unknown>;
}): Promise<T> {
  try {
    return (await req.json()) as T;
  } catch {
    return {} as T;
  }
}

import { drizzleAdapter } from "@better-auth/drizzle-adapter";
import { DEFAULT_WALLET_BALANCE } from "@tu/shared";
import { betterAuth, type Auth, type BetterAuthOptions } from "better-auth";
import { username } from "better-auth/plugins";
import { and, eq, gt } from "drizzle-orm";
import { randomUUID } from "node:crypto";
import {
  isValidPassword,
  isValidUsername,
  usernameToEmail,
} from "./auth-validation.js";
import { db } from "./db/client.js";
import * as schema from "./db/schema.js";
import { sessions } from "./db/schema.js";

export { isValidPassword, isValidUsername } from "./auth-validation.js";

export interface AuthedUser {
  id: string;
  username: string;
  walletBalance: number;
}

export interface AuthResult {
  token: string;
  user: AuthedUser;
}

const authOptions: BetterAuthOptions = {
  baseURL: process.env.BETTER_AUTH_URL ?? "http://localhost:2567",
  secret:
    process.env.BETTER_AUTH_SECRET ?? "terminal-united-dev-secret-change-me-32",
  database: drizzleAdapter(db, {
    provider: "pg",
    schema: {
      ...schema,
      user: schema.users,
      session: schema.sessions,
      account: schema.accounts,
      verification: schema.verifications,
    },
  }),
  advanced: {
    database: {
      generateId: () => randomUUID(),
    },
  },
  emailAndPassword: {
    enabled: true,
    minPasswordLength: 6,
    maxPasswordLength: 200,
  },
  user: {
    additionalFields: {
      walletBalance: {
        type: "number",
        required: true,
        defaultValue: DEFAULT_WALLET_BALANCE,
        input: false,
      },
    },
  },
  plugins: [
    username({
      minUsernameLength: 3,
      maxUsernameLength: 20,
      usernameValidator: isValidUsername,
      displayUsernameValidator: isValidUsername,
    }),
  ],
};

export const auth: Auth<BetterAuthOptions> = betterAuth(authOptions);

type BetterAuthUser = {
  id: string;
  username?: string | null;
  displayUsername?: string | null;
  name: string;
  walletBalance?: number | null;
};

interface TerminalUnitedAuthApi {
  signUpEmail(args: {
    body: {
      email: string;
      name: string;
      password: string;
      username: string;
      displayUsername: string;
    };
  }): Promise<{ token: string | null; user: BetterAuthUser }>;
  signInUsername(args: {
    body: { username: string; password: string };
  }): Promise<{ token: string; user: BetterAuthUser }>;
}

const authApi = auth.api as unknown as TerminalUnitedAuthApi;

export async function registerUser(
  username: string,
  password: string,
): Promise<AuthResult> {
  if (!isValidUsername(username)) throw new Error("invalid username");
  if (!isValidPassword(password)) throw new Error("invalid password");
  const result = await authApi.signUpEmail({
    body: {
      email: usernameToEmail(username),
      name: username,
      password,
      username,
      displayUsername: username,
    },
  });
  if (!result.token) throw new Error("session was not created");
  return { token: result.token, user: toAuthedUser(result.user) };
}

export async function loginUser(
  username: string,
  password: string,
): Promise<AuthResult> {
  if (!isValidUsername(username) || !isValidPassword(password)) {
    throw new Error("invalid credentials");
  }
  const result = await authApi.signInUsername({
    body: { username, password },
  });
  return { token: result.token, user: toAuthedUser(result.user) };
}

export async function resolveToken(token: string): Promise<string | null> {
  const trimmed = String(token ?? "").trim();
  if (!trimmed) return null;
  const [session] = await db
    .select({ userId: sessions.userId })
    .from(sessions)
    .where(and(eq(sessions.token, trimmed), gt(sessions.expiresAt, new Date())))
    .limit(1);
  return session?.userId ?? null;
}

function toAuthedUser(user: BetterAuthUser): AuthedUser {
  return {
    id: user.id,
    username: user.displayUsername ?? user.username ?? user.name,
    walletBalance: user.walletBalance ?? DEFAULT_WALLET_BALANCE,
  };
}

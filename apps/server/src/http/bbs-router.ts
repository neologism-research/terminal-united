import { Hono } from "hono";
import { resolveToken } from "../auth.js";
import { createForumPost, listForumPosts } from "../db/forum-posts.js";

interface BbsPostBody {
  title?: string;
  body?: string;
}

export const bbsRouter = new Hono();

/** GET /bbs — list latest 50 posts (newest first). */
bbsRouter.get("/", async (context) => {
  const posts = await listForumPosts(50);
  return context.json({
    posts: posts.map((post) => ({
      id: post.id,
      title: post.title,
      body: post.body,
      author: post.author,
      at: post.createdAt.getTime(),
    })),
  });
});

/** POST /bbs — create a new BBS post. Requires bearer token. */
bbsRouter.post("/", async (context) => {
  const authorization = context.req.header("authorization") ?? "";
  const token = authorization.replace(/^Bearer\s+/i, "");
  const userId = await resolveToken(token);
  if (!userId) return context.json({ error: "unauthenticated" }, 401);

  const parsedPost = parsePostBody(
    await readJsonBody<BbsPostBody>(context.req),
  );
  if (!parsedPost) {
    return context.json({ error: "invalid post" }, 400);
  }

  const post = await createForumPost({ authorId: userId, ...parsedPost });
  return context.json({ id: post.id });
});

function parsePostBody(
  body: BbsPostBody,
): { title: string; body: string } | null {
  const title = String(body.title ?? "").trim();
  const postBody = String(body.body ?? "").trim();
  if (title.length < 1 || title.length > 100) return null;
  if (postBody.length < 1 || postBody.length > 4000) return null;
  return { title, body: postBody };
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

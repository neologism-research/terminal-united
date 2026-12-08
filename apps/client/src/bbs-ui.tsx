import { Box, Text } from "ink";
import type { BbsPost } from "./api.js";

export interface BbsComposeState {
  field: "title" | "body";
  title: string;
  input: string;
}

export interface BbsScreenState {
  posts: BbsPost[];
  loading: boolean;
  status: string | null;
  compose: BbsComposeState | null;
}

export const emptyBbsState: BbsScreenState = {
  posts: [],
  loading: false,
  status: null,
  compose: null,
};

type BbsScreenProps = Readonly<{ state: BbsScreenState }>;
type ComposeViewProps = Readonly<{ compose: BbsComposeState }>;
type PostsViewProps = Readonly<{ posts: BbsPost[] }>;

export function BbsScreen({ state }: BbsScreenProps) {
  return (
    <Box flexDirection="column" paddingX={1} paddingY={1}>
      <Text bold color="cyan">
        CLUBHOUSE BBS
      </Text>
      <Text color="gray">N compose, R refresh, Esc return</Text>
      {state.status ? (
        <Text color={state.loading ? "cyan" : "yellow"}>{state.status}</Text>
      ) : null}
      {state.compose ? (
        <ComposeView compose={state.compose} />
      ) : (
        <PostsView posts={state.posts} />
      )}
    </Box>
  );
}

function ComposeView({ compose }: ComposeViewProps) {
  return (
    <Box marginTop={1} flexDirection="column">
      <Text color="yellow">
        Title: {compose.field === "title" ? compose.input : compose.title}_
      </Text>
      <Text color={compose.field === "body" ? "yellow" : "white"}>
        Body: {compose.field === "body" ? compose.input : ""}
        {compose.field === "body" ? "_" : ""}
      </Text>
      <Text color="gray">Enter advances or posts. Esc cancels.</Text>
    </Box>
  );
}

function PostsView({ posts }: PostsViewProps) {
  if (posts.length === 0) {
    return (
      <Box marginTop={1}>
        <Text color="gray">No posts yet. Press N to write one.</Text>
      </Box>
    );
  }

  return (
    <Box marginTop={1} flexDirection="column">
      {posts.slice(0, 20).map((post) => (
        <Box key={post.id} marginBottom={1} flexDirection="column">
          <Text bold color="white">
            {post.title}
          </Text>
          <Text color="gray">
            by {post.author} - {new Date(post.at).toLocaleString()}
          </Text>
          <Text>{post.body}</Text>
        </Box>
      ))}
    </Box>
  );
}

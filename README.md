# Terminal Club

A social terminal hangout that lives in a pane beside your coding agent.

- **Docs & Landing:** https://terminal-united.neologism.cc
- **Default Server:** https://tu.neologism.cc

## Install & Play

Pick whichever installer you prefer (macOS Apple Silicon / Intel & Linux x86_64 / ARM64):

### npm / npx

```sh
npx terminal-club
# Or install globally:
npm install -g terminal-club
```

### Homebrew

```sh
brew install neologism-research/tap/terminal-club
```

### Packslip / mise (Sigstore-verified)

```sh
packslip install github.com/neologism-research/terminal-united
# Or with mise:
mise use -g github:neologism-research/terminal-united
```

### Shell installer

```sh
curl -fsSL https://terminal-united.neologism.cc/install.sh | sh
```

### From source (Cargo)

```sh
cargo install --git https://github.com/neologism-research/terminal-united tu
```

Then run:

```sh
terminal-club        # responsive pane / world mode (or `tu`)
terminal-club world  # fullscreen World mode
```

On your first run, pick a handle — an opaque session token is saved locally (`~/.config/tu/session.json`, mode `0600`) so subsequent runs drop you straight into the Plaza.

### Connect agent presence (`tu hook`)

```sh
# Opt-in install into Claude Code (~/.claude/settings.json) or Codex (~/.codex/hooks.json):
tu hook --agent claude install
tu hook --agent codex install

# Reversible uninstall (removes only Terminal Club entries):
tu hook --agent claude uninstall
```

Only coarse activity (`working`, `blocked`, `idle`, `done`, `error`, `off`) leaves `tu hook` over a local Unix socket (`$XDG_RUNTIME_DIR/tu/presence.sock`). No prompts, tool inputs, paths, or diffs ever leave your machine.

## Local Development

### 1. Start local PostgreSQL

```sh
docker compose up -d postgres
```

### 2. Run the server (`tu-server`)

```sh
cargo run -p tu-server
```

Listens on `0.0.0.0:8080` (configurable via `TU_BIND_ADDR`) and connects to PostgreSQL via `DATABASE_URL` (defaults to `postgres://postgres:postgres@127.0.0.1:5432/terminal_united`). Schema tables are created automatically on startup.

### 3. Point `tu` at your local server

```sh
TU_SERVER_URL=http://127.0.0.1:8080 cargo run -p tu
# Or fullscreen World mode:
TU_SERVER_URL=http://127.0.0.1:8080 cargo run -p tu -- world
```

## Workspace Layout

- `crates/shared` — Wire protocol (MessagePack), domain enums, input validation & ANSI sanitization.
- `crates/map-engine` — Compiled room maps (`plaza`, `casino`, `arcade`, `clubhouse`), startup validation, collision, portals, interactables.
- `apps/server` (`tu-server`) — Axum HTTP API (`/api/auth/claim`, `/api/bbs`, `/api/arcade/leaderboard`, `/health`), WebSocket transport, per-room Tokio actors, Blackjack / 2048 / Minesweeper engines, PostgreSQL (`sqlx`) store.
- `apps/cli` (`tu`) — Responsive `ratatui` TUI (Pane mode `< 88 cols`, World mode `≥ 88 cols`), local Unix presence socket, `tu hook`, OSC 7501 emitter, automatic WebSocket reconnect.
- `npm/terminal-club` — Zero-postinstall npm meta package (`terminal-club`) delegating to per-platform optional native binary packages (`terminal-club-{darwin,linux}-{arm64,x64}`).
- `docs` — Astro + Starlight Phase 1 design record (`pnpm docs:dev`, `pnpm docs:build`), deployed to Cloudflare Workers Static Assets (`docs/wrangler.jsonc`).
- `docker/compose.prod.yaml` — Production Compose stack for Dokploy + Traefik + PostgreSQL.

## Verification

```sh
docker compose up -d postgres
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node scripts/test-npm-packages.mjs
pnpm docs:build
```

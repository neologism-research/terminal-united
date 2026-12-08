---
title: Operations
description: Hosting, deploys, backups, and the plan for keeping the world online.
---

## What "online" means here

Three separate requirements, often conflated:

1. **The process stays up.** Supervisor restarts it, TLS terminates, health is
   observable.
2. **The world persists across quiet periods.** The plaza is not destroyed when
   the last player leaves (ADR-007).
3. **Restarts are invisible.** Clients reconnect and re-sync without the user
   noticing, so a deploy is not an outage.

The third is what makes the first two cheap to operate: if reconnect is good,
you do not need rolling deploys, blue/green, or a load balancer for Phase 1.

## Production topology

```text
Internet ──▶ Cloudflare Edge
              ├── terminal-united.neologism.cc ──▶ Cloudflare Workers (docs + install.sh)
              └── tu.neologism.cc ───────────────▶ Cloudflare Tunnel ──▶ Traefik (:443)
                                                                          │ (dokploy-network)
                                                                   tu-server (:8080) ──▶ Alloy (:4318 OTLP)
                                                                          │ (internal)
                                                                 postgres:19-alpine (:5432)
```

One region, one stateless `tu-server` container, and one dedicated
`postgres:19-alpine` container isolated on the stack's private `internal`
network.

## Process supervision

- Docker Compose (`docker/compose.prod.yaml`) under Dokploy with
  `restart: unless-stopped` and `pull_policy: always`.
- `GET /health` returns 200 with `{ ok, rooms, players, uptime_secs }`. It never
  touches the database on the hot path.
- Log to stdout as structured JSON and export OTLP traces, metrics, and logs to
  Grafana Alloy whenever `OTEL_EXPORTER_OTLP_ENDPOINT` is configured (e.g.
  `http://alloy:4318`).
- The process handles `SIGTERM` by refunding active casino wagers, closing
  sockets, flushing OpenTelemetry batches, and exiting cleanly — clients
  reconnect on the next boot.

## TLS & Ingress

Cloudflare Tunnel forwards `tu.neologism.cc` to Traefik on the host, which
terminates TLS and proxies both HTTP (`/api/*`, `/health`) and WebSocket
(`/ws`) traffic to `tu-server:8080` on the same origin.

## Data

| Data | Where | Survives restart |
| --- | --- | --- |
| Accounts, hashed sessions, wallets | PostgreSQL | Yes |
| Arcade leaderboards (`arcade_scores`) | PostgreSQL | Yes |
| BBS posts | PostgreSQL | Yes |
| Last 50 `room` chat lines per room | PostgreSQL | Yes (replayed into the room on boot) |
| Proximity chat | Memory | No — ephemeral by design |
| Room state (positions, players, active games) | Memory | No — rebuilt on join |
| Presence | Memory | No — by design (ADR-009) |

**Dedicated PostgreSQL 19** (`postgres:19-alpine` on the private `internal`
network with named volume `pgdata:/var/lib/postgresql`) backs all persistent
state (ADR-018). `tu-server` itself is stateless and applies idempotent
`CREATE TABLE IF NOT EXISTS` DDL on boot.

### Backups

- Nightly `pg_dump` via `scripts/backup.sh`, compressed with `gzip` and pruned
  after 14 days.
- **Restore drill once before launch**, not after the first incident.

## Telemetry (OpenTelemetry → Grafana Alloy)

Set `OTEL_EXPORTER_OTLP_ENDPOINT=http://alloy:4318` (plus optional
`OTEL_SERVICE_NAME=tu-server`, `OTEL_DEPLOYMENT_ENVIRONMENT=prod`) in Dokploy.
`tu-server` exports OTLP/HTTP protobuf signals to:

- `/v1/traces` — HTTP request spans & WebSocket session spans (`tracing-opentelemetry`).
- `/v1/metrics` — `tu.http.requests`, `tu.http.request.duration`,
  `tu.ws.connections.active`, `tu.ws.connections.total`, `tu.auth.claims.total`,
  `tu.chat.messages.total`, `tu.casino.rounds.total`, `tu.arcade.runs.total`.
- `/v1/logs` — structured tracing events bridged via
  `opentelemetry-appender-tracing` (with exporter-internal HTTP targets filtered
  out to prevent feedback loops).

When `OTEL_EXPORTER_OTLP_ENDPOINT` is unset, telemetry falls back cleanly to
structured JSON stdout logging with no-op metrics.

## Deploys

1. Push a `v*` tag (or trigger `Deploy Prod` manually in GitHub Actions).
2. CI builds `tu-server`, pushes it to the private OCI registry, and triggers
   the Dokploy Compose webhook.
3. Dokploy pulls the updated image and recreates `tu-server` (leaving `db`
   untouched). Existing sockets drop cleanly.
4. Clients reconnect with exponential backoff, re-auth, re-`join`, and get a
   fresh room snapshot.
5. `Release CLI` cross-builds macOS & Linux binaries, publishes GitHub Release
   archives + a Sigstore-signed `packslip.sigstore.json` manifest (with GitHub
   build provenance attestations), updates `neologism-research/homebrew-tap`,
   and publishes `terminal-club` + platform packages to npm.

Expected user-visible impact: a short pause and a redraw.

## Monitoring and alerting

| Signal | Threshold | Action |
| --- | --- | --- |
| `/health` non-200 or timeout | 2 consecutive checks | Alert; supervisor restarts |
| Process restarts | > 2/hour | Alert; read logs |
| Disk usage | > 80% | Alert; inspect `pgdata` & backup volume |
| Error rate in logs | > 1% of frames | Investigate; one client's bug becomes everyone's |

## Abuse and safety

- Handshake rate limit per IP (`CF-Connecting-IP` aware); handle-claim rate
  limit (`POST /api/auth/claim`, 5/hour per IP); connection cap per account (2).
- Frame size (8 KiB), chat length (200 chars), and chat rate caps (see
  [Networking](/architecture/networking/#limits-and-backpressure)).
- Auth tokens are opaque 256-bit sessions stored SHA-256 hashed in PostgreSQL;
  revoke by deleting the row.
- No user-supplied URLs, no file uploads, no rich text in Phase 1.
- Rate-limit BBS, blackjack, and arcade endpoints per account.

## Runbook

| Symptom | First move |
| --- | --- |
| Site unreachable | Check container status + Tunnel health → `docker logs --tail=200` → restart |
| Clients reconnect-looping | Check `hello` auth failures in logs; verify `db` health |
| Health OK but nobody can move | Check room task logs; restart `tu-server` |
| Deploy broke the world | Roll `SERVER_IMAGE` back to the previous `:<short-sha>` tag in Dokploy |

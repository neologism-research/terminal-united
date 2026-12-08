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
you do not need rolling deploys, blue/green, or a load balancer for v2.0.

## Recommended baseline

```text
        ┌──────────── one small VPS ────────────┐
DNS ──► │ Caddy (TLS, reverse proxy)            │
        │   ├── /ws   → tu-server :8080         │
        │   ├── /api  → tu-server :8080         │
        │   └── /health                          │
        │ tu-server (Rust, one process)          │
        │   └── SQLite file on a volume          │
        └────────────────────────────────────────┘
             nightly backup → object storage
```

One region, one process, one small machine. That is sized correctly for this
product; anything more is speculative.

## Hosting options

| Option | Pros | Cons |
| --- | --- | --- |
| **Hetzner / bare VPS + Docker Compose** (recommended) | Cheapest, full control, trivial to reason about, WebSockets just work | You own the OS updates |
| **Fly.io** | One-command deploys, easy TLS, volumes, health checks | Must disable scale-to-zero, or the world and connections die when idle |
| **Railway / Render / etc.** | Simple deploy UX | WebSocket + persistent volume support varies; check before committing |

If you pick Fly: set `min_machines_running = 1` and `auto_stop_machines = false`.
An idle timer that stops the machine is an idle timer that kills the plaza.

## Process supervision

- Docker with `restart: unless-stopped`, or a systemd unit with
  `Restart=always` and `RestartSec=2`.
- `GET /health` returns 200 with `{ ok, rooms, players, uptime }`. It must not
  touch the database on the hot path.
- Log to stdout as structured JSON; let the host collect it (journald or Docker).
- The process must handle SIGTERM by finishing the in-flight frame, closing
  sockets, and exiting — clients then reconnect on the next boot.

## TLS

Caddy in front of the app with automatic certificates. It proxies both HTTP and
the WebSocket upgrade on the same origin, so there is one hostname, one
certificate, and no mixed-content or CORS class of bugs.

## Data

| Data | Where | Survives restart |
| --- | --- | --- |
| Accounts, wallets | SQLite | Yes |
| BBS posts | SQLite | Yes |
| Last N chat lines per room | SQLite | Yes (replayed into the room on boot) |
| Room state (positions, players) | Memory | No — rebuilt on join |
| Presence | Memory | No — by design (ADR-009) |

**SQLite in WAL mode** for v2.0. One process, low write volume, and no
operational surface. Access goes through a repository layer so Postgres can
replace it if rooms ever span processes. Do not run two server processes against
one SQLite file.

### Backups

- Nightly `sqlite3 data/tu.db ".backup /backups/tu-<date>.db"` — never copy a
  live database file.
- Upload to object storage (R2/S3/B2), keep 14–30 days.
- **Restore drill once before launch**, not after the first incident.
- Optional: Litestream for continuous replication, which turns "last night" into
  "last few seconds". Worth it once there are real accounts.

## Deploys

```sh
docker compose build
docker compose up -d
```

1. Build the image (Rust build happens in the builder stage, not on the host).
2. Recreate the server container. Existing sockets drop.
3. Clients reconnect with backoff, re-auth, re-`join`, and get a fresh snapshot.

Expected user-visible impact: a short pause and a redraw. Because presence is
ephemeral and room state is derived, there is no migration to run and no state to
serialize.

If downtime ever becomes unacceptable, the next step is *not* a rewrite: run two
instances and put room-affinity routing in front (a client must stay on the
process that owns its room). That also forces the move from SQLite to Postgres.

## Monitoring and alerting

| Signal | Threshold | Action |
| --- | --- | --- |
| `/health` non-200 or timeout | 2 consecutive checks | Alert; supervisor restarts |
| Process restarts | > 2/hour | Alert; read logs |
| Disk usage | > 80% | Alert; SQLite and backups share the disk |
| TLS certificate expiry | < 14 days | Alert; Caddy renewal is failing |
| Error rate in logs | > 1% of frames | Investigate; one client's bug becomes everyone's |

An external uptime checker (60 s interval) hitting `/health` is enough. Alerts
go to a channel you actually read — email is not that channel.

## Abuse and safety

- Handshake rate limit per IP; connection cap per account.
- Frame size and chat length caps (see [Networking](/architecture/networking/#limits-and-backpressure)).
- Auth tokens are opaque sessions in SQLite; revoke by deleting the row.
- No user-supplied URLs, no file uploads, no rich text in v2.0. Every one of
  those is an injection surface you do not need yet.
- Rate-limit the BBS and blackjack endpoints per account; they are the only
  write paths that touch the database.

## Cost

| Item | Monthly |
| --- | --- |
| VPS (2 vCPU / 4 GB, Hetzner class) | ~$5–10 |
| Object storage for backups | < $1 |
| Domain | ~$1 |
| **Total** | **~$10** |

## Runbook

| Symptom | First move |
| --- | --- |
| Site unreachable | Check container status → `docker compose logs --tail=200` → restart |
| Clients reconnect-looping | Check `hello` auth failures in logs; verify clock and token store |
| Health OK but nobody can move | Check room task panic in logs; restart |
| Database locked | Confirm only one server process is running |
| Disk full | Rotate logs, prune backups, check WAL size |
| Deploy broke the world | `docker compose up -d` the previous image tag; maps and schema are versioned with it |

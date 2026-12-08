#!/usr/bin/env bash
# Nightly PostgreSQL backup for Terminal United's dedicated `db` container using `pg_dump`.
#
# Example cron entry (daily at 03:30 UTC):
#   30 3 * * * TU_PG_CONTAINER=<compose-db-container> /path/to/backup.sh >> /var/log/tu-backup.log 2>&1

set -euo pipefail

PG_CONTAINER="${TU_PG_CONTAINER:-$(docker ps --format '{{.Names}}' | grep -E 'terminal[-_]united.*db|tu[-_].*db' | head -n 1 || true)}"
if [[ -z "$PG_CONTAINER" ]]; then
  echo "error: could not find Terminal United Postgres container (set TU_PG_CONTAINER explicitly)" >&2
  exit 1
fi

PG_USER="${TU_PG_USER:-tu}"
PG_DB="${TU_PG_DB:-terminal_united}"
BACKUP_DIR="${TU_BACKUP_DIR:-/var/backups/terminal-united}"
RETENTION_DAYS="${TU_RETENTION_DAYS:-14}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT_FILE="${BACKUP_DIR}/terminal_united-${STAMP}.sql.gz"

mkdir -p "$BACKUP_DIR"

docker exec "$PG_CONTAINER" pg_dump -U "$PG_USER" -d "$PG_DB" --no-owner --no-acl \
  | gzip -9 > "$OUT_FILE"

find "$BACKUP_DIR" -name 'terminal_united-*.sql.gz' -type f -mtime "+${RETENTION_DAYS}" -delete

echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) backed up ${PG_CONTAINER}/${PG_DB} -> ${OUT_FILE}"

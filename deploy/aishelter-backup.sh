#!/usr/bin/env bash
# Daily logical backup of the aishelter database.
#
# Fails loudly: a failed or truncated dump never lands in the backup directory
# and never triggers pruning of older, valid backups. (The previous inline
# `pg_dump | gzip` ran under /bin/sh without pipefail, so a pg_dump that could
# not connect still produced a 20-byte "backup" and exit status 0.)
set -euo pipefail
umask 077

BACKUP_DIR="${AISHELTER_BACKUP_DIR:-/var/backups/aishelter}"
DB="${AISHELTER_DB:-aishelter}"
KEEP_DAYS="${AISHELTER_BACKUP_KEEP_DAYS:-14}"
MIN_BYTES="${AISHELTER_BACKUP_MIN_BYTES:-1024}"

stamp="$(date -u +%Y%m%dT%H%M%SZ)"
final="$BACKUP_DIR/aishelter-$stamp.sql.gz"
tmp="$(mktemp "$BACKUP_DIR/.aishelter-$stamp.XXXXXX.part")"
trap 'rm -f "$tmp"' EXIT

# AISHELTER_PG_CLUSTER (e.g. 18/main) pins the Debian pg_wrapper to one cluster.
pg_dump ${AISHELTER_PG_CLUSTER:+--cluster "$AISHELTER_PG_CLUSTER"} "$DB" | gzip -9 > "$tmp"

gzip -t "$tmp"

size="$(gzip -dc "$tmp" | wc -c)"
if [ "$size" -lt "$MIN_BYTES" ]; then
  echo "aishelter-backup: dump is only $size bytes (minimum $MIN_BYTES); refusing to keep it" >&2
  exit 1
fi

# `|| true`: head closing the pipe early is expected; gzip -t above already
# proved the stream is intact.
header="$(gzip -dc "$tmp" | head -c 4096 || true)"
case "$header" in
  *"PostgreSQL database dump"*) ;;
  *) echo "aishelter-backup: dump lacks the pg_dump header; refusing to keep it" >&2; exit 1 ;;
esac

mv "$tmp" "$final"
trap - EXIT

find "$BACKUP_DIR" -maxdepth 1 -name 'aishelter-*.sql.gz' -mtime +"$KEEP_DAYS" -delete

echo "aishelter-backup: ok $final ($size bytes uncompressed)"

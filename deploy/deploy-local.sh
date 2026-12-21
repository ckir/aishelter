#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

# Must match AC_PORT in /etc/aishelter/aishelter.env and the Caddy upstream.
# 3010, not 3000: the crypto-risk Grafana container publishes host port 3000.
AISHELTER_PORT="${AISHELTER_PORT:-3010}"

cargo build --release -p ac-server --bin agent-commons

sudo install -m 0755 -o root -g root target/release/agent-commons /usr/local/bin/agent-commons.new
sudo mv /usr/local/bin/agent-commons.new /usr/local/bin/agent-commons
sudo systemctl restart aishelter.service

for _ in $(seq 1 30); do
  if curl -sf "http://127.0.0.1:${AISHELTER_PORT}/v1/ready" | grep -qx "ready"; then
    echo "aishelter is live and ready"
    exit 0
  fi
  sleep 0.5
done

echo "aishelter failed readiness check after restart" >&2
sudo journalctl -u aishelter -n 40 --no-pager >&2 || true
exit 1

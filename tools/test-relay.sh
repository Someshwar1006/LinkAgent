#!/bin/bash
# Runs the relay on this machine and tests the whole way through it. Needs tools/relay-setup.sh once.
set -euo pipefail
cd "$(dirname "$0")/.."
. ./env.sh
port=${PORT:-8798}
log="$TMPDIR/test-relay.log"
setsid tools/relay-local.sh "$port" > "$log" 2>&1 & pid=$!
trap 'kill -- -$pid 2>/dev/null || true' EXIT
for _ in $(seq 400); do curl -fs -o /dev/null "http://127.0.0.1:$port/v1/push-key" && break; sleep 0.2; done
curl -fs -o /dev/null "http://127.0.0.1:$port/v1/push-key" || { tail "$log"; exit 1; }
export CC_x86_64_unknown_linux_musl="${CC:-cc}"
LINKAGENT_TEST_RELAY="http://127.0.0.1:$port" LINKAGENT_TEST_RELAY_KEY="$(sed -n 's/^RELAY_KEY=//p' relay/.dev.vars)" \
  cargo test --locked --target x86_64-unknown-linux-musl -p linkagent --test relay "$@"

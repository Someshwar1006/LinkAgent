#!/bin/bash
# Runs the relay on this machine for tests. usage: relay-local.sh [port] [extra wrangler arguments]
set -euo pipefail
cd "$(dirname "$0")/../relay"
. ../env.sh
port=${1:-8799}; shift || true
if [ ! -f .dev.vars ]; then
  (umask 077; node ../tools/relay-keys.mjs > .dev.vars)
fi
exec node_modules/.bin/wrangler dev --ip 127.0.0.1 --port "$port" --persist-to "../.toolchain/relay-state-$port" --show-interactive-dev-session=false "$@"

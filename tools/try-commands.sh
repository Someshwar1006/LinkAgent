#!/bin/bash
# Shows which tool LinkAgent would call for every sentence in core/tests/said.txt. Nothing is carried out.
# With words of your own it shows only those: tools/try-commands.sh "volume 30" "text mom hi"
set -euo pipefail
cd "$(dirname "$0")/.."
. ./env.sh
if [ $# -gt 0 ]; then
  printf '%s\n' "$@" | cargo run -q --offline --target x86_64-unknown-linux-musl -p linkagent-core --example try
else
  SHOW=1 cargo test -q --offline --target x86_64-unknown-linux-musl -p linkagent-core --test said -- --nocapture
fi

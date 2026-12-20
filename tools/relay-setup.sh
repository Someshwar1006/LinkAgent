#!/bin/bash
# Downloads Node and Cloudflare's wrangler tool into .toolchain/ and relay/node_modules/. Safe to run again.
set -euo pipefail
cd "$(dirname "$0")/.."
. ./env.sh
V=v24.24.0 F=node-v24.24.0-linux-x64.tar.xz
if [ ! -x .toolchain/node/bin/node ]; then
  curl -fsSL --proto '=https' -o "$TMPDIR/$F" "https://nodejs.org/dist/$V/$F"
  curl -fsSL --proto '=https' "https://nodejs.org/dist/$V/SHASUMS256.txt" | grep " $F\$" | (cd "$TMPDIR" && sha256sum -c --quiet)
  mkdir -p .toolchain/node.new && tar xJf "$TMPDIR/$F" -C .toolchain/node.new --strip-components=1
  mv .toolchain/node.new .toolchain/node
  rm -f "$TMPDIR/$F"
fi
cd relay
if [ -f package-lock.json ]; then npm ci --no-audit --no-fund; else npm install --no-audit --no-fund; fi

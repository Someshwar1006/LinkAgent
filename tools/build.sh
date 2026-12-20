#!/bin/bash
# Builds the agent into bin/linkagent. Installs Rust into .toolchain/ the first time.
set -euo pipefail
cd "$(dirname "$0")/.."
. ./env.sh
if [ ! -x "$CARGO_HOME/bin/cargo" ]; then
  base=https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init
  curl -fsSL --proto '=https' -o "$TMPDIR/rustup-init" "$base"
  want=$(curl -fsSL --proto '=https' "$base.sha256" | cut -d' ' -f1)
  echo "$want  $TMPDIR/rustup-init" | sha256sum -c --quiet
  chmod +x "$TMPDIR/rustup-init"
  "$TMPDIR/rustup-init" -y -q --no-modify-path --profile minimal -c clippy -c rustfmt -t x86_64-unknown-linux-musl
  rm -f "$TMPDIR/rustup-init"
fi
T=x86_64-unknown-linux-musl
export CC_x86_64_unknown_linux_musl="${CC:-cc}"  # for the C and assembly parts of the TLS library
[ "${1:-}" = test ] && cargo test --locked --target $T
cargo build --release --locked --target $T -p linkagent
mkdir -p bin
# Replace by rename: a running agent keeps its old file instead of failing with "text file busy".
cp target/$T/release/linkagent bin/.linkagent.new
mv bin/.linkagent.new bin/linkagent
ls -l bin/linkagent

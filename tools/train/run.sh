#!/bin/bash
# Trains LinkAgent's small AI on the graphics card and puts it to work: tools/train/run.sh [minutes, 50 if left out]
# Needs about 2.5 GB of the card's memory, so not together with a render or a game. Can be stopped and started again.
set -euo pipefail
cd "$(dirname "$0")/../.."
MINUTES=${1:-50}; DATA=models/linkagent-training; PY=../Projects/env/bin/python
cargo_tool=target/x86_64-unknown-linux-musl/debug/examples/tool
[ -x $cargo_tool ] || { . ./env.sh; CC_x86_64_unknown_linux_musl=cc cargo build -q --offline --target x86_64-unknown-linux-musl -p linkagent-core --example tool; }
FREE=$(nvidia-smi --query-gpu=memory.free --format=csv,noheader,nounits | head -1)
[ "$FREE" -ge 2500 ] || { echo "Only $FREE MB of the graphics card's memory are free. Close what uses it and start this again."; exit 1; }
[ -f $DATA/going.pt ] || "$PY" -I -B tools/train/make_data.py $DATA 420
nice "$PY" -I -B tools/train/train.py $DATA models/functiongemma/base $DATA --minutes "$MINUTES" 2>&1 | grep --line-buffered -v "incorrect regex"
tools/train/finish.sh $DATA models/linkagent.gguf
rm -f $DATA/going.pt $DATA/new.pt

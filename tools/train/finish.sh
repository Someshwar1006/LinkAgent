#!/bin/bash
# Makes the small file (Q4_K_M, about 250 MB) from trained layers and checks it: finish.sh <folder with layers.pt> <result.gguf>
set -euo pipefail
cd "$(dirname "$0")/../.."
FROM=$1; TO=$2; BASE=models/functiongemma/base; LIKE=$(ls models/functiongemma/*Q4_K_M.gguf | head -1); DATA=models/linkagent-training
PY=../Projects/env/bin/python; L=$(dirname "$(ls ../Projects/tools/llama/*/llama-imatrix | head -1)")
export LD_LIBRARY_PATH=$L CUDA_VISIBLE_DEVICES=
nice "$PY" -I -B tools/train/export.py "$BASE" "$LIKE" "$FROM/layers.pt" "$FROM/f16.gguf"
# Which weights matter most is measured with the examples themselves, so that they keep the most precision.
"$PY" -I -B - "$DATA" > "$FROM/sample.txt" <<'P'
import json, sys
from itertools import islice
for l in islice(open(sys.argv[1] + "/train.jsonl"), 1500):
    x = json.loads(l); print(f"<bos><start_of_turn>user\n{x['say'].lower()}<end_of_turn>\n<start_of_turn>model\n{x['call']}<end_of_turn>")
P
nice "$L/llama-imatrix" -m "$FROM/f16.gguf" -f "$FROM/sample.txt" -o "$FROM/imatrix.gguf" --parse-special -c 512 -t 4 --device none -ngl 0 --no-ppl > "$FROM/imatrix.log" 2>&1 || { tail -5 "$FROM/imatrix.log"; exit 1; }
nice "$L/llama-quantize" --imatrix "$FROM/imatrix.gguf" "$FROM/f16.gguf" "$TO.new" Q4_K_M 4 > "$FROM/quantize.log" 2>&1 || { tail -5 "$FROM/quantize.log"; exit 1; }
rm -f "$FROM/f16.gguf"
nice "$PY" -I -B tools/train/check.py "$TO.new" "$DATA" 200 | tee "$FROM/check.txt"
mv "$TO.new" "$TO"
ls -la "$TO"

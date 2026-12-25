#!/bin/bash
# Chat with the small AI on this laptop, on the graphics card. After each answer it shows how fast it was.
#   tools/ai-chat.sh            Qwen 3.5 0.8B, the better one to talk to
#   tools/ai-chat.sh gemma      FunctionGemma 270M, small and fast, made to pick commands
#   tools/ai-chat.sh qwen cpu   the same on the processor, to compare
# It only answers: it cannot do anything on this laptop. End it with /exit or Ctrl+C.
cd "$(dirname "$(readlink -f "$0")")/.." || exit 1
tools=../Projects/tools/llama
bin=$(ls -d "$tools"/llama-b* 2>/dev/null | sort -V | tail -1)
[ -x "$bin/llama-cli" ] || { echo "llama-cli is not in $tools"; exit 1; }
nv=$(ls -d ../Projects/env/lib/python3*/site-packages/nvidia 2>/dev/null | head -1)
which=qwen; where=gpu
for a in "$@"; do case $a in gemma|qwen) which=$a;; cpu|gpu) where=$a;; -h|--help) sed -n '2,6s/^# \?//p' "$0"; exit;; *) more+=("$a");; esac; done
case $which in
  gemma) model=models/functiongemma/functiongemma-270m-it-Q4_K_M.gguf; [ -f models/linkagent.gguf ] && model=models/linkagent.gguf; say="You are a friendly, brief assistant.";;
  qwen) model=$(ls models/Qwen*.gguf 2>/dev/null | head -1); say="You are a friendly, brief assistant on the user's laptop. Answer in at most three sentences.";;
esac
[ -f "$model" ] || { echo "The model is missing: $model"; exit 1; }
export LD_LIBRARY_PATH=$PWD/$bin:$PWD/$nv/cuda_runtime/lib:$PWD/$nv/cublas/lib
if [ $where = gpu ]; then
  "$bin/llama-cli" --list-devices 2>/dev/null | grep -q CUDA || { echo "The graphics card is not there right now, so this runs on the processor."; where=cpu; }
fi
if [ $where = gpu ]; then args=(-ngl 99); else args=(-ngl 0 -dev none -t 6); fi
echo "$(basename "$model" .gguf) on the $([ $where = gpu ] && echo "graphics card" || echo processor). To watch the card in a second terminal: watch -n1 nvidia-smi"
exec "$bin/llama-cli" -m "$model" "${args[@]}" -c 4096 --jinja --reasoning-budget 0 -sys "$say" --show-timings "${more[@]}"

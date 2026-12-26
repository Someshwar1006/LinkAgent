#!/usr/bin/env python3
"""How good a small AI is, with the program that LinkAgent uses: check.py <model.gguf> <examples> [how many] [--card]

Two lists: sentences like those it learned from but in other words (held.jsonl), and core/tests/said.txt, which was written for
the rules and which it never saw. Says how often it is right, whether it knows when it is not, and how long a sentence takes."""
import json, math, re, subprocess, os, sys, time, random, urllib.request, secrets, socket
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
ROOT = Path(__file__).resolve().parents[2]; args = [x for x in sys.argv[1:] if x != "--card"]; card = "--card" in sys.argv
model, data, n = args[0], Path(args[1]), int(args[2]) if len(args) > 2 else 150
llama = next((ROOT.parent / "Projects/tools/llama").glob("*/llama-server")); env = {**os.environ, "LD_LIBRARY_PATH": str(llama.parent), "LLAMA_API_KEY": (key := secrets.token_hex(16))}
if card: env["LD_LIBRARY_PATH"] += "".join(f":{p}" for d in ("cuda_runtime", "cublas") for p in (ROOT.parent / "Projects/env/lib").glob(f"python*/site-packages/nvidia/{d}/lib"))
else: env["CUDA_VISIBLE_DEVICES"] = ""
with socket.socket() as s: s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]
srv = subprocess.Popen([llama, "-m", model, "--host", "127.0.0.1", "--port", str(port), "-c", "2560", "-np", "4", "--special", *([] if card else ["--device", "none", "-ngl", "0", "-t", "4"])], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
def web(path, body=None):
    r = urllib.request.Request(f"http://127.0.0.1:{port}{path}", json.dumps(body).encode() if body else None, {"Content-Type": "application/json", "Authorization": f"Bearer {key}"})
    return json.load(urllib.request.urlopen(r, timeout=60))
def hear(say):
    r = web("/completion", {"prompt": f"<start_of_turn>user\n{say.lower()}<end_of_turn>\n<start_of_turn>model\n", "n_predict": 120, "temperature": 0, "n_probs": 1, "cache_prompt": False, "stop": ["<end_of_turn>", "<start_function_response>"]})
    t = r["timings"]; return r["content"], math.exp(sum(x["logprob"] for x in r.get("completion_probabilities", []))), t["prompt_ms"] + t["predicted_ms"]
def calls(t): return [(a, frozenset(re.findall(r"(\w+):(?:<escape>(.*?)<escape>|(-?\d+))", b))) for a, b in re.findall(r"call:(\w+)\{(.*?)\}<end_function_call>", t)]
def tell(name, rows):
    """rows: (right, sure, line)"""
    right = sum(r[0] for r in rows); print(f"{name}: {right / len(rows):.1%} of {len(rows)} right")
    for low, high, what in ((0.85, 1.01, "sure"), (0.45, 0.85, "asks back"), (0, 0.45, "left to the large AI")):
        part = [r for r in rows if low <= r[1] < high]
        if part: print(f"   {what}: {len(part) / len(rows):.0%} of them, {sum(r[0] for r in part) / len(part):.0%} right")
    for r in [r for r in sorted(rows, key=lambda r: -r[1]) if not r[0]][:8]: print(f"   {r[1]:.2f} {r[2]}")
try:
    for _ in range(200):
        try: web("/health"); break
        except OSError: time.sleep(0.1)
    alone = [hear(s)[2] for s in ("turn it down a bit", "tell ravi that im late", "find the pdf i got yesterday", "how hot is it", "lock it")]
    held = [json.loads(l) for l in open(data / "held.jsonl")][:n]; said = []
    for l in open(ROOT / "core/tests/said.txt"):
        if ": " not in l or l.startswith("#"): continue
        want, rest = l.rstrip("\n").split(": ", 1)
        if "|asks" not in want and "say" not in want.lower(): said += [(want.split("|")[0], s.strip()) for s in rest.split(" | ")]
    random.Random(3).shuffle(said); said = said[:n]
    test = [(c.strip(), s.strip()) for l in open(Path(__file__).parent / "test.txt") if ":=" in l and l[0] != "#" for c, r in [l.split(":=", 1)] for s in r.split(";;")]
    with ThreadPoolExecutor(4) as pool: t = list(pool.map(hear, [s for _, s in test])); a = list(pool.map(hear, [x["say"] for x in held])); b = list(pool.map(hear, [s for _, s in said]))
finally: srv.terminate(); srv.wait()
print(f"a sentence takes {sorted(alone)[2]:.0f} ms on the {'graphics card' if card else 'processor'}")
tell("Like the examples", [(calls(g) == calls(x["call"]), sure, f"{x['say']} -> {g.replace('<escape>', '').replace('<start_function_call>', '').replace('<end_function_call>', ' ')}") for x, (g, sure, _) in zip(held, a)])
tool = max((ROOT / "target/x86_64-unknown-linux-musl/debug/examples").glob("tool"), key=os.path.getmtime)
acts = subprocess.run([tool], input="".join(g.replace("\n", " ") + "\n" for g, _, _ in b), capture_output=True, text=True).stdout.splitlines(); rows = []
for (want, s), (g, sure, _), act in zip(said, b, acts):
    act = act.split(" => ", 1)[-1]; act = re.sub(r'^(Do\(|Maybe\(".*?", )', "", act); rows.append((act.startswith(want), sure, f"{s} -> {act[:70]}, not {want}"))
tell("The rules' own list, never seen", rows)
def plain(c):
    name, args = re.fullmatch(r"(\w+)\((.*)\)", c).groups(); return [(name, frozenset(tuple(x.split(":", 1)) for x in filter(None, args.split(","))))]
def got(g): return [(n, frozenset((k, a or b) for k, a, b in v)) for n, v in calls(g)]
tell("Everyday sentences, test.txt", [(got(g) == plain(c), sure, f"{s} -> {re.sub('<[a-z_]+>', '', g)}, not {c}") for (c, s), (g, sure, _) in zip(test, t)])

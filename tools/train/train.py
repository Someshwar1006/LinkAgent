#!/usr/bin/env python3
"""Trains the small AI on the examples of make_data.py, for a set number of minutes.

  train.py <examples> <FunctionGemma, as downloaded> <where the result goes> [--minutes 50] [--device cuda]

Only the 18 layers learn. The word table, two thirds of the model, stays as it is, which leaves enough room on a card with
4 GB. A power cut costs ten minutes at most: started again with the same folders it goes on from the last save."""
import argparse, json, math, os, random, re, time
os.environ.update(HF_HUB_OFFLINE="1", TOKENIZERS_PARALLELISM="false")
import torch, torch.nn.functional as F
from pathlib import Path
from transformers import AutoTokenizer, Gemma3ForCausalLM

a = argparse.ArgumentParser(); a.add_argument("data", type=Path); a.add_argument("base", type=Path); a.add_argument("out", type=Path)
a.add_argument("--minutes", type=float, default=50); a.add_argument("--device", default="cuda"); a.add_argument("--batch", type=int, default=32); a.add_argument("--lr", type=float, default=3e-4)
a.add_argument("--check", type=int, default=300); a = a.parse_args()
dev = torch.device(a.device); random.seed(1); torch.manual_seed(1); a.out.mkdir(parents=True, exist_ok=True)

tok = AutoTokenizer.from_pretrained(a.base, local_files_only=True)
def prompt(say): return f"<bos><start_of_turn>user\n{say.lower()}<end_of_turn>\n<start_of_turn>model\n"
def read(part): return [json.loads(l) for l in open(a.data / f"{part}.jsonl")]
def ids(t): return tok(t, add_special_tokens=False)["input_ids"]
train = [(ids(prompt(x["say"])), ids(x["call"] + "<end_of_turn>")) for x in read("train")]; held = read("held")

m = Gemma3ForCausalLM.from_pretrained(a.base, local_files_only=True, dtype=torch.float32, attn_implementation="sdpa").to("cpu")
table = m.model.embed_tokens.weight.data.to(torch.float16 if dev.type == "cuda" else torch.float32).to(dev); scale = m.config.hidden_size ** 0.5
body = m.model; body.embed_tokens = torch.nn.Identity(); body.to(dev); m.lm_head = torch.nn.Identity()
learn = [p for p in body.parameters() if p.requires_grad]
used = torch.tensor(sorted({t for _, c in train for t in c}), device=dev)
opt = torch.optim.AdamW(learn, lr=a.lr, betas=(0.9, 0.99), weight_decay=0.01)
print(f"{len(train)} examples, {sum(p.numel() for p in learn) / 1e6:.0f} million weights learn, answers use {len(used)} of {len(table)} words", flush=True)

def words(i): return F.embedding(i, table).float() * scale

def batches():
    """Sentences of about the same length together, in another order every time."""
    while True:
        l = sorted(range(len(train)), key=lambda i: len(train[i][0]) + len(train[i][1]) + random.random() * 6)
        b = [l[i:i + a.batch] for i in range(0, len(l), a.batch)]; random.shuffle(b); yield from b

def loss_of(batch):
    n = max(len(p) + len(c) for p, c in batch); x = torch.zeros(len(batch), n, dtype=torch.long); mask = torch.zeros_like(x); row, col, goal = [], [], []
    for r, (p, c) in enumerate(batch):
        s = p + c; x[r, :len(s)] = torch.tensor(s); mask[r, :len(s)] = 1
        for k in range(len(c)): row.append(r); col.append(len(p) + k - 1); goal.append(c[k])
    h = body(inputs_embeds=words(x.to(dev)), attention_mask=mask.to(dev), use_cache=False).last_hidden_state[torch.tensor(row, device=dev), torch.tensor(col, device=dev)]
    # Against the words that answers use, and others by chance: all 262144 at once would not fit.
    some = torch.unique(torch.cat([used, torch.randint(0, len(table), (12000,), device=dev)]))
    return F.cross_entropy(h @ table[some].float().T, torch.searchsorted(some, torch.tensor(goal, device=dev)))

@torch.no_grad()
def answer(says, most=90):
    """The most likely answers, word by word."""
    l = [ids(prompt(s)) for s in says]; n = max(map(len, l)); end = tok.convert_tokens_to_ids("<end_of_turn>")
    x = torch.tensor([[0] * (n - len(p)) + p for p in l], device=dev); mask = torch.tensor([[0] * (n - len(p)) + [1] * len(p) for p in l], device=dev)
    out = [[] for _ in l]; done = torch.zeros(len(l), dtype=torch.bool, device=dev); past = None; step = x
    for _ in range(most):
        pos = (mask.cumsum(1) - 1).clamp(min=0)[:, -step.shape[1]:]
        r = body(inputs_embeds=words(step), attention_mask=mask, position_ids=pos, past_key_values=past, use_cache=True); past = r.past_key_values
        t = (r.last_hidden_state[:, -1] @ table.float().T if dev.type == "cpu" else (r.last_hidden_state[:, -1].to(table.dtype) @ table.T)).argmax(-1); done |= t == end
        for i, w in enumerate(t.tolist()):
            if not done[i]: out[i].append(w)
        if done.all(): break
        step = t[:, None]; mask = torch.cat([mask, torch.ones_like(step)], 1)
    return [tok.decode(o) for o in out]

def calls(t): return [(n, frozenset(re.findall(r"(\w+):(?:<escape>(.*?)<escape>|(-?\d+))", b))) for n, b in re.findall(r"call:(\w+)\{(.*?)\}<end_function_call>", t)]

def check(n):
    body.eval(); l = held[:n]; same = tool = 0; wrong = []
    for i in range(0, len(l), 50):
        for x, got in zip(l[i:i + 50], answer([x["say"] for x in l[i:i + 50]])):
            g, w = calls(got), calls(x["call"]); same += g == w; tool += [c[0] for c in g] == [c[0] for c in w]
            if g != w: wrong.append(f"  {x['say']}\n     {got}\n     not {x['call']}")
    body.train(); print(f"held out: {same / len(l):.1%} exactly right, {tool / len(l):.1%} the right tool, of {len(l)}", flush=True); return wrong

save = a.out / "going.pt"; spent = steps = 0
if save.is_file():
    s = torch.load(save, map_location=dev, weights_only=True); body.load_state_dict(s["body"]); opt.load_state_dict(s["opt"]); spent, steps = s["spent"], s["steps"]; print(f"goes on after {spent / 60:.0f} minutes", flush=True)
def keep(full):
    s = {"body": body.state_dict(), "spent": spent + time.time() - t0, "steps": steps, **({"opt": opt.state_dict()} if full else {})}; t = a.out / "new.pt"; torch.save(s, t); os.replace(t, save if full else a.out / "layers.pt")

body.train(); t0 = last = said = time.time(); total = a.minutes * 60; low = None; go = batches()
while (now := spent + time.time() - t0) < total:
    part = now / total
    for g in opt.param_groups: g["lr"] = a.lr * min(1, (steps + 1) / 60) * (0.5 + 0.5 * math.cos(math.pi * part) + 0.02)
    b = [train[i] for i in next(go)]
    try:
        loss = loss_of(b); loss.backward()
    except torch.cuda.OutOfMemoryError:
        if len(b) <= 8: raise
        opt.zero_grad(set_to_none=True); torch.cuda.empty_cache(); a.batch = max(8, a.batch // 2); go = batches(); print(f"{a.batch} sentences at once from here on", flush=True); continue
    torch.nn.utils.clip_grad_norm_(learn, 1.0); opt.step(); opt.zero_grad(set_to_none=True); steps += 1
    v = loss.item(); low = v if low is None else low * 0.97 + v * 0.03
    if time.time() - said > min(60, total / 8): said = time.time(); print(f"{part:4.0%}  step {steps}  off by {low:.4f}  {steps * a.batch / len(train):.2f} times through", flush=True)
    if time.time() - last > 600: last = time.time(); keep(True)
keep(False); wrong = check(a.check); print("\n".join(wrong[:12]))
if dev.type == "cuda": print(f"most memory on the card: {torch.cuda.max_memory_allocated() / 2**20:.0f} MB")

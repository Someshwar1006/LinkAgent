#!/usr/bin/env python3
"""Puts trained layers into a file that llama.cpp reads: export.py <FunctionGemma, as downloaded> <a GGUF of it> <layers.pt, or -> <out.gguf>

Settings and words come from the GGUF that is already here, so nothing else is needed. With "-" the layers stay untrained, for
checking this script. The result has 16 bits per weight; tools/train/finish.sh makes the small one from it."""
import sys
import gguf, numpy as np, torch
from gguf import GGUFReader, GGUFWriter, GGUFValueType as T
from safetensors import safe_open

base, like, layers, out = sys.argv[1:5]
old = GGUFReader(like); w = GGUFWriter(out, "gemma3")
for k, f in old.fields.items():
    if k.startswith(("GGUF.", "quantize.")) or k in ("general.architecture", "general.file_type", "general.quantization_version"): continue
    v = f.contents()
    if k == "general.name": v = "LinkAgent FunctionGemma 270M"
    if f.types[0] == T.ARRAY: w.add_array(k, v)
    else: w.add_key_value(k, v, f.types[0])
w.add_file_type(gguf.LlamaFileType.MOSTLY_F16)

t = {}
with safe_open(f"{base}/model.safetensors", "pt") as s:
    for k in s.keys(): t[k.removeprefix("model.")] = s.get_tensor(k)
if layers != "-":
    new = torch.load(layers, map_location="cpu", weights_only=True)["body"]
    assert set(new) <= set(t), set(new) - set(t)
    t.update(new)
NAMES = {"input_layernorm": "attn_norm", "self_attn.q_proj": "attn_q", "self_attn.k_proj": "attn_k", "self_attn.v_proj": "attn_v", "self_attn.o_proj": "attn_output", "self_attn.q_norm": "attn_q_norm", "self_attn.k_norm": "attn_k_norm",
    "post_attention_layernorm": "post_attention_norm", "pre_feedforward_layernorm": "ffn_norm", "post_feedforward_layernorm": "post_ffw_norm", "mlp.gate_proj": "ffn_gate", "mlp.up_proj": "ffn_up", "mlp.down_proj": "ffn_down"}
def name(k):
    if k == "embed_tokens.weight": return "token_embd.weight"
    if k == "norm.weight": return "output_norm.weight"
    _, n, rest = k.split(".", 2); return f"blk.{n}.{NAMES[rest.removesuffix('.weight')]}.weight"
have = {name(k): v for k, v in t.items() if k != "lm_head.weight"}
want = {x.name: [int(n) for n in reversed(x.shape)] for x in old.tensors}
assert set(have) == set(want), set(have) ^ set(want)
for n, shape in want.items():
    v = have[n].float()
    assert list(v.shape) == shape, (n, list(v.shape), shape)
    # Gemma counts these from one, llama.cpp from zero.
    v = (v + 1 if n.endswith("norm.weight") else v).numpy()
    w.add_tensor(n, v if v.ndim == 1 else v.astype(np.float16))
w.write_header_to_file(); w.write_kv_data_to_file(); w.write_tensors_to_file(); w.close()
print(out, len(want), "tensors")

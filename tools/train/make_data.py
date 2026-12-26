#!/usr/bin/env python3
"""Turns sentences.txt into examples for the small AI: train.jsonl and held.jsonl, each line {"say": ..., "call": ...}.

Everything in them is invented. Held-out examples come from phrasings the model never sees in training, not only from other
words in the same phrasing: make_data.py <output folder> [examples per call]"""
import json, random, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

R = random.Random(7)
OUT = Path(sys.argv[1]); EACH = int(sys.argv[2]) if len(sys.argv) > 2 else 420

APPS = "spotify youtube chrome firefox vlc discord steam brave whatsapp telegram netflix".split()
PROGS = APPS + ["gimp", "blender", "obs", "vs code", "the terminal", "settings", "the calculator", "files", "gmail", "google maps", "instagram", "photos", "the camera", "calendar", "notes",
    "krita", "inkscape", "libreoffice", "zoom", "teams", "slack", "github", "amazon", "minecraft", "the clock", "outlook", "kdenlive", "audacity", "signal", "reddit", "linkedin", "swiggy", "zomato", "google drive"]
PLAYERS = ["spotify", "youtube", "vlc", "yt", "youtube music", "netflix"]
PEOPLE = ["mom", "dad", "mum", "ravi", "priya", "nikhil", "suresh", "amma", "appa", "anna", "meera", "rahul", "my brother", "my sister", "sarah", "john", "ali", "uncle raj", "divya", "arjun", "kavya", "the plumber",
    "my boss", "sam", "lisa", "karthik", "neha", "grandma", "chris", "maria", "vikram", "anita", "deepak", "zoe", "ben"]
MSG = ["im late", "im on my way", "ill call you later", "happy birthday", "where are you", "good night", "ok", "hi", "reached home", "can we meet tomorrow", "dinner is ready", "ill be there in 10 minutes", "send me the notes",
    "thanks a lot", "are you free tonight", "the meeting is at 5", "i sent the file", "call me when you can", "cant come today", "whats up", "please buy milk", "good luck", "i love you", "sorry", "did you eat",
    "the train is delayed", "im in class", "see you soon", "yes", "no problem", "bring an umbrella", "im stuck in traffic", "check your mail", "lets play tonight", "congrats", "how was the exam"]
SONGS = ["despacito", "blinding lights", "bohemian rhapsody", "some jazz", "lofi", "lofi beats", "arijit singh", "ar rahman songs", "taylor swift", "the weeknd", "coldplay", "my workout playlist", "some rock", "shape of you",
    "believer", "interstellar soundtrack", "old tamil songs", "hindi songs", "rain sounds", "classical music", "discover weekly", "starboy", "linkin park", "white noise", "the new album by adele", "daft punk", "kesariya"]
TASKS = ["call mom", "drink water", "pay rent", "take out the trash", "stretch", "buy milk", "submit the assignment", "charge my phone", "check the oven", "water the plants", "go to the gym", "send the report", "take my medicine",
    "book tickets", "study physics", "feed the cat", "leave for the airport", "renew my passport", "call the bank", "pick up the kids", "eat", "sleep", "join the meeting", "check the render", "back up my files", "reply to priya"]
WORDS = ["camera logs", "resume", "cv", "budget", "invoice", "ticket", "boarding pass", "trip plan", "thesis", "chapter 3", "electricity bill", "passport", "project report", "meeting notes", "certificate", "tax return", "wedding",
    "logo", "wallpaper", "lecture 5", "bank statement", "recipe", "id card", "exam timetable", "presentation draft", "server log", "backup", "contract", "marksheet", "song lyrics", "aadhaar", "insurance", "holiday", "sketch"]
KINDS = ["pdf", "photo", "photos", "screenshot", "screenshots", "video", "videos", "document", "zip", "spreadsheet", "presentation", "song", "picture", "pictures", "apk"]
WHENS = ["yesterday", "today", "last week", "last tuesday", "last monday", "on friday", "this week", "last month", "two days ago", "3 days ago", "in november", "last weekend", "this morning"]
CLOCK = ["7", "7 am", "6:30", "6 30 am", "8 pm", "5:45", "9 tomorrow", "7 tomorrow morning", "10 pm", "half past 6", "6", "noon", "4:15 pm", "7:20", "11", "8 on monday"]
RWHEN = ["at 5", "at 6 pm", "in 10 minutes", "in 20 min", "in an hour", "in 2 hours", "tomorrow", "tomorrow at 9", "tonight", "at 8:30", "on monday", "on friday at 4", "in half an hour", "in 45 mins", "tomorrow morning", "this evening",
    "at noon", "next week", "every day at 9", "on sunday at 11"]
DELAY = ["in 10 minutes", "in 30 min", "in 1 hour", "in 2 hours", "at 11 pm", "at midnight", "in 45 minutes", "at 1 am", "in half an hour", "in 5 min"]
TOPIC = ["quantum physics", "rust", "machine learning", "the moon", "black holes", "history", "the stock market", "python decorators", "coffee", "photosynthesis", "football", "ai", "electric cars", "world war 2", "chess", "calculus",
    "climate change", "docker", "music theory", "dogs", "the pyramids", "blockchain", "philosophy", "cooking", "yoga", "linux", "volcanoes", "dreams"]
QUERY = ["best pizza near me", "rust async tutorial", "flights to goa", "ipl score", "cheap laptops", "how to tie a tie", "weather in chennai", "python list comprehension", "usd to inr", "nearest pharmacy", "movie showtimes", "kde plasma widgets",
    "blender donut tutorial", "used cameras", "news today", "how to fix a leaking tap", "gpu prices", "train timings", "recipes with eggs", "marvel movies in order", "iphone 18 review", "bus to mysore"]
NOTE = ["dinner is ready", "the render is done", "im leaving", "check the oven", "come downstairs", "the build failed", "hello", "backup finished", "test", "lunch time", "look at your phone", "the download is complete", "meeting in 5"]
JOB = ["build", "render", "test", "tests", "script", "training", "compile", "backup", "job", "export", "app build", "upload"]
FOLDER = ["downloads", "documents", "pictures", "music", "videos", "desktop"]
MAPP = ["whatsapp", "gmail", "instagram", "insta", "telegram", "mail", "sms", "discord", "teams"]
SLOTS = {
    "n150": lambda: str(R.choice([R.randrange(0, 101), R.randrange(0, 101, 5), R.randrange(0, 101, 10), R.randrange(100, 151, 5)])), "n100": lambda: str(R.choice([R.randrange(0, 101), R.randrange(0, 101, 10)])),
    "mins": lambda: str(R.choice([1, 2, 3, 5, 5, 10, 10, 15, 20, 25, 30, 45, 60, 90, R.randrange(1, 60)])), "app": lambda: R.choice(APPS), "prog": lambda: R.choice(PROGS), "player": lambda: R.choice(PLAYERS), "person": lambda: R.choice(PEOPLE),
    "msg": lambda: R.choice(MSG), "song": lambda: R.choice(SONGS), "task": lambda: R.choice(TASKS), "fwords": lambda: R.choice(WORDS), "kind": lambda: R.choice(KINDS), "when": lambda: R.choice(WHENS), "clock": lambda: R.choice(CLOCK),
    "rwhen": lambda: R.choice(RWHEN), "delay": lambda: R.choice(DELAY), "topic": lambda: R.choice(TOPIC), "query": lambda: R.choice(QUERY), "note": lambda: R.choice(NOTE), "job": lambda: R.choice(JOB), "folder": lambda: R.choice(FOLDER),
    "level": lambda: str(R.choice([10, 15, 20, 25, 30, 40, 50, 60, 70, 75, 80, 85, 90, 95])), "mapp": lambda: R.choice(MAPP), "dev": lambda: R.choice(["phone", "laptop"]), "paction": lambda: R.choice(["shutdown", "sleep", "restart"]),
}
# How a slot is written in a sentence when that differs from its value in the call.
SAID = {"paction": {"shutdown": ["shut down", "shutdown", "turn off", "switch off"], "sleep": ["sleep", "go to sleep", "suspend"], "restart": ["restart", "reboot"]}}
SHORT = {"you": "u", "your": "ur", "are": "r", "please": "pls", "tomorrow": "tmrw", "message": "msg", "volume": "vol", "youtube": "yt", "instagram": "insta", "what": "wat", "minutes": "mins", "because": "coz", "with": "wit", "okay": "ok",
    "tonight": "tonite", "people": "ppl", "brightness": "brightnes", "whatsapp": "wa", "to": "2", "for": "4", "the": "da", "why": "y", "have": "hav", "want": "wanna"}
NEAR = {a: b for a, b in zip("qwertyuiopasdfghjklzxcvbnm", ["wa", "qe", "wr", "et", "ry", "tu", "yi", "uo", "ip", "ol", "qs", "ad", "sf", "dg", "fh", "gj", "hk", "jl", "ko", "xa", "zc", "xv", "cb", "vn", "bm", "nk"])}

def expand(t):
    """One random reading of {a|b} and [a|b], from the inside out."""
    while True:
        m = re.search(r"\{([^{}\[\]]*)\}|\[([^{}\[\]]*)\]", t)
        if not m: return re.sub(r"\s+", " ", t).strip()
        pick = R.choice(m[1].split("|")) if m[1] is not None else (R.choice(m[2].split("|")) if R.random() < 0.42 else "")
        t = t[:m.start()] + pick + t[m.end():]

def slip(w):
    """A word as it comes out in a hurry."""
    if len(w) < 3 or not w.isalpha(): return w
    i = R.randrange(len(w) - 1); k = R.random()
    if k < 0.42: return w[:i] + w[i + 1] + w[i] + w[i + 2:]                    # taht
    if k < 0.62: return w[:i + 1] + w[i + 2:]                                  # shoud
    if k < 0.76: return w[:i + 1] + w[i:]                                      # vvery
    if k < 0.90: return w[:i + 1] + R.choice(NEAR.get(w[i], w[i])) + w[i + 1:]  # laptiop
    return w[:i] + R.choice(NEAR.get(w[i], w[i])) + w[i + 1:]

def hurry(s, keep):
    """Typos, short forms and fillers. Words of a value in the call stay readable: at most one slip in them."""
    level = R.choice([0, 0, 0.08, 0.16, 0.3]); words = s.split(" "); out = []; held = 0
    for w in words:
        if w in keep:
            if level and R.random() < 0.10 and not held: w, held = slip(w), 1
        elif w in SHORT and R.random() < level * 1.6: w = SHORT[w]
        elif R.random() < level: w = slip(w)
        if out and R.random() < level * 0.12 and out[-1].isalpha() and w.isalpha(): out[-1] += w
        else: out.append(w)
    s = " ".join(out)
    if R.random() < 0.16: s = R.choice(["hey ", "can you ", "can u ", "please ", "pls ", "yo ", "ok ", "bro ", "could you ", "linkagent "]) + s
    if R.random() < 0.18: s += R.choice([" pls", " please", " lol", " bro", " now", " thanks", "?", "??", " right now", " for me", "!"])
    if R.random() < 0.12: s = s[0].upper() + s[1:]
    return s

def value(v): return v if re.fullmatch(r"-?\d+", v) else f"<escape>{v}<escape>"

def one(call, phrase):
    s, got = expand(phrase), {}
    for name in re.findall(r"<(\w+)>", s + " " + call):
        got.setdefault(name, SLOTS[name]())
    if "<topic>" in s:  # Two different ones in one question.
        while "<topic>" in s: s = s.replace("<topic>", R.choice(TOPIC), 1)
    keep = set()
    for k, v in got.items():
        said = R.choice(SAID[k][v]) if k in SAID else v
        s = s.replace(f"<{k}>", said); keep |= set(v.split())
    name, args = re.fullmatch(r"(\w+)\((.*)\)", call).groups()
    parts = []
    for a in filter(None, args.split(",")):
        k, v = a.split(":", 1); v = re.sub(r"<(\w+)>", lambda m: got[m[1]], v)
        parts.append(f"{k}:{value(v)}")
    return hurry(s, keep), f"<start_function_call>call:{name}{{{','.join(parts)}}}<end_function_call>"

def lessons(*names):
    """Every call with all its phrasings."""
    all = {}
    for n in names:
        for line in (Path(__file__).parent / n).read_text().splitlines():
            if ":=" not in line or line.startswith("#"): continue
            call, rest = (x.strip() for x in line.split(":=", 1)); all.setdefault(call, []).extend(p.strip() for p in rest.split(";;"))
    return all

def bag(s): return frozenset(re.sub(r"[^a-z0-9 ]", "", s.lower()).split())

TEST = [bag(s) for l in lessons("test.txt").values() for s in l]; BY_WORD = {}
for b in TEST:
    for w in b: BY_WORD.setdefault(w, set()).add(b)
def tested(s):
    """The same words as a sentence of the test, or nearly."""
    b = bag(s); near = set().union(*(BY_WORD.get(w, ()) for w in b)) if b else ()
    return any(len(b & t) / len(b | t) > 0.8 for t in near)

def known(says):
    """Which sentences the rules understand by themselves."""
    tools = [t for k in ("release", "debug") if (t := Path(__file__).resolve().parents[2] / f"target/x86_64-unknown-linux-musl/{k}/examples/try").is_file()]
    if not tools: return [False] * len(says)
    part = lambda l: subprocess.run([tools[0]], input="".join(s + "\n" for s in l), capture_output=True, text=True).stdout.splitlines()
    with ThreadPoolExecutor(10) as pool: out = [o for l in pool.map(part, [says[i:i + 1500] for i in range(0, len(says), 1500)]) for o in l]
    assert len(out) == len(says), (len(out), len(says))
    return [not o.rstrip().endswith("Unknown") for o in out]

def main():
    sets = {"train": {}, "held": {}}
    for call, phrases in lessons("sentences.txt", "more.txt").items():
        EACH = max(300, min(900, 60 * len(phrases)))
        R.shuffle(phrases)
        # One phrasing in six is only for the check. What has one or two phrasings keeps them.
        n = len(phrases) // 6 if len(phrases) >= 4 else 0
        n = max(n, 1 if len(phrases) >= 4 else 0)
        for part, some, many in (("held", phrases[:n], EACH // 14), ("train", phrases[n:], 6000 if call == "ask()" else EACH)):
            tries = 0; have = 0
            while some and have < many and tries < many * 6:
                tries += 1; s, c = one(call, R.choice(some))
                if tested(s): continue
                if s.lower() not in sets[part] and s.lower() not in sets["train"]: sets[part][s.lower()] = (s, c); have += 1
    # Two wishes in one sentence are two calls.
    # The rules come first, so what they know is seen here less often. A little of it stays: it is how things are called.
    l = list(sets["train"]); keep = {}
    for s, k in zip(l, known(l)):
        if not k or R.random() < 0.4: keep[s] = sets["train"][s]
    print("known to the rules:", len(l) - sum(1 for _ in keep), "left out of", len(l)); sets["train"] = keep
    singles = [v for v in sets["train"].values() if "call:ask" not in v[1] and len(v[0]) < 45]
    for _ in range(EACH * 6):
        a, b = R.sample(singles, 2); s = a[0].rstrip("?!. ") + R.choice([" and ", " and then ", " then ", ", ", " and also "]) + b[0][0].lower() + b[0][1:]
        sets["train"][s.lower()] = (s, a[1] + b[1])
    OUT.mkdir(parents=True, exist_ok=True)
    for part, d in sets.items():
        l = list(d.values()); R.shuffle(l)
        (OUT / f"{part}.jsonl").write_text("".join(json.dumps({"say": s, "call": c}, ensure_ascii=False) + "\n" for s, c in l))
        print(part, len(l), "examples,", len({c.split("{")[0] for _, c in l}), "tools")

main()

#!/usr/bin/env python3
"""Records who wrote, for the car and the headphones: "Message from Asha." in one good voice. Everything stays on this laptop.

names.py EXTRA.json    names of the phone's contacts, and those in EXTRA.json (a list) -> data/voices/
names.py --lines       the lines that are the same for everybody -> android/app/src/main/res/raw/say_*.ogg

SPEECH is the folder of a program with factory/voice/orpheus.py (Orpheus 3B, run by llama.cpp). It ends with 75 if the graphics card is busy."""
import fcntl, hashlib, json, os, re, subprocess, sys, tempfile, time, zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parents[1]
OUT = HERE / "data/voices"
VOICE = "leah"
# Raise it to record everything again.
ROUND = 1
# Another number gives other takes of what is missing.
FIRST = int(os.environ.get("SEED", 1))
LINES = {
    "say_unknown": "Message from someone new.", "say_new": "You have a new message.", "say_more": "And there are more.",
    "say_hint": "Press next to read the message, or press back to mute for this ride.", "say_muted": "Okay. Muted for this ride.",
    "say_whatsapp": "On WhatsApp.", "say_instagram": "On Instagram.", "say_telegram": "On Telegram.", "say_sms": "In your text messages.", "say_discord": "On Discord.",
    "say_snapchat": "On Snapchat.", "say_teams": "On Microsoft Teams.", "say_linkedin": "On Linked In.", "say_x": "On X.", "say_facebook": "On Facebook.", "say_threads": "On Threads.",
}


def key(name):
    """What a name is found by. Voices.key in the app does the same."""
    return "".join(c for c in name.lower() if c.isalnum())


def spoken(name):
    t = " ".join(re.sub(r"[^\w\s.'-]|_", " ", name).split())
    return " ".join(w.capitalize() if len(w) > 3 and w.isupper() else w for w in t.split()).strip(" .-")


def wanted(extra):
    f = HERE / "data/phone/people.json"
    l = [p["name"] for p in json.loads(f.read_text())] if f.exists() else []
    l += json.loads(Path(extra).read_text()) if extra else []
    # A number alone is somebody new.
    return {key(n): f"Message from {spoken(n)}." for n in l if any(c.isalpha() for c in n) and len(spoken(n)) in range(2, 40)}


def free():
    r = subprocess.run(["nvidia-smi", "--query-gpu=memory.free,utilization.gpu", "--format=csv,noheader,nounits"], capture_output=True, text=True).stdout.split(",")
    return len(r) == 2 and int(r[0]) > 3300 and int(r[1]) < 25


def record(todo, put):
    """todo: name -> sentence. put(name, wave file) for each."""
    base = Path(os.environ["SPEECH"])
    lock = open(base / "data/gpu.lock", "a")
    try: fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError: sys.exit(75)
    if not free(): sys.exit(75)
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(base / "factory/voice"))
    import soundfile, urllib.request, orpheus
    from snac import SNAC
    orpheus.PORT = 8937

    class Voice(orpheus.Orpheus):
        def __enter__(self):
            self.snac = SNAC.from_pretrained(str(base / "models/tts/snac_24khz")).eval()
            srv = next((base / "tools/llama").rglob("llama-server"))
            self.log = open(os.devnull, "w")
            self.p = subprocess.Popen([srv, "-m", self.FILE, "-ngl", "99", "-c", "8192", "-np", str(self.slots), "--kv-unified", "-t", "4", "--host", "127.0.0.1", "--port", str(orpheus.PORT)],
                                      env=dict(os.environ, LD_LIBRARY_PATH=f"{srv.parent}:{base}/tools/llama/cudart"), stdout=self.log, stderr=self.log)
            while self.p.poll() is None:
                try: urllib.request.urlopen(f"http://127.0.0.1:{orpheus.PORT}/health", timeout=2); return self
                except OSError: time.sleep(1)
            sys.exit(75)

    with Voice(slots=4) as v, tempfile.TemporaryDirectory() as d:
        def one(i):
            n, text = i
            long = .5 + len(text) / 13
            best = None
            # A take that is far too long or too short has babbled or swallowed something.
            for seed in range(FIRST, FIRST + 4):
                x = v.say(text, VOICE, seed)
                off = abs(len(x) / orpheus.SR / long - 1)
                if best is None or off < best[0]: best = off, x
                if off < .4: break
            f = Path(d) / f"{abs(hash(n))}.wav"
            soundfile.write(f, best[1], orpheus.SR)
            put(n, f)
            return best[0]
        with ThreadPoolExecutor(4) as pool:
            for k, off in enumerate(pool.map(one, todo.items()), 1):
                if k % 20 == 0 or k == len(todo): print(f"{k}/{len(todo)}", flush=True)
                if off > .6: print("odd length:", list(todo)[k - 1] if "--lines" in sys.argv else k, flush=True)


def ogg(wav, to):
    cut = "silenceremove=start_periods=1:start_threshold=-45dB"
    tmp = to.with_name("." + to.name)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", wav, "-af", f"{cut},areverse,{cut},areverse,loudnorm=I=-15:TP=-1.5,aresample=24000,apad=pad_dur=0.06", "-ac", "1", "-c:a", "libvorbis", "-q:a", "3", tmp], check=True)
    tmp.rename(to)


def main():
    if "--lines" in sys.argv:
        raw = HERE / "android/app/src/main/res/raw"
        return record({n: t for n, t in LINES.items() if not (raw / f"{n}.ogg").exists()}, lambda n, w: ogg(w, raw / f"{n}.ogg"))
    want = wanted(sys.argv[1] if len(sys.argv) > 1 else None)
    OUT.mkdir(parents=True, exist_ok=True)
    name = {k: hashlib.sha256(f"{ROUND}{VOICE}{t}".encode()).hexdigest()[:16] + ".ogg" for k, t in want.items()}
    todo = {k: t for k, t in want.items() if not (OUT / name[k]).exists()}
    try:
        if todo: record(todo, lambda k, w: ogg(w, OUT / name[k]))
    finally: pack({k: f for k, f in name.items() if (OUT / f).exists()})


def pack(have):
    """One file with all of them. Its name changes when something in it does."""
    if not have: return
    to = OUT / f"voices-{hashlib.sha256(json.dumps([(k, f, (OUT / f).stat().st_size) for k, f in sorted(have.items())]).encode()).hexdigest()[:12]}.zip"
    if not to.exists():
        with zipfile.ZipFile(OUT / ".new", "w") as z:
            z.writestr("index.json", json.dumps(have))
            for f in set(have.values()): z.write(OUT / f, f)
        (OUT / ".new").rename(to)
    for old in OUT.glob("voices-*.zip"):
        if old != to: old.unlink()


if __name__ == "__main__": main()

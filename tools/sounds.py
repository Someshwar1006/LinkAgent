#!/usr/bin/python3 -I
"""Makes the app's notification sounds, each from nothing but arithmetic. Usage: sounds.py FOLDER"""
import math, random, struct, subprocess, sys

RATE = 48000
sin, exp, pi = math.sin, math.exp, math.pi

def blank(long): return [0.0] * int(RATE * long)

def add(out, start, long, f):
    s = int(start * RATE)
    for i in range(min(int(long * RATE), len(out) - s)): out[s + i] += f(i / RATE)

def low(x, hz):
    """Takes the sharpness out."""
    a, y = 1 - exp(-2 * pi * hz / RATE), 0.0
    for i, v in enumerate(x): y += a * (v - y); x[i] = y
    return x

def drop():
    """Two drops of water: the pitch jumps up as the bubble closes."""
    out = blank(0.9)
    for start, base, loud in ((0.0, 520, 1.0), (0.17, 760, 0.8)):
        phase = [0.0]
        def f(t):
            phase[0] += 2 * pi * (base + base * 1.1 * min(1, t / 0.07) ** 2) / RATE
            return loud * min(1, t / 0.003) * exp(-t / 0.055) * sin(phase[0])
        add(out, start, 0.5, f)
    return out

def string(out, start, hz, loud, dull=0.5, keep=0.996, long=1.4):
    """A plucked string: noise that goes round and loses its edges."""
    r = random.Random(int(hz)); n = int(RATE / hz); ring = low([r.uniform(-1, 1) for _ in range(n)], 3800)
    s = int(start * RATE); last = 0.0
    for i in range(min(int(long * RATE), len(out) - s)):
        v = ring[i % n]; ring[i % n] = keep * (dull * v + (1 - dull) * last); last = v
        out[s + i] += loud * v * min(1, i / 60)

def harp():
    """Four quick strings upwards."""
    out = blank(1.6)
    for k, hz in enumerate((392.0, 493.88, 587.33, 783.99)): string(out, k * 0.065, hz, 0.8 + 0.1 * k)
    return out

def wood():
    """Three knocks on wooden bars, the last one higher."""
    out = blank(0.9)
    for start, hz, loud in ((0.0, 349.23, 0.8), (0.11, 349.23, 0.65), (0.24, 523.25, 1.0)):
        add(out, start, 0.6, lambda t: loud * min(1, t / 0.0015) * (sin(2 * pi * hz * t) * exp(-t / 0.13) + 0.42 * sin(2 * pi * hz * 3.93 * t) * exp(-t / 0.035) + 0.16 * sin(2 * pi * hz * 9.2 * t) * exp(-t / 0.012)))
    return out

def orbit():
    """A warm swell that opens and floats away."""
    out = blank(1.8)
    for k, hz in enumerate((220.0, 329.63, 440.0, 659.26)):
        for off in (-0.7, 0.7):
            add(out, k * 0.05, 1.7, lambda t: 0.3 * min(1, t / 0.12) * exp(-t / 0.42) * sum(sin(2 * pi * (hz + off) * n * t + 0.25 * sin(2 * pi * 5 * t)) / n ** 1.6 for n in range(1, 6)))
    return low(out, 2600)

def blip():
    """Two short tones of an old game."""
    out = blank(0.55)
    for start, hz, long in ((0.0, 587.33, 0.075), (0.085, 1174.66, 0.3)):
        add(out, start, long, lambda t: 0.7 * min(1, t / 0.002) * exp(-t / 0.11) * sum(sin(2 * pi * hz * n * t) / n for n in (1, 3, 5, 7)))
    return low(out, 5200)

SOUNDS = {"drop": drop, "harp": harp, "wood": wood, "orbit": orbit, "blip": blip}

def room(dry, taps):
    out = dry[:]
    for delay, gain in taps:
        d = int(delay * RATE)
        for i in range(d, len(out)): out[i] += dry[i - d] * gain
    return out

if __name__ == "__main__":
    for name, make in SOUNDS.items():
        dry = make()
        sides = room(dry, ((0.029, 0.16), (0.061, 0.10), (0.109, 0.06))), room(dry, ((0.035, 0.16), (0.071, 0.10), (0.121, 0.06)))
        # All about equally loud, and none too loud at its peak.
        power = math.sqrt(max(sum(x * x for x in sides[0][i:i + 4800]) / 4800 for i in range(0, len(dry) - 4800, 1200)))
        gain = min(0.2 / power, 0.85 / max(max(map(abs, s)) for s in sides))
        n = len(dry); fade = int(RATE * 0.12); pcm = bytearray()
        for i in range(n): pcm += struct.pack("<hh", *(int(32767 * gain * s[i] * min(1.0, (n - i) / fade)) for s in sides))
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "s16le", "-ar", str(RATE), "-ac", "2", "-i", "-", "-c:a", "libvorbis", "-q:a", "5", "-map_metadata", "-1", f"{sys.argv[1]}/{name}.ogg"], input=bytes(pcm), check=True)

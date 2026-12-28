#!/usr/bin/env python3
"""Makes the sounds of the app from nothing but numbers: sound/make.py folder

One family: soft wood, felt and a little glass, all in C major so that two of
them close together never clash. Needs numpy, and afconvert from macOS.
"""
import os, subprocess, sys, tempfile, wave
import numpy as np

SR = 44100
rng = np.random.default_rng(7)
NOTE = {n: 440 * 2 ** ((i - 57) / 12) for i, n in enumerate(
    f'{n}{o}' for o in range(8) for n in 'C C# D D# E F F# G G# A A# B'.split())}


def time(length):
    return np.arange(int(length * SR)) / SR


def noise(length, low, high):
    """Air between two pitches, with soft edges."""
    n = int(length * SR)
    f = np.fft.rfftfreq(n, 1 / SR)
    s = np.fft.rfft(rng.standard_normal(n))
    s *= 1 / (1 + (low / np.maximum(f, 1)) ** 4) / (1 + (f / high) ** 4)
    x = np.fft.irfft(s, n)
    return x / np.abs(x).max()


def wood(f, decay=.32, soft=.5):
    """A marimba bar: its own overtones, each dying faster, and a felt mallet."""
    t = time(decay * 4)
    x = np.zeros_like(t)
    for ratio, loud, short in ((1, 1, 1), (2, .05, .6), (3.93, .22 * (1 - soft) + .05, .28), (9.6, .07 * (1 - soft), .1)):
        if f * ratio < 16000:
            x += loud * np.sin(2 * np.pi * f * ratio * t) * np.exp(-t / (decay * short))
    x *= 1 - np.exp(-t / (.0012 + .003 * soft))
    m = noise(.03, 300, 2600) * np.exp(-time(.03) / .005)
    x[:len(m)] += m * .16 * (1 - soft * .6)
    return x


def glass(f, decay=.7):
    t = time(decay * 4)
    x = sum(a * np.sin(2 * np.pi * f * r * t + p) * np.exp(-t / (decay * d))
            for r, a, d, p in ((1, 1, 1, 0), (1.003, .5, 1, 1), (2.76, .16, .35, 0), (5.4, .05, .16, 0)))
    return x * (1 - np.exp(-t / .003))


def sweep(length, a, b, curve=1.0, width=1.6):
    """Moving air: noise whose pitch travels from a to b."""
    n, out = int(length * SR), None
    steps = 24
    out = np.zeros(n)
    at = np.linspace(0, 1, n) ** curve * (steps - 1)
    for i in range(steps):
        f = a * (b / a) ** (i / (steps - 1))
        out += noise(length, f / width, f * width) * np.clip(1 - np.abs(at - i), 0, 1) ** .5
    return out / np.abs(out).max()


class Mix:
    def __init__(self, length):
        self.x = np.zeros((int(length * SR), 2))

    def add(self, s, at=0.0, loud=1.0, side=0.0):
        i = int(at * SR)
        s = s[:max(0, len(self.x) - i)]
        self.x[i:i + len(s), 0] += s * loud * np.cos((side + 1) * np.pi / 4)
        self.x[i:i + len(s), 1] += s * loud * np.sin((side + 1) * np.pi / 4)
        return self

    def room(self, wet=.16, length=.5):
        """A small warm room around it."""
        n = len(self.x) + int(length * SR)
        out = np.zeros((n, 2))
        out[:len(self.x)] = self.x
        for c in (0, 1):
            k = noise(length, 250, 4200) * np.exp(-time(length) / (length / 5))
            k[:int(.008 * SR)] = 0
            k /= np.sqrt((k ** 2).sum())
            m = self.x[:, c] * .8 + self.x[:, 1 - c] * .2
            size = n + len(k)
            out[:, c] += wet * np.fft.irfft(np.fft.rfft(m, size) * np.fft.rfft(k, size), size)[:n]
        self.x = out
        return self

    def save(self, path, peak):
        x = self.x * (10 ** (peak / 20) / np.abs(self.x).max())
        # Cut the silent end, and fade the last 30 ms.
        loud = np.nonzero(np.abs(x).max(axis=1) > 10 ** (-66 / 20))[0]
        x = x[:min(len(x), loud[-1] + 1)]
        k = min(len(x), int(.03 * SR))
        x[-k:] *= np.linspace(1, 0, k)[:, None]
        with tempfile.TemporaryDirectory() as d:
            w = os.path.join(d, 'a.wav')
            with wave.open(w, 'wb') as f:
                f.setnchannels(2), f.setsampwidth(2), f.setframerate(SR)
                f.writeframes((np.clip(x, -1, 1) * 32767).astype('<i2').tobytes())
            subprocess.run(['afconvert', '-f', 'm4af', '-d', 'aac', '-b', '128000', '-q', '127', w, path], check=True)
        rms = 20 * np.log10(np.sqrt((x ** 2).mean()))
        print(f'{os.path.basename(path):12} {len(x) / SR:5.2f} s  peak {peak} dB  mean {rms:6.1f} dB  {os.path.getsize(path) / 1000:.1f} KB')


def tap():      # a choice, a switch
    return Mix(.12).add(wood(NOTE['G5'], .022, .75), 0, 1).add(noise(.02, 900, 5000) * np.exp(-time(.02) / .003), 0, .12), -17


def open_():    # a tool opens
    m = Mix(.5).add(wood(NOTE['G4'], .09, .8), 0, .8, -.2).add(wood(NOTE['D5'], .11, .8), .07, .8, .2)
    return m.room(.12, .3), -17


def drop():     # files land on the window
    m = Mix(.5).add(wood(NOTE['C3'], .08, .9), .02, 1).add(sweep(.09, 3200, 700) * np.hanning(int(.09 * SR)), 0, .22)
    return m.add(wood(NOTE['G4'], .1, .8), .075, .4, .2).room(.12, .3), -13


def star():     # kept
    return Mix(1).add(glass(NOTE['E6'], .2), 0, .6, -.2).add(glass(NOTE['B6'], .24), .07, .45, .25).room(.2, .5), -19


def start():    # a search begins
    m = Mix(1).add(sweep(.5, 350, 2400) * np.sin(np.linspace(0, np.pi, int(.5 * SR))) ** 2, 0, .2)
    for i, n in enumerate(('C4', 'G4', 'C5')):
        m.add(wood(NOTE[n], .2, .7), .05 + i * .085, .7, (i - 1) * .3)
    return m.room(.18, .5), -14


def done():     # finished, nothing to boast about
    m = Mix(1.3)
    for i, n in enumerate(('G4', 'C5', 'E5')):
        m.add(wood(NOTE[n], .26, .6), i * .08, .8, (i - 1) * .35)
    return m.add(glass(NOTE['G6'], .3), .17, .1).room(.2, .6), -12


def saved(run=('C6', 'A5', 'G5', 'E5', 'D5', 'C5')):
    # The number runs down, then it is done: 0.62 s, as in the page.
    m = Mix(2)
    for i, n in enumerate(run):
        m.add(wood(NOTE[n], .07, .8), .02 + i * .088, .26 + .02 * i, .5 - i * .2)
    for i, n in enumerate(('C4', 'G4', 'E5', 'C6')):
        m.add(wood(NOTE[n], .4, .55), .62 + i * .012, (.7, .55, .7, .4)[i], (i - 1.5) * .3)
    m.add(glass(NOTE['G6'], .45), .64, .1, -.3).add(glass(NOTE['C7'], .5), .7, .07, .4)
    return m.room(.22, .8), -11


def freed():    # the same upwards, for space that grows
    return saved(('C5', 'D5', 'E5', 'G5', 'A5', 'C6'))


def sweep_():   # everything is swept away
    n = int(.62 * SR)
    m = Mix(1.2).add(sweep(.62, 500, 3400, 1.5) * np.linspace(0, 1, n) ** 1.7 * np.minimum(1, np.linspace(12, 0, n)), 0, .5)
    t = time(.09)
    pop = np.sin(2 * np.pi * np.cumsum(180 + 420 * np.exp(-t / .018)) / SR) * np.exp(-t / .028)
    return m.add(pop, .61, 1).room(.14, .4), -14


def wrong():    # did not work: calm, never a buzzer
    m = Mix(.9).add(wood(NOTE['E4'], .16, .85), 0, .9, -.15).add(wood(NOTE['B3'], .22, .9), .13, 1, .15)
    return m.room(.14, .4), -13


if __name__ == '__main__':
    to = sys.argv[1]
    os.makedirs(to, exist_ok=True)
    for name, f in dict(tap=tap, open=open_, drop=drop, star=star, start=start, done=done, saved=saved, freed=freed, sweep=sweep_, wrong=wrong).items():
        m, peak = f()
        m.save(os.path.join(to, name + '.m4a'), peak)

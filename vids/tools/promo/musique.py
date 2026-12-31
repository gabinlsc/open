"""La musique de démonstration et la bande-son du film, entièrement synthétisées : aucun échantillon, aucun droit à gérer.
120 battements par minute : une image sur quinze tombe sur un temps.
Usage : python3 musique.py musique <sortie.wav>          le morceau seul, 40 secondes
        python3 musique.py film <sortie.wav> <plan.json>  la bande-son du film, calée sur ses repères"""
import json
import sys
import wave

import numpy as np

SR = 48000
hasard = np.random.default_rng(11)


def temps(d):
    return np.arange(int(SR * d)) / SR


def hz(n):
    return 440.0 * 2 ** ((n - 69) / 12)


def filtre(son, bas=0, haut=22000):
    f = np.fft.rfftfreq(len(son), 1 / SR)
    g = 1 / np.sqrt(1 + (f / haut) ** 6)
    if bas:
        g = g / np.sqrt(1 + (bas / np.maximum(f, 1)) ** 6)
    return np.fft.irfft(np.fft.rfft(son) * g, len(son))


def doux(son, a=0.002, r=0.01):
    e = np.ones(len(son))
    i, j = max(1, int(a * SR)), max(1, int(r * SR))
    e[:i], e[-j:] = np.linspace(0, 1, i), np.linspace(1, 0, j)
    return son * e


def bruit(d):
    return hasard.standard_normal(int(SR * d))


class Piste:
    def __init__(self, duree):
        self.n = int(SR * duree)
        self.son = np.zeros((2, self.n))

    def pose(self, s, son, gain=1.0, cote=0.0):
        i = int(s * SR)
        if i < 0 or i >= self.n:
            return
        son = son[: self.n - i]
        a = (cote + 1) * np.pi / 4
        self.son[0, i : i + len(son)] += son * gain * np.cos(a)
        self.son[1, i : i + len(son)] += son * gain * np.sin(a)


# ——— Instruments
def corde(n, d=1.6, eclat=0.5):
    """Une corde pincée : un bruit qui tourne en rond et s'adoucit à chaque tour."""
    f = hz(n)
    periode = SR / f
    p = int(periode)
    depart = filtre(hasard.standard_normal(p), 0, 1500 + 7000 * eclat)
    m = int(SR * d)
    s = np.zeros(m)
    s[:p] = depart / np.max(np.abs(depart))
    # Par blocs d'une période : chaque tour est la moyenne de deux points du précédent.
    perte = 0.5 * 0.996
    for i in range(p, m, p - 1):
        k = min(p - 1, m - i)
        s[i : i + k] = perte * (s[i - p : i - p + k] + s[i - p + 1 : i - p + 1 + k])
    # Le nombre entier de points par tour désaccorde un peu : on relit la corde à la bonne vitesse.
    vrai = (p + 0.5) / periode
    s = np.interp(np.arange(m) * vrai, np.arange(m), s, right=0)
    return doux(s, 0.001, 0.05)


def nappe(notes, d, brillance=1400):
    t = temps(d)
    son = 0
    for n in notes:
        for desaccord in (-6, 0, 7):
            f = hz(n) * 2 ** (desaccord / 1200)
            son = son + sum(np.sin(2 * np.pi * f * k * t + k * n) / k**1.4 for k in range(1, 9))
    return doux(filtre(son / len(notes) / 4, 120, brillance), min(0.6, d / 3), min(0.8, d / 3))


def basse(n, d):
    t = temps(d)
    f = hz(n)
    return doux(np.tanh(1.5 * (np.sin(2 * np.pi * f * t) + 0.35 * np.sin(4 * np.pi * f * t) * np.exp(-t * 6))) * np.exp(-t * 1.6), 0.005, 0.04)


def caisse():
    t = temps(0.3)
    return doux(np.tanh(1.6 * np.sin(2 * np.pi * np.cumsum(44 + 110 * np.exp(-t * 36)) / SR) * np.exp(-t * 10)))


def clap():
    t = temps(0.22)
    e = sum(np.exp(-np.maximum(t - d, 0) * k) * (t >= d) for d, k in ((0, 200), (0.012, 200), (0.024, 26)))
    return doux(filtre(bruit(0.22), 900, 6500) * e * 0.5)


def shaker(fort=1.0):
    t = temps(0.07)
    return doux(filtre(bruit(0.07), 6500, 15000) * np.exp(-((t - 0.02) ** 2) / 0.0002) * fort, 0.004)


def cloche(n, d=1.2):
    t = temps(d)
    f = hz(n)
    return doux(np.sin(2 * np.pi * f * t) * np.exp(-t * 4) + 0.3 * np.sin(2 * np.pi * f * 2.76 * t) * np.exp(-t * 9))


# ——— Le morceau : ré, la, si mineur, sol.
ACCORDS = [([62, 66, 69, 74], 38), ([61, 64, 69, 73], 33), ([62, 66, 71, 74], 35), ([62, 67, 71, 74], 31)]
ARPEGE = [0, 2, 1, 3, 2, 1, 3, 2]
MELODIE = [[(0, 78), (0.75, 76), (1.5, 74), (2.5, 76)], [(0, 76), (1, 73), (1.75, 69), (3, 71)], [(0, 74), (0.75, 78), (1.5, 81), (2.5, 78)], [(0, 79), (1, 78), (2, 76), (3, 74)]]


def morceau(mesures, montee=True):
    """`mesures` mesures de deux secondes ; les instruments entrent l'un après l'autre si `montee`."""
    d = mesures * 2.0
    g, p = Piste(d + 2), Piste(d + 2)
    for m in range(mesures):
        notes, racine = ACCORDS[m % 4]
        s = m * 2.0
        rang = m if montee else m + 4
        fin = m == mesures - 1
        if fin:
            for i, n in enumerate(ACCORDS[0][0]):
                g.pose(s + i * 0.03, corde(n, 2.5, 0.6), 0.5, -0.3 + 0.2 * i)
            g.pose(s, basse(38, 1.8), 0.5)
            p.pose(s, caisse(), 0.8)
            continue
        g.pose(s, nappe([n - 12 for n in notes], 2.3), 0.5)
        for k in range(8):
            n = notes[ARPEGE[k]]
            g.pose(s + k * 0.25, corde(n, 1.1, 0.75 if k % 2 == 0 else 0.45), 0.42 if k % 2 == 0 else 0.3, -0.45 + 0.13 * (k % 4))
        if rang >= 2:
            for t0, dd in ((0, 0.42), (0.75, 0.2), (1.0, 0.42), (1.5, 0.22), (1.75, 0.2)):
                g.pose(s + t0, basse(racine + (12 if t0 == 1.75 else 0), dd), 0.5)
            for b in range(4):
                p.pose(s + b * 0.5, caisse(), 0.62)
            for k in range(16):
                p.pose(s + k * 0.125 + (0.012 if k % 2 else 0), shaker((1.0, 0.35, 0.65, 0.35)[k % 4]), 0.22, 0.3)
        if rang >= 4:
            for b in (1, 3):
                p.pose(s + b * 0.5, clap(), 0.42)
            for t0, n in MELODIE[m % 4]:
                g.pose(s + t0 * 0.5, cloche(n), 0.13, 0.35)
                g.pose(s + t0 * 0.5, corde(n + 12, 0.8, 0.3), 0.1, 0.35)
        if rang == 3:
            t = temps(1.0)
            p.pose(s + 1.0, doux(filtre(bruit(1.0), 2500, 12000) * (t / 1.0) ** 2, 0.1, 0.01), 0.14)
    # La nappe et la basse respirent sous la grosse caisse.
    creux = np.ones(g.n)
    v = 1 - 0.45 * np.exp(-temps(0.5) * 9)
    for m in range(2 if montee else 0, mesures - 1):
        for b in range(4):
            i = int((m * 2 + b * 0.5) * SR)
            creux[i : i + len(v)] = v
    return g.son * creux + p.son


def salle(mix, force=0.14):
    q = temps(1.3)
    n = mix.shape[1] + len(q)
    for c in (0, 1):
        s = filtre(hasard.standard_normal(len(q)) * np.exp(-q * 5), 250, 6500)
        s *= force / np.sqrt(np.sum(s**2))
        mix[c] += np.fft.irfft(np.fft.rfft(mix[c], n) * np.fft.rfft(s, n), n)[: mix.shape[1]]
    return mix


def ecrire(nom, mix, crete=0.86):
    mix = np.tanh(mix * crete / np.percentile(np.abs(mix), 99.7) * 0.9) * 0.92
    with wave.open(nom, "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes((mix.T * 32767).clip(-32767, 32767).astype("<i2").tobytes())


# ——— Bruitages du film
def clic():
    t = temps(0.03)
    return doux(filtre(bruit(0.03), 1800, 9000) * np.exp(-t * 260), 0.0005, 0.005)


def souffle(d, monte=True, bas=300, haut=6000):
    t = temps(d)
    b = bruit(d)
    couches = [filtre(b, bas * (haut / bas) ** (k / 5), bas * (haut / bas) ** ((k + 1.4) / 5)) for k in range(5)]
    place = t / d * 5 if monte else 5 - t / d * 5
    return doux(sum(c * np.exp(-(((place - k - 0.5) / 0.9) ** 2)) for k, c in enumerate(couches)) * np.sin(np.pi * t / d) ** 1.3, 0.01, 0.03)


def bulle(n):
    t = temps(0.13)
    return doux(np.sin(2 * np.pi * np.cumsum(hz(n) * (0.6 + 0.7 * np.minimum(t / 0.05, 1))) / SR) * np.exp(-t * 22))


def lame():
    """Deux lames qui se croisent."""
    s = np.concatenate([clic(), np.zeros(int(0.045 * SR)), clic() * 1.4])
    t = np.arange(len(s)) / SR
    return s + doux(np.sin(2 * np.pi * 5200 * t) * np.exp(-t * 60)) * 0.12


SONS = {"clic": lambda: (clic(), 0.8), "lame": lambda: (lame(), 1.0), "bulle": lambda: (bulle(76), 0.32), "bulle2": lambda: (bulle(81), 0.32), "touche": lambda: (clic(), 0.32), "souffle": lambda: (souffle(0.5), 0.5), "retour": lambda: (souffle(0.45, False), 0.5), "cloche": lambda: (cloche(86, 1.4), 0.3)}


def film(plan):
    d = plan["duree"]
    p = Piste(d)
    for s, nom in plan["sons"]:
        son, gain = SONS[nom]()
        p.pose(s, son, gain * 0.7)
    # Avant la musique, les vagues ; puis elles s'effacent.
    debut = plan["musique"]
    t = temps(debut + 0.6)
    for c in (0, 1):
        v = filtre(bruit(len(t) / SR), 120, 1400) * (0.55 + 0.45 * np.sin(2 * np.pi * t / 4.2 + c * 0.4 - 1.2)) * np.minimum(1, t / 0.8) * np.minimum(1, (t[-1] - t) / 0.7)
        p.son[c, : len(v)] += v * 0.16
    p.pose(0.35, nappe([38, 50, 57, 62], debut, 700), 0.42)
    mesures = int((d - debut) / 2)
    m = morceau(mesures, montee=False)
    i = int(debut * SR)
    k = min(m.shape[1], p.n - i)
    p.son[:, i : i + k] += m[:, :k] * 1.0
    mix = salle(p.son)
    mix[:, -int(0.4 * SR) :] *= np.linspace(1, 0, int(0.4 * SR))
    return mix


if sys.argv[1] == "musique":
    ecrire(sys.argv[2], salle(morceau(19)))
else:
    with open(sys.argv[3], encoding="utf-8") as f:
        ecrire(sys.argv[2], film(json.load(f)))

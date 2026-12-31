"""La musique et les bruitages du film, entièrement synthétisés : aucun échantillon, donc aucun droit à gérer.
120 battements par minute ; tous les repères sont en battements, les mêmes que dans film.js.
Usage : python3 musique.py sortie.wav"""
import sys
import wave

import numpy as np

SR = 48000
BATTEMENT = 0.5
TEMPS = 62
N = int(SR * BATTEMENT * TEMPS)
hasard = np.random.default_rng(7)
groove, dessus = np.zeros((2, N)), np.zeros((2, N))  # `groove` s'efface sous la grosse caisse, pas `dessus`


def hz(note):
    return 440.0 * 2 ** ((note - 69) / 12)


def temps(secondes):
    return np.arange(int(SR * secondes)) / SR


def pose(bus, b, son, gain=1.0, cote=0.0):
    i = int(b * BATTEMENT * SR)
    son = son[: max(0, N - i)]
    angle = (cote + 1) * np.pi / 4
    bus[0, i : i + len(son)] += son * gain * np.cos(angle)
    bus[1, i : i + len(son)] += son * gain * np.sin(angle)


def filtre(son, bas=0, haut=22000):
    f = np.fft.rfftfreq(len(son), 1 / SR)
    g = 1 / np.sqrt(1 + (f / haut) ** 6)
    if bas:
        g = g / np.sqrt(1 + (bas / np.maximum(f, 1)) ** 6)
    return np.fft.irfft(np.fft.rfft(son) * g, len(son))


def glisse(f):
    """Une sinusoïde dont la fréquence suit le tableau `f`."""
    return np.sin(2 * np.pi * np.cumsum(f) / SR)


def doux(son, a=0.002, r=0.01):
    e = np.ones(len(son))
    i, j = int(a * SR), int(r * SR)
    e[:i], e[-j:] = np.linspace(0, 1, i), np.linspace(1, 0, j)
    return son * e


def scie(f, t, n=24):
    return sum(np.sin(2 * np.pi * f * k * t + k) / k for k in range(1, n) if f * k < 16000) * 0.6


# ——— Instruments
def caisse(force=1.0):
    t = temps(0.34)
    corps = glisse(46 + 130 * np.exp(-t * 38)) * np.exp(-t * 9)
    return doux(np.tanh(1.8 * corps) + 0.25 * filtre(hasard.standard_normal(len(t)), 2500) * np.exp(-t * 300)) * force


def claquement():
    t = temps(0.24)
    e = sum(np.exp(-np.maximum(t - d, 0) * k) * (t >= d) for d, k in ((0, 180), (0.011, 180), (0.022, 24)))
    return doux(filtre(hasard.standard_normal(len(t)), 900, 7000) * e * 0.55)


def charley(long=False):
    t = temps(0.2 if long else 0.06)
    return doux(filtre(hasard.standard_normal(len(t)), 7500) * np.exp(-t * (18 if long else 75)))


def basse(note, duree):
    t = temps(duree)
    f = hz(note)
    ouverture = 0.25 + 0.75 * np.exp(-t * 11)
    son = np.sin(2 * np.pi * f * t) + sum(np.sin(2 * np.pi * f * k * t) / k * ouverture ** (k - 1) for k in range(2, 9))
    return doux(np.tanh(1.3 * son) * 0.7, 0.004, 0.03)


def accord(notes, duree, brillance=2600):
    t = temps(duree)
    son = sum(scie(hz(n) * 2 ** (d / 1200), t) for n in notes for d in (-7, 6)) / len(notes)
    return doux(filtre(son, 180, brillance) * np.exp(-t * 3.2), 0.004, 0.04)


def lame(note, duree=0.5):
    """Une lame de marimba : ronde, avec une attaque de bois."""
    t = temps(duree)
    f = hz(note)
    return doux(np.sin(2 * np.pi * f * t) * np.exp(-t * 8) + 0.35 * np.sin(2 * np.pi * f * 3.93 * t) * np.exp(-t * 28))


# ——— Bruitages
def boing(f=170, force=1.0):
    t = temps(0.42)
    return doux(glisse(f * (1 + 0.9 * np.exp(-t * 7)) * (1 + 0.16 * np.sin(2 * np.pi * 17 * t) * np.exp(-t * 5))) * np.exp(-t * 7)) * force


def souffle(duree, monte=True, bas=300, haut=5000):
    t = temps(duree)
    bruit = hasard.standard_normal(len(t))
    couches = [filtre(bruit, bas * (haut / bas) ** (k / 5), bas * (haut / bas) ** ((k + 1.4) / 5)) for k in range(5)]
    place = t / duree * 5 if monte else 5 - t / duree * 5
    son = sum(c * np.exp(-(((place - k - 0.5) / 0.9) ** 2)) for k, c in enumerate(couches))
    return doux(son * np.sin(np.pi * t / duree) ** 1.3, 0.01, 0.03)


def bulle(note, duree=0.12):
    t = temps(duree)
    return doux(glisse(hz(note) * (0.55 + 0.75 * np.minimum(t / 0.05, 1))) * np.exp(-t * 22))


def clic():
    t = temps(0.03)
    return doux(filtre(hasard.standard_normal(len(t)), 1800, 9000) * np.exp(-t * 260), 0.0005, 0.005)


def trompette(note, duree, chute=0.0):
    """Le « wah wah » de celle qui a connu mieux."""
    t = temps(duree)
    f = hz(note) * (1 + 0.012 * np.sin(2 * np.pi * 6 * t)) * 2 ** (-chute * (t / duree) ** 2 / 12)
    phase = 2 * np.pi * np.cumsum(f) / SR
    bouche = 0.35 + 0.65 * np.sin(np.pi * np.minimum(t / duree * 1.25, 1)) ** 2
    son = sum(np.sin(k * phase) * bouche ** (1 + k / 3) / k**0.7 for k in range(1, 12))
    return doux(son * 0.3, 0.02, 0.08)


# ——— 0 à 12 : la chute, le soupir, l'attente.
for b, f, g in ((1, 150, 1.0), (2, 185, 0.7), (3, 225, 0.5), (3.5, 270, 0.3)):
    pose(dessus, b, boing(f), 0.55 * g)
    pose(dessus, b, caisse(), 0.75 * g)
t = temps(0.46)
pose(dessus, 0.08, doux(glisse(1500 * np.exp(-t * 2.4)) * np.linspace(0.2, 1, len(t))), 0.1)
for b, note in ((1, 60), (2, 64), (3, 67)):
    pose(dessus, b, lame(note) + 0.6 * lame(note + 12), 0.3)
for b, note, duree, chute in ((4, 63, 0.24, 0), (4.5, 62, 0.24, 0), (5, 61, 0.62, 2.5)):
    pose(dessus, b, trompette(note, duree, chute), 0.95)
pose(dessus, 6.0, souffle(0.85, False), 0.9)
for i, b in enumerate(np.concatenate([np.arange(8, 10, 0.5), np.arange(10, 11, 0.25), np.arange(11, 11.75, 0.125)])):
    pose(dessus, b, claquement(), 0.1 + 0.016 * i, 0.3 * (-1) ** i)
    pose(dessus, b, lame(55 + i // 2, 0.2), 0.12 + 0.01 * i)
t = temps(1.9)
pose(dessus, 8, doux(glisse(110 * 2 ** (2 * (t / 1.9) ** 2)) * (t / 1.9) ** 2, 0.1, 0.01), 0.22)
pose(dessus, 8.2, souffle(1.75, True, 400, 9000), 0.42)
pose(dessus, 11.85, clic(), 1.0)

# ——— Le morceau : quatre accords qui tournent, la basse qui sautille.
ACCORDS = [([57, 60, 64, 67, 71], 33), ([57, 60, 62, 66, 69], 38), ([55, 59, 62, 66, 69], 31), ([55, 59, 60, 64, 67], 36)]
LIGNE = [(0, 0, 0.3), (0.75, 0, 0.12), (1.5, 12, 0.14), (2, 0, 0.22), (2.75, 7, 0.12), (3.25, 10, 0.12), (3.5, 12, 0.18)]
MELODIE = [(0, 76), (0.5, 79), (0.75, 76), (1.5, 74), (2, 76), (2.75, 72), (3.5, 74)]


def mesure(b, i, sombre=False, melodie=False, longueur=4):
    notes, racine = ACCORDS[i % 4]
    if sombre:
        notes, racine = [n - 12 for n in ACCORDS[0][0]], (33, 33, 31, 29)[i % 4]
    for d in np.arange(0, longueur):
        pose(dessus, b + d, caisse(), 0.7)
        pose(dessus, b + d + 0.5, charley(True), 0.2, 0.15)
        if d % 2:
            pose(dessus, b + d, claquement(), 0.62)
    for k in range(int(longueur * 4)):
        pose(dessus, b + k / 4 + (0.03 if k % 2 else 0), charley(), 0.1 if k % 4 else 0.05, -0.25)
    for d, inter, duree in LIGNE:
        if d < longueur:
            pose(groove, b + d, basse(racine + inter, duree), 0.5)
    for d, duree in ((0.5, 0.16), (1.25, 0.12), (1.75, 0.3), (2.5, 0.16), (3.25, 0.12), (3.5, 0.24)):
        if d < longueur:
            son = accord(notes, duree + 0.1, 1100 if sombre else 3000)
            pose(groove, b + d, son, 0.36, -0.35)
            pose(groove, b + d + 0.02, son, 0.3, 0.45)
    if melodie:
        for d, note in MELODIE:
            if d < longueur:
                pose(groove, b + d, lame(note + (0, 2, -1, 0)[i % 4], 0.45), 0.2, 0.2)


def impact(b, force=1.0):
    t = temps(1.4)
    pose(dessus, b, doux(filtre(hasard.standard_normal(len(t)), 3500, 14000) * np.exp(-t * 3.4)), 0.24 * force, 0.1)
    pose(dessus, b, doux(glisse(38 + 60 * np.exp(-t * 9)) * np.exp(-t * 4)), 0.55 * force)


for i, b in enumerate(range(12, 36, 4)):
    mesure(b, i, melodie=b >= 20)
for i, b in enumerate((44, 48)):
    mesure(b, i, melodie=False)
mesure(40, 0, sombre=True)
for i, b in enumerate((54, 58)):
    mesure(b, 2 + i, melodie=True, longueur=4 if b == 54 else 2)
for b, force in ((12, 1), (14, 0.6), (18, 0.7), (24, 0.8), (32, 0.8), (40, 1), (44, 0.9), (54, 1), (60, 1)):
    impact(b, force)

# ——— Les bruitages du film, chacun à sa place.
for b in (13.65, 14, 15, 16, 17):
    pose(dessus, b - 0.04, clic(), 0.8)
for i, b in enumerate((15, 16, 17)):
    pose(dessus, b, bulle(74 + 3 * i), 0.3)
pose(dessus, 19.36, clic(), 1.0)
pose(dessus, 19.4, souffle(0.3, True, 700, 10000), 0.6)
pose(dessus, 17.75, souffle(0.6, True, 500, 9000), 0.6)
for i in range(4):
    pose(dessus, 18 + i * 0.12, souffle(0.3, False, 900, 9000), 0.4, (-0.7, 0.7, -0.6, 0.6)[i])
for i, b in enumerate((20, 21, 22, 23)):
    pose(dessus, b, boing(210 + 45 * i), 0.3)
    pose(dessus, b, bulle(72 + 3 * i), 0.35)
for i in range(11):
    pose(dessus, 24 + i / 11, clic(), 0.45, -0.3 + 0.06 * i)
pose(dessus, 24.6, boing(160), 0.45)
pose(dessus, 25.05, clic(), 0.8)
t = temps(0.42)
pose(dessus, 25.2, doux(glisse(260 + 620 * (t / 0.42) ** 0.6) * np.exp(-t * 3)), 0.16)
pose(dessus, 26.5, souffle(0.6), 0.3)
for b in (28.85, 29.85):
    pose(dessus, b, souffle(0.24, False, 500, 8000), 0.6)
for i, b in enumerate(np.arange(30, 34, 0.5)):
    pose(dessus, b, bulle((76, 79, 81, 84, 81, 86, 88, 91)[i]), 0.2, 0.6 * (-1) ** i)
pose(dessus, 32, boing(190), 0.35)
t = temps(0.75)
pose(dessus, 34.6, doux(glisse(1300 * np.exp(-t * 2.6)), 0.01, 0.1), 0.13)
# La pause : deux coups, une bulle, et l'interrupteur.
for b in (36, 37):
    pose(dessus, b, caisse(), 0.8)
    pose(dessus, b, accord([45, 52, 57], 0.35, 1500), 0.5)
for b in (37.5, 38.5, 39, 39.5):
    pose(dessus, b, claquement(), 0.18)
pose(dessus, 38, bulle(79), 0.5)
pose(dessus, 38.6, souffle(0.68, True, 400, 9000), 0.45)
pose(dessus, 39.9, clic(), 1.0)
for b in (41, 42, 43):
    pose(dessus, b - 0.1, souffle(0.22, False, 700, 9000), 0.5)
pose(dessus, 43, bulle(74), 0.4)
pose(dessus, 43.2, souffle(0.55, False, 120, 2500), 1.1)
for i, b in enumerate((46, 48, 50)):
    for k in range(5):
        pose(dessus, b - 0.3 + 0.06 * k, clic(), 0.4)
    pose(dessus, b, bulle(76 + 4 * i), 0.4)
    pose(dessus, b + 0.5, boing(200 + 40 * i), 0.26)
t = temps(0.68)
pose(dessus, 52, doux(glisse(240 + 700 * np.sin(np.pi * t / 0.9)), 0.01, 0.06), 0.13)
pose(dessus, 52, caisse(), 0.8)
pose(dessus, 53.4, boing(130), 0.7)
pose(dessus, 53.4, caisse(), 0.7)
for i in range(4):
    pose(dessus, 54.6 + 0.12 * i, bulle(72 + 4 * i), 0.3)
for i, note in enumerate((67, 71, 74, 76, 79, 83, 86, 88)):
    pose(dessus, 55.8 + 0.09 * i, lame(note), 0.24, -0.5 + i / 7)
pose(dessus, 57, boing(150), 0.35)
pose(dessus, 58, bulle(79), 0.45)
for note in (43, 55, 62, 67, 71, 74, 79):
    pose(dessus, 60, lame(note, 1.0) + 0.3 * lame(note + 12, 1.0), 0.24)
pose(dessus, 60, caisse(), 0.8)

# ——— Mélange : le groove respire sous la grosse caisse, puis on arrondit les crêtes.
respire = np.ones(N)
t = temps(BATTEMENT)
creux = 1 - 0.62 * np.exp(-t * 9)
for b in [*range(12, 36), *range(40, 52), *range(54, 60)]:
    i = int(b * BATTEMENT * SR)
    respire[i : i + len(creux)] = creux
mix = 1.55 * groove * respire + dessus
# Un peu d'air autour des sons.
queue = temps(0.9)
for c in (0, 1):
    salle = filtre(hasard.standard_normal(len(queue)) * np.exp(-queue * 7), 300, 6000)
    salle *= 0.13 / np.sqrt(np.sum(salle**2))
    n = N + len(salle)
    mix[c] += np.fft.irfft(np.fft.rfft(mix[c], n) * np.fft.rfft(salle, n), n)[:N]
mix = np.tanh(mix * 1.05) * 0.89
mix[:, -int(0.35 * SR) :] *= np.linspace(1, 0, int(0.35 * SR))
with wave.open(sys.argv[1], "wb") as w:
    w.setnchannels(2)
    w.setsampwidth(2)
    w.setframerate(SR)
    w.writeframes((mix.T * 32767).astype("<i2").tobytes())

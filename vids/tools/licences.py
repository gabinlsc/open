#!/usr/bin/env python3
"""Rassemble les licences de tout ce qui est livré avec Vids dans ui/public/licences.txt (fenêtre « À propos »).
À relancer quand une dépendance change : python3 tools/licences.py"""
import json, pathlib, subprocess

racine = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"],
    cwd=racine, check=True, capture_output=True, text=True).stdout)
paquets = {p["id"]: p for p in meta["packages"]}
noeuds = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Seulement ce qui finit dans le programme : ni les outils de construction, ni les tests.
a_voir = [i for i, p in paquets.items() if p["name"] == "openvids-app"]
vus = set()
while a_voir:
    i = a_voir.pop()
    if i in vus:
        continue
    vus.add(i)
    for d in noeuds[i]["deps"]:
        macro = any("proc-macro" in t["kind"] for t in paquets[d["pkg"]]["targets"])
        if not macro and any(k["kind"] is None for k in d["dep_kinds"]):
            a_voir.append(d["pkg"])

NOMS = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")
def textes(dossier):
    return [f.read_text(errors="replace").strip() for f in sorted(dossier.iterdir()) if f.is_file() and f.name.upper().startswith(NOMS)]

entrees = []
for i in vus:
    p = paquets[i]
    if p["name"].startswith(("openvids-", "openpics-")):
        continue
    ts = textes(pathlib.Path(p["manifest_path"]).parent)
    ou = "" if ts else f" ({p['repository']})"  # paquet publié sans son texte de licence : on dit où le trouver
    entrees.append((f"{p['name']} {p['version']}", (p["license"] or "voir le texte") + ou, ts))
for nom in ("react", "react-dom", "scheduler", "zustand", "@tauri-apps/api", "@tauri-apps/plugin-dialog"):
    d = racine / "ui/node_modules" / nom
    m = json.loads((d / "package.json").read_text())
    entrees.append((f"{nom} {m['version']}", m["license"], textes(d)))
# FFmpeg et ce qu'il contient, construits par ffmpeg/construire.sh, qui range leurs textes à côté.
for f in sorted((racine / "ffmpeg/licences").glob("*.txt")):
    nom, _, reste = f.read_text(errors="replace").partition("\n")
    licence, _, texte = reste.partition("\n")
    entrees.append((nom.strip(), licence.strip(), [texte.strip()]))
entrees.append(("whisper.cpp et ggml", "MIT", [(racine / "modeles/LICENCE-whisper.cpp.txt").read_text().strip()]))
entrees.append(("Whisper base, modèle de transcription", "MIT", [(racine / "modeles/LICENCE-Whisper.txt").read_text().strip()]))
entrees.append(("Silero VAD, détecteur de voix", "MIT", [(racine / "modeles/LICENCE-Silero.txt").read_text().strip()]))
entrees.append(("Onest, police de caractères", "OFL-1.1", [(racine / "ui/public/fonts/OFL-Onest.txt").read_text().strip()]))
entrees.sort(key=lambda e: e[0].lower())

# Un même texte sert à beaucoup de composants : on ne l'écrit qu'une fois.
groupes = {}
for nom, _, ts in entrees:
    for t in ts:
        groupes.setdefault(" ".join(t.split()), (t, []))[1].append(nom)
trait = "\n\n" + "=" * 78 + "\n"
sortie = "Composants livrés avec Vids (OpenVids)\n\n" + "\n".join(f"{n} : {l}" for n, l, _ in entrees)
sortie += "".join(f"{trait}{', '.join(noms)}\n\n{t}" for t, noms in groupes.values()) + "\n"
(racine / "ui/public/licences.txt").write_text(sortie)
print(f"{len(entrees)} composants, {len(groupes)} textes, {len(sortie) // 1024} Ko ; sans texte :", [n for n, _, t in entrees if not t])

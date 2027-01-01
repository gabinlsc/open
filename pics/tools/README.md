# Outils

Rien ici ne fait partie de l'application installée. Tout se sert **du vrai moteur**.

- `parcours/` : la vraie interface branchée sur le vrai moteur, dans un navigateur. `parcours.mjs` fait ce que ferait une personne (retoucher, détourer, écrire, exporter…) et contrôle le résultat. `captures.mjs` prend les images du site, `tournage.mjs` les écrans de la vidéo.
- `windows/` : `essai.ps1` installe OpenPics, s'en sert à la vraie souris, puis le désinstalle (machine jetable seulement). `defender.ps1` passe des fichiers à Microsoft Defender. `msix.ps1` fabrique le paquet du Microsoft Store et `certification.ps1` le passe aux contrôles de Microsoft (`docs/STORE.md`).
- `showcase/` : les photos de démonstration, toutes dessinées ici, donc sans droits à gérer. `make_art.py` dessine l'orange, `dessins.mjs` le lac et la tasse.
- `promo/` : la vidéo (1920×1080, 60 i/s, 31 s, en français et en anglais). `film.js` décrit chaque image en fonction de son numéro, `musique.py` synthétise la musique et les bruitages sur les mêmes battements, `render.mjs` tourne (ou rend quelques images choisies).

Les deux premiers tournent à chaque modification (`ci.yml`), et aucune version n'est publiée si Defender trouve quelque chose (`release.yml`).

## Lancer les parcours

```bash
cd ui && npm ci && npm run build && cd ..
cargo build -p openpics-app --example banc --no-default-features --features bench,onnx
npm install --no-save --prefix tools/parcours playwright && npx --prefix tools/parcours playwright install chromium
node tools/parcours/parcours.mjs            # tous, ou : parcours.mjs texte exporter
```

Sous Linux, il faut aussi `mesa-vulkan-drivers` et `libwebkit2gtk-4.1-dev`.

## Refaire captures et vidéo

`bash tools/build.sh <dossier de travail>`, avec en plus ffmpeg, la police Onest installée, et Pillow et NumPy pour Python.

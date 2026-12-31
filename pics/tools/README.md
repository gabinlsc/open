# Outils

Rien ici ne fait partie de l'application installée. Tout se sert **du vrai moteur**.

- `parcours/` : la vraie interface branchée sur le vrai moteur, dans un navigateur. `parcours.mjs` fait ce que ferait une personne (retoucher, détourer, écrire, exporter…) et contrôle le résultat. `captures.mjs` prend les images du site et de la vidéo.
- `windows/` : `essai.ps1` installe OpenPics, s'en sert à la vraie souris, puis le désinstalle (machine jetable seulement). `defender.ps1` passe des fichiers à Microsoft Defender.
- `showcase/` : rend les images de la vidéo (document seul). `make_art.py` dessine l'orange, une œuvre originale.
- `promo/` : la vidéo (1920×1080, 30 i/s, 48 s). `timeline.js` est déterministe, `render.mjs` capture image par image, `audio.py` synthétise la bande-son.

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

`bash tools/build.sh <dossier de travail>`, avec en plus ffmpeg et la police Onest installée.

#!/usr/bin/env bash
# Régénère les captures et la vidéo. Usage : build.sh <dossier de travail>
set -euo pipefail
W="$(mkdir -p "$1" && cd "$1" && pwd)"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
(cd tools/showcase && python3 make_art.py >/dev/null)
fc-list | grep -i onest >/dev/null || echo "⚠ police Onest absente du système : le texte de l'affiche de démonstration sera rendu avec une autre police" >&2
cargo run -q -p openpics-showcase -- "$W/art"
(cd ui && npm run -s build)
cargo build -q -p openpics-app --example banc --no-default-features --features bench,onnx
node tools/parcours/captures.mjs "$W/captures"
mkdir -p tools/promo/assets/art tools/promo/assets/ui
cp "$W"/art/*.png tools/promo/assets/art/ && cp "$W"/captures/{editeur,expert-sombre}.png tools/promo/assets/ui/
cp ../site/assets/brand/pics-icone-blanc.svg ../site/assets/brand/mur.svg ../site/assets/brand/studioglsc-logo-blanc.svg tools/promo/assets/
mkdir -p tools/promo/assets/fonts && cp ../site/assets/fonts/*.woff2 tools/promo/assets/fonts/
rm -rf "$W/frames" && mkdir -p "$W/frames"
(cd tools/promo
 for k in 0 1 2 3; do node render.mjs "$W/frames" "$k" 1439 4 & done; wait
 python3 audio.py "$W/raw.wav")
ffmpeg -y -loglevel error -i "$W/raw.wav" -af "aecho=0.8:0.6:60|120:0.25|0.15,loudnorm=I=-18:TP=-2:LRA=7" "$W/audio.wav"
ffmpeg -y -loglevel error -framerate 30 -i "$W/frames/f%05d.png" -i "$W/audio.wav" -c:v libx264 -preset slow -crf 18 -pix_fmt yuv420p -movflags +faststart -c:a aac -b:a 192k -shortest "$W/openpics-promo.mp4"
echo "vidéo : $W/openpics-promo.mp4"

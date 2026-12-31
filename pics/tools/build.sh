#!/usr/bin/env bash
# Régénère les captures et la vidéo. Usage : build.sh <dossier de travail>
set -euo pipefail
W="$(mkdir -p "$1" && cd "$1" && pwd)"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
(cd tools/showcase && python3 make_art.py >/dev/null && node dessins.mjs)
fc-list | grep -i onest >/dev/null || echo "⚠ police Onest absente du système : le texte de l'affiche de démonstration sera rendu avec une autre police" >&2
(cd ui && npm run -s build)
cargo build -q -p openpics-app --example banc --no-default-features --features bench,onnx
node tools/parcours/captures.mjs "$W/captures"
A=tools/promo/assets
mkdir -p "$A/ecrans" "$A/fonts"
node tools/parcours/tournage.mjs "$A/ecrans"
cp ../site/assets/fonts/*.woff2 "$A/fonts/"
rm -rf "$W/images" && mkdir -p "$W/images"
(cd tools/promo
 for k in 0 1 2 3; do node render.mjs "$W/images" "$k" 4 & done; wait
 python3 musique.py "$W/musique.wav")
ffmpeg -nostdin -y -loglevel error -framerate 60 -i "$W/images/f%05d.jpg" -i "$W/musique.wav" -af "loudnorm=I=-15:TP=-1.5:LRA=8" -ar 48000 \
  -c:v libx264 -preset slow -crf 23 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -vf "scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int" \
  -movflags +faststart -c:a aac -b:a 192k -shortest "$W/openpics-promo.mp4"
echo "vidéo : $W/openpics-promo.mp4"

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
A=tools/promo/assets
mkdir -p "$A/fonts"
cp ../site/assets/fonts/*.woff2 "$A/fonts/"
python3 tools/promo/musique.py "$W/musique.wav"
# Le français, puis l'anglais (fichiers en « -en »).
for L in fr en; do
  X=""; [[ $L == en ]] && X="-en"
  node tools/parcours/captures.mjs "$W/captures$X" $L
  node tools/parcours/tournage.mjs "$A/ecrans$X" $L
  rm -rf "$W/images" && mkdir -p "$W/images"
  (cd tools/promo; for k in 0 1 2 3; do LANGUE=$L node render.mjs "$W/images" "$k" 4 & done; wait)
  ffmpeg -nostdin -y -loglevel error -framerate 60 -i "$W/images/f%05d.jpg" -i "$W/musique.wav" -af "loudnorm=I=-15:TP=-1.5:LRA=8" -ar 48000 \
    -c:v libx264 -preset slow -crf 23 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -vf "scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int" \
    -movflags +faststart -c:a aac -b:a 192k -shortest "$W/openpics-promo$X.mp4"
  echo "vidéo : $W/openpics-promo$X.mp4"
done

#!/usr/bin/env bash
# Les modèles de transcription livrés avec OpenVids, préparés par le projet whisper.cpp et tous deux sous licence MIT :
# Silero, qui repère où l'on parle, et Whisper « base » d'OpenAI, réduit à 5 bits, qui écrit ce qui est dit. Ils sont pris à la
# fabrication, à une version figée, et refusés si leur empreinte change. L'appli, elle, ne se connecte jamais.
set -euo pipefail
cd "$(dirname "$0")"

prendre() { # nom, dépôt, version, empreinte
  bon() { [ -f "$1" ] && echo "$2  $1" | sha256sum -c --status; }
  bon "$1" "$4" && return
  curl -fsSL --retry 4 -o "$1.tmp" "https://huggingface.co/$2/resolve/$3/$1"
  bon "$1.tmp" "$4" || { echo "Empreinte inattendue : $1" >&2; rm -f "$1.tmp"; exit 1; }
  mv "$1.tmp" "$1"
}

prendre ggml-base-q5_1.bin ggerganov/whisper.cpp 5359861c739e955e79d9a303bcbc70fb988958b1 \
  422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898
prendre ggml-silero-v6.2.0.bin ggml-org/whisper-vad 9ffd54a1e1ee413ddf265af9913beaf518d1639b \
  2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987

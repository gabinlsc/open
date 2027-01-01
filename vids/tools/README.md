# Outils

Rien ici ne fait partie de l'application installée. Tout se sert **du vrai moteur**.

- `parcours/` : la vraie interface branchée sur le vrai moteur, dans un navigateur. `parcours.mjs` fait ce que ferait une personne (couper, étalonner, exporter…), puis relit le fichier exporté.
- `medias.sh` : fabrique les vidéos, images et sons d'essai, donc sans droits à gérer. Rien n'est gardé dans git.
- `parcours/singe.mjs` : des gestes au hasard, pour trouver ce que personne n'a pensé à essayer. `node tools/parcours/singe.mjs 31 expert 60` : graine, mode, secondes.
- `showcase/`, `parcours/captures.mjs` : les vidéos de démonstration, dessinées par du code, et les captures du site.
- `promo/`, `parcours/tournage.mjs` : la musique et le film de présentation.
- `licences.py` : rassemble les licences des dépendances pour la fenêtre « À propos ».
- `windows/` : installe OpenVids, s'en sert, puis le désinstalle (machine jetable seulement), et passe les fichiers à Microsoft Defender.

## Lancer les parcours

```bash
bash ffmpeg/construire.sh linux             # une fois, une vingtaine de minutes
export LD_LIBRARY_PATH=$PWD/ffmpeg/sortie/lib
cd ui && npm ci && npm run build && cd ..
cargo build -p openvids-app --example banc --no-default-features --features bench
npm install --no-save --prefix tools/parcours playwright && npx --prefix tools/parcours playwright install chromium
node tools/parcours/parcours.mjs            # tous, ou : parcours.mjs premier couleurs
```

Sous Linux, il faut aussi `ffmpeg` (pour fabriquer et relire les médias), `mesa-vulkan-drivers` et `libwebkit2gtk-4.1-dev`.

## Captures et film

Rien n'est tourné ni téléchargé : les paysages sont calculés, la musique est synthétisée. Tout va dans un dossier hors de git.

```bash
D=/un/dossier
node tools/showcase/rushs.mjs $D/videos                          # cinq paysages, une dizaine de minutes
python3 tools/promo/musique.py musique $D/videos/Musique.wav      # demande numpy
node tools/parcours/captures.mjs $D/videos $D/captures            # ajouter `en` pour l'anglais
node tools/parcours/tournage.mjs $D/videos $D/plans               # la vraie interface, image par image
node tools/promo/render.mjs $D/plans $D/openvids-promo.mp4
```

Les captures du site sont en WebP (`site/vids/captures/`, `site/en/vids/captures/`), le film dans `site/assets/video/`.

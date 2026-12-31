# Outils

Rien ici ne fait partie de l'application installée. Tout se sert **du vrai moteur**.

- `parcours/` : la vraie interface branchée sur le vrai moteur, dans un navigateur. `parcours.mjs` fait ce que ferait une personne (couper, étalonner, exporter…), puis relit le fichier exporté.
- `medias.sh` : fabrique les vidéos, images et sons d'essai, donc sans droits à gérer. Rien n'est gardé dans git.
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

# Publier une version de Vids

1. Mettre à jour la version (`vids/Cargo.toml`, `vids/crates/app/tauri.conf.json`, `vids/ui/package.json` et son `package-lock.json`), `vids/CHANGELOG.md` et `vids/docs/NOTES.md`, qui devient le texte de la page GitHub.
2. Sur GitHub : Actions, « Publication de Vids », « Run workflow », sur `main`. L'étiquette `vids-vX.Y.Z` est créée à la fin. En ligne de commande : `gh workflow run release-vids.yml --ref main`.
3. Le workflow refait tous les essais, puis publie les fichiers mêmes qui les ont passés, avec `SHA256SUMS.txt` et `releases.json`. Rien n'est publié si Microsoft Defender trouve quelque chose.
4. Sur le serveur : `deploy/install.sh --release` (voir `deploy/README.md`). La page `/vids/` propose alors le téléchargement toute seule ; avant, elle annonce « bientôt ».

**Vids n'est jamais « la dernière version » du dépôt** (`--latest=false`) : ce titre reste à Pics, dont les anciens liens de téléchargement en dépendent. Ne pas le changer à la main sur GitHub.

Les binaires ne sont pas signés : Windows affiche un avertissement. Si un antivirus signale Vids, suivre la même marche que pour Pics (`pics/docs/RELEASE.md`).

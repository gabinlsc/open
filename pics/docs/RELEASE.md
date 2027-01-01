# Publier une version

1. Mettre à jour la version (`pics/Cargo.toml`, `pics/crates/app/tauri.conf.json`, `pics/ui/package.json` et son `package-lock.json`).
2. Sur GitHub : Actions, « Publication », « Run workflow », sur `main`. L'étiquette `vX.Y.Z` est créée à la fin. Pousser l'étiquette à la main marche aussi : `git tag vX.Y.Z && git push origin vX.Y.Z`.
3. Le workflow `release.yml` construit les installeurs NSIS et MSI et la version portable sur Windows, calcule les SHA-256, passe tout à Microsoft Defender (rien n'est publié s'il trouve quelque chose), et crée une release GitHub avec les fichiers, `SHA256SUMS.txt` et `releases.json`.
4. Mettre en ligne sur le serveur : `deploy/install.sh --release` (voir `deploy/README.md`) télécharge la version, vérifie les empreintes et met à jour la page.

**État honnête** : les binaires ne sont pas signés tant qu'un certificat n'est pas branché (voir l'étape « Signature » de `ci.yml`) : Windows SmartScreen affichera un avertissement.

L'icône et les visuels des installeurs (`pics/crates/app/icons/`, `pics/crates/app/installer/`) sont générés par `branding/generer.py`.

## Si un antivirus signale Pics
Les noms en `!ml` (« Wacatac.H!ml ») sont des soupçons automatiques, fréquents sur les programmes récents et non signés. À faire :
1. Vérifier que l'empreinte du fichier est celle de `SHA256SUMS.txt`.
2. L'envoyer à Microsoft comme faux positif : https://www.microsoft.com/en-us/wdsi/filesubmission (« Software developer », « Incorrectly detected »).
3. À terme, signer : c'est la seule solution durable. SignPath Foundation a refusé Pics fin décembre 2026, faute de notoriété (`docs/SIGNATURE.md`). Le Microsoft Store signe gratuitement ce qu'il distribue (`docs/STORE.md`).

# Déployer open.glsc.fr

Tout se lance **sur le serveur** (Linux, nginx, accès root) ; le site est un dossier de fichiers statiques.

```bash
# Première installation : site + config nginx (HTTP) + dernière version publiée
curl -fsSL https://raw.githubusercontent.com/gabinlsc/open/main/deploy/install.sh | sudo bash -s -- --nginx --release

# Mise à jour (même commande, sans --nginx)
curl -fsSL https://raw.githubusercontent.com/gabinlsc/open/main/deploy/install.sh | sudo bash -s -- --release
```

Avant `--nginx` : le DNS de `open.glsc.fr` doit pointer vers le serveur. `--nginx` installe une config HTTP ; ensuite `sudo certbot --nginx -d open.glsc.fr` obtient le certificat et ajoute le HTTPS (il modifie la config : le script ne la réécrira plus). Sur une config existante, `--nginx` ajoute seulement les pages « introuvable », si elles manquent.
Pour relire le script avant de l'exécuter : `curl -fsSL …/install.sh -o install.sh && less install.sh && sudo bash install.sh --release`.

Options : `--dir` (défaut `/var/www/open.glsc.fr`), `--ref` (branche ou étiquette), `--release`, `--nginx`, `--dry-run`.

`--release` lit le `releases.json` de la dernière version publiée de chaque module (étiquettes `vX.Y.Z` pour Pics, `vids-vX.Y.Z` pour Vids ; voir `release.yml` et `release-vids.yml`), télécharge chaque fichier listé et **refuse tout fichier dont le SHA-256 ne correspond pas**. Tant qu'aucune release n'existe, la page de téléchargement renvoie vers GitHub.
Les téléchargements déjà publiés (`pics/download/`, `pics/releases.json`, et les mêmes pour `vids/`) ne sont jamais supprimés par une mise à jour du site.

Les images, polices et vidéos sont gardées 30 jours par les navigateurs (voir `nginx.conf`). Quand un fichier de `site/assets/` change sans changer de nom, augmenter le `?v=` de ses liens dans les pages.

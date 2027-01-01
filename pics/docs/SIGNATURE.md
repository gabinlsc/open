# Signer Pics gratuitement

Un programme signé ne déclenche plus l'avertissement « éditeur inconnu », et bien moins de fausses alertes. [SignPath Foundation](https://signpath.org) signe gratuitement les logiciels libres. Rien n'est garanti : c'est eux qui acceptent ou non, et le certificat est à leur nom (« SignPath Foundation »), pas au nôtre.

Relu sur leur [page de conditions](https://signpath.org/terms.html) fin décembre 2026. À relire avant d'envoyer : une partie est encore marquée « brouillon ».

**Réponse du 31 décembre 2026 : refusé pour l'instant.** Le projet n'est pas en cause. Ils veulent des signes de notoriété : étoiles et contributeurs sur GitHub, articles, discussions, activité suivie. On peut redemander plus tard. En attendant, la voie gratuite est le Microsoft Store : `STORE.md`.

## Où on en est

| Ce qu'ils demandent | Pics |
| --- | --- |
| Licence libre reconnue, sans version payante | Oui, GPL-3.0-only |
| Rien de propriétaire dedans | Oui, vérifié à chaque modification (`deny.toml`), modèle de détourage compris (Apache-2.0) |
| Construit automatiquement à partir du code public | Oui, `release.yml` |
| Se désinstalle proprement | Oui, essayé à chaque modification sur Windows |
| Pas de données envoyées | Oui, Pics ne se connecte à rien |
| Déjà publié sous la forme à signer | **Après la publication de la 0.3.0** |
| Fonctions décrites sur la page de téléchargement | Oui, open.glsc.fr |
| Double authentification sur GitHub | **À vérifier par le propriétaire du dépôt** |
| Page « Code signing policy » sur le site | **À publier une fois acceptés** (texte ci-dessous) |

## Dans l'ordre
1. Publier la 0.3.0.
2. Activer la double authentification sur GitHub : *Settings → Password and authentication*.
3. Remplir la demande : https://signpath.org/apply.html
4. Une fois acceptés : publier la page de politique, puis brancher la signature dans `release.yml`, entre la construction et le contrôle Defender. Chaque version devra être approuvée à la main sur leur site.

## Textes prêts à coller
Projet : **OpenPics** · Dépôt : https://github.com/gabinlsc/open · Téléchargement : https://open.glsc.fr · Licence : GPL-3.0-only

> OpenPics is a free, open source image editor for Windows, written in Rust. It covers photo retouching, one-click background removal, layers, masks, text and shapes. Everything runs locally: no account, no telemetry, no network access. Installers (NSIS, MSI) and a portable version are built from source by GitHub Actions, then installed, tested, uninstalled and scanned with Microsoft Defender on every change.

> Unsigned builds are sometimes flagged by machine-learning heuristics (Wacatac.H!ml) and always trigger SmartScreen. Signing would let non-technical users install the software with confidence.

Page de politique, à publier **seulement après leur accord** :

> **Code signing policy**
> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).
> Committers, reviewers and approvers: [gabinlsc](https://github.com/gabinlsc).
> Privacy: this program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

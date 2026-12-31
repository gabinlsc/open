<picture><source media="(prefers-color-scheme: dark)" srcset="site/assets/brand/open-logo-fond-sombre.svg"><img src="site/assets/brand/open-logo.svg" alt="Open" height="64"></picture>

[English version](README.en.md)

La suite créative libre et gratuite. Pas de compte, pas de télémétrie : tout reste sur votre ordinateur. Chaque module s'installe seul.

**[Télécharger sur open.glsc.fr](https://open.glsc.fr)**

![Pics, l'éditeur d'images d'Open](site/pics/captures/editeur.webp)

## Les modules

| | Module | Pour quoi faire | Système |
|---|---|---|---|
| <img src="site/assets/brand/pics-icone.svg" alt="" width="40"> | [**Pics**](pics/) (OpenPics) | Retoucher, détourer et composer des images | Windows 10 et 11 |
| <img src="site/assets/brand/vids-icone.svg" alt="" width="40"> | [**Vids**](vids/) (OpenVids) | Monter des vidéos | Windows 10 et 11, bientôt |

## Le dépôt

- [`pics/`](pics/) : le code de Pics (Rust, Tauri, React)
- [`vids/`](vids/) : le code de Vids (Rust, Tauri, React, FFmpeg)
- [`site/`](site/) : les pages de open.glsc.fr, en fichiers statiques
- [`branding/`](branding/) : l'identité, ses règles et le script qui génère logos et icônes
- [`deploy/`](deploy/) : la mise en ligne

La page de téléchargement lit un fichier `releases.json` placé à côté des binaires (format dans [`pics/docs/PHASE1.md`](pics/docs/PHASE1.md)). S'il manque, elle renvoie vers les versions publiées sur GitHub.

Licence GPL-3.0. Un projet de [StudioGLSC](https://studio.glsc.fr).

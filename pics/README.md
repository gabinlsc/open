<picture><source media="(prefers-color-scheme: dark)" srcset="../site/assets/brand/pics-logo-fond-sombre.svg"><img src="../site/assets/brand/pics-logo.svg" alt="OpenPics" height="56"></picture>

[English version](README.en.md)

Éditeur d'images libre (GPL-3.0-only), 100 % local : pas de compte, pas de télémétrie. Windows 10/11 x64.

![Pics, l'éditeur d'images d'Open](../site/pics/captures/editeur.webp)

## Ce qu'il fait
On dépose une photo, et cinq espaces suffisent : **Retoucher** (lumière, couleurs, ambiances, effets, recadrage), **Détourer** (enlever le fond en un clic, corriger au pinceau, poser un nouveau fond), **Peindre**, **Texte et formes**, **Exporter** (pour le web, pour imprimer, fond transparent, avec le poids du fichier).

Le bouton **Expert** montre le reste, et Pics s'en souvient :
- **Calques** : groupes, réglages, texte, formes, masques, 27 modes de fusion, ombre et lueur, historique illimité, onglets, repères, règles, grille, aimantation.
- **Sélections et pinceaux** : rectangle, ellipse, lasso, baguette magique, dégradé, pot de peinture, tampon, correcteurs, pièce, doigt, éponge, fluidité.
- **Réglages** non destructifs : 15 types, dont courbes, niveaux, LUT 3D `.cube`, correspondance de couleurs. **22 filtres**, avec aperçu en direct.
- **Texte et vectoriel** : paragraphe, texte sur tracé, plume, points et poignées, opérations booléennes, SVG (import en image, export vectoriel).
- **Productivité** : palette Ctrl+K, scripts (Rhai), enregistreur d'actions, traitement par lot, export en plusieurs tailles, plans de travail, comparaison avec l'original, récupération après un plantage.

Interface en français et en anglais, claire ou sombre. **Formats** : PNG, JPEG, WebP, TIFF, BMP, GIF, HEIC (photos d'iPhone, en lecture), et `.ocv`, le format de Pics (calques, masques, texte et formes modifiables).

Le détourage est fait sur votre ordinateur par un petit réseau de neurones fourni avec Pics (U²-Net p, licence Apache-2.0, `crates/ai/models/`). Un modèle ONNX plus gros peut être ajouté : `docs/MODELS.md`.

## Limites connues
- Binaires non signés : Windows affiche un avertissement, et Smart App Control les bloque.
- Plans de travail = zones d'export d'un même document (calques partagés).
- Pas de modèles génératifs (remplissage, agrandissement, colorisation).
- Cheveux et poils fins : le détourage demande souvent un coup de pinceau.
- Pas de RAW ni de PSD. Le HEIC se lit mais ne s'écrit pas : l'export se fait en JPEG, PNG ou WebP.
- On travaille en sRVB : les couleurs des photos Display P3 ou Adobe RGB sont converties à l'ouverture, et les plus vives sont ramenées à ce que le sRVB sait montrer. Un JPEG Adobe RGB sans profil joint n'est pas reconnu, et un JPEG CMJN est converti sans tenir compte de son profil.

## Construire
```bash
# Cœur, opérations, E/S, rendu, IA (Linux/macOS/Windows)
cargo test --workspace --exclude openpics-app
# Logique d'application sans la coque Tauri
cargo test -p openpics-app --no-default-features
# Application (Windows, WebView2) : voir docs/RELEASE.md
cd ui && npm ci && npm run build && cd ../crates/app && ../../ui/node_modules/.bin/tauri build
# Parcours complets (vraie interface, vrai moteur) : voir tools/README.md
node tools/parcours/parcours.mjs
```
Documentation : `docs/ARCHITECTURE.md`, une page par phase (`docs/PHASE*.md`), `docs/MODELS.md` (modèles ONNX), `docs/RELEASE.md` (publication), `tools/README.md` (essais, captures et vidéo).

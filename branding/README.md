# L'identité d'Open : les quarts

Le O est fait de quatre quarts d'anneau. On les tourne, et le O devient un module.

<img src="../site/assets/brand/open-icone.svg" alt="Open" width="96"> <img src="../site/assets/brand/pics-icone.svg" alt="Pics" width="96"> <img src="../site/assets/brand/vids-icone.svg" alt="Vids" width="96">

## Couleurs

| Nom | Code | Usage |
|---|---|---|
| Prune | `#5E2370` | La couleur d'Open. Fonds, boutons, logo |
| Nuit | `#3B1248` | Fonds foncés, survol |
| Lilas | `#D3A6E3` | Mur de carreaux, texte d'accent sur fond foncé |
| Pâle | `#F1E4F6` | Fonds clairs |
| Soleil | `#FFC93C` | Le bouton principal sur fond prune, le quart en couleur, l'outil actif |
| Rose | `#FF8FA3` | Mur de carreaux seulement |
| Encre | `#220A2B` | Texte |

Le bleu `#2447D6` est à StudioGLSC. Le bleu marine `#16213F` et la brique `#C4553B` sont à GLSC.fr. On ne les utilise pas ici.

## Police

Onest (licence OFL). Titres en 800, interlettrage de -0,045 em, interligne proche de 1. Texte courant en 400.

## Règles

- Le logo garde de l'air autour de lui : au moins la moitié de la hauteur du carré.
- Sur fond prune, on prend la version à carré blanc (`*-icone-blanc.svg`).
- Aplats de couleur : pas de dégradé, pas d'ombre, pas de contour noir.
- Dans un module, les barres sont prune et l'outil actif est un quart jaune. Tout ce qui touche à l'image reste gris neutre.

## Ajouter un module

1. Dans `generer.py`, ajouter une ligne à `MODULES` : le coin de chacun des quatre quarts, et le numéro de celui qui passe en jaune. Il en faut toujours un seul en jaune.
2. Lancer `python3 branding/generer.py` (`pip install fonttools brotli resvg_py pillow`).
3. Vérifier que l'icône se distingue des autres en 16 px.

Les logos sortent dans `site/assets/brand/`. L'icône et les visuels d'installeur de chaque module sortent dans son dossier (`pics/`, `vids/`).

Sur le site, ajouter aussi le module au menu « Solutions » en haut de chaque page, dans les deux langues, et à l'accueil.

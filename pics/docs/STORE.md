# Pics sur le Microsoft Store

Microsoft y signe l'application gratuitement : ceux qui l'installent depuis le Store n'ont pas l'avertissement de Windows. Les fichiers du site, eux, le gardent.

## Une seule fois, par le propriétaire du projet

1. **Ouvrir un compte développeur** sur https://storedeveloper.microsoft.com (gratuit). Microsoft réserve le compte *Individual* à ceux qui publient hors de leur activité professionnelle. Pics est publié par StudioGLSC : c'est donc le compte *Company* qui correspond. Il demande un document officiel de l'entreprise (ou un numéro DUNS) et une adresse e-mail au nom de domaine de l'entreprise. Un compte ne peut pas passer de l'un à l'autre ensuite. Microsoft annonce 2 à 5 jours ouvrés de vérification.
2. **Réserver le nom** : dans Partner Center, *Apps and games*, *New product*, *MSIX or PWA app*, puis « OpenPics ».
3. **Relever l'identité** : *Product management*, *Product identity*. Recopier les trois valeurs dans `crates/app/store/identite.json` : `Package/Identity/Name` dans `nom`, `Package/Identity/Publisher` dans `editeur`, `Package/Properties/PublisherDisplayName` dans `nomEditeur`. Elles ne sont pas secrètes. Tant que ce sont celles d'essai, le Store refuse le paquet.

## À chaque version

1. Lancer « Paquet du Microsoft Store » dans Actions. Le paquet est construit, installé, utilisé, désinstallé, et passé au kit de certification de Microsoft.
2. Télécharger « openpics-store », le décompresser, et envoyer le `.msix` dans *Packages*. Il n'est pas signé, c'est normal.
3. Première fois : remplir la fiche avec ce qui suit.

Le Store refuse un numéro qui commence par 0. Le paquet a donc une unité d'avance : 0.3.0 y devient 1.3.0, et 1.0.0 deviendra 2.0.0.

Au kit de certification, tout passe sauf un contrôle facultatif, « Blocked executables » : il cherche des noms comme « cmd » dans le programme et ne concerne que Windows en mode S. Le bilan reste « PASS ».

## Réponses au formulaire

| Champ | Réponse |
|---|---|
| Prix | Gratuit, tous les pays |
| Catégorie | Photo & video |
| Données personnelles collectées | Non |
| Règles de confidentialité | https://open.glsc.fr/en/pics/privacy/ (en français : https://open.glsc.fr/pics/confidentialite/) |
| Site | https://open.glsc.fr/en/pics/ |
| Aide | https://github.com/gabinlsc/open/issues |
| Classification par âge | Outil, aucun contenu, aucun échange entre utilisateurs, aucun achat |
| Appareils | Windows Desktop seulement |
| Licence (*Additional license terms*) | https://github.com/gabinlsc/open/blob/main/LICENSE |

**Pourquoi `runFullTrust` :**
> OpenPics is a classic Win32 desktop application (Rust, Tauri) packaged as MSIX. It needs runFullTrust to run as a regular desktop process: native window and GPU rendering, opening and saving the image files the user chooses. It never asks for administrator rights and makes no network connections of its own.

**Notes pour la certification :**
> No account or sign-in is needed. Drop any photo on the home screen to start. The "Expert" switch at the top right shows all tools. The app works offline. Background removal runs locally with a small neural network that ships with the app; it creates a mask and does not generate content. The source code is public: https://github.com/gabinlsc/open

## Fiche en français

**Description courte**
> Retouchez, détourez, composez. Un éditeur d'images gratuit et libre, sans compte, qui garde vos photos sur votre ordinateur.

**Description**
> Déposez une photo, cliquez, c'est fait.
>
> OpenPics est un éditeur d'images gratuit et libre. On s'y retrouve dès la première photo, et un mode Expert attend ceux qui en veulent plus.
>
> Retoucher : lumière, couleurs, ambiances et effets, à choisir directement sur votre photo.
> Détourer : un clic et le fond disparaît. Un coup de pinceau corrige les détails.
> Composer : du texte, des formes, un nouveau fond, d'autres images.
> Exporter : pour le web, pour l'impression ou en fond transparent, avec le poids du fichier affiché avant d'enregistrer.
>
> Le mode Expert montre tout : calques, masques, 27 modes de fusion, courbes, niveaux, 22 filtres, sélections, tracés vectoriels, traitement par lot, scripts et raccourcis.
>
> Pas de compte, pas d'abonnement, pas de publicité. Tout se passe sur votre ordinateur, même le détourage : vos images ne partent nulle part. Le code est public et sous licence GPL-3.0.
>
> Formats : PNG, JPEG, WebP, TIFF, BMP, GIF, SVG, et ouverture des photos d'iPhone (HEIC). Les fichiers RAW et PSD ne sont pas pris en charge.

**Points forts**
> Fond enlevé en un clic, sur votre ordinateur
> Retouche automatique, ambiances et effets
> Texte, formes et calques
> Mode Expert avec masques, courbes et 22 filtres
> Ouvre les photos d'iPhone (HEIC)
> Sans compte, sans publicité, sans abonnement
> En français et en anglais, clair ou sombre

**Mots-clés**
> éditeur photo · retouche photo · détourer · enlever le fond · calques · libre · affiche

**Quoi de neuf**
> Première version sur le Microsoft Store.

## Fiche en anglais

**Short description**
> Retouch, cut out, compose. A free, open source image editor with no account that keeps your photos on your computer.

**Description**
> Drop a photo, click, done.
>
> OpenPics is a free, open source image editor. You'll find your way around from the very first photo, and an Expert mode is there when you want more.
>
> Retouch: light, colors, looks and effects, previewed on your own photo.
> Cut out: one click and the background is gone. A brush stroke fixes the details.
> Compose: text, shapes, a new background, other images.
> Export: for the web, for print or with a transparent background, with the file size shown before you save.
>
> Expert mode shows everything: layers, masks, 27 blend modes, curves, levels, 22 filters, selections, vector paths, batch processing, scripts and shortcuts.
>
> No account, no subscription, no ads. Everything happens on your computer, even background removal: your images go nowhere. The code is public, under the GPL-3.0 license.
>
> Formats: PNG, JPEG, WebP, TIFF, BMP, GIF, SVG, and iPhone photos (HEIC, open only). RAW and PSD files are not supported.

**Product features**
> One-click background removal, on your computer
> Automatic retouching, looks and effects
> Text, shapes and layers
> Expert mode with masks, curves and 22 filters
> Opens iPhone photos (HEIC)
> No account, no ads, no subscription
> English and French, light or dark

**Keywords**
> photo editor · image editor · background remover · cut out · layers · open source · poster

**What's new**
> First version on the Microsoft Store.

## Images

- Captures : `node tools/parcours/captures.mjs <dossier> fr` et `… en` (1920×1080, le Store demande au moins 1366×768).
- Logos : `crates/app/store/fiche/`, faits par `branding/generer.py`, comme les icônes du paquet.

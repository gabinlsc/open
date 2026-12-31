# Avancement d'OpenVids

Tenu à jour à chaque étape. Si la session s'interrompt, tout repart d'ici.

## État

| Étape | État |
|---|---|
| Socle (FFmpeg, logo, CI) | fait ; essais Windows de GitHub à passer au vert |
| 1. Le cœur | fait |
| 2. Le montage pro | fait |
| 3. L'image | en cours |
| 4. Le son | codé en grande partie, à éprouver de bout en bout |
| 5. Le texte | titres codés ; sous-titres SRT/VTT et transcription à faire |
| 6. Le confort des pros | à faire (formats d'export déjà là) |
| Site, spot, README, 0.1.0 | à faire |

## Essayé

Tout passe par la vraie interface et le vrai moteur, puis le fichier exporté est relu. Un parcours par sujet, dans `tools/parcours/parcours.mjs`.

- **Étape 1** : `premier`, `synchro`, `coupes`, `expert`, `projet`, `abime`, `formats`, `export`, `lecture`, `langue`.
- **Étape 2** : `points` (trois et quatre points, insérer, écraser), `raccords` (propagation, compensation, coulissement, déplacement), `vitesses` (rampes, image figée, arrière), `cameras` (calage par le son), `coulisses` (copies légères, passages rendus).
- **Étape 3** : `cadre` (images clés, fond vert, masque animé, fusion), `couleurs` (ambiance, avant et après, copie, LUT, fondu), `vrais` (stabilisation, HDR HLG de téléphone).

## Pas essayé

Il n'y a ici ni Windows, ni carte graphique, ni haut-parleur.

- La lecture sur une vraie carte graphique, et sa fluidité en 4K.
- Le décodage D3D11VA, et les encodeurs NVENC, Quick Sync, AMF.
- L'écoute du son : il est mesuré, jamais entendu.
- De vrais fichiers de téléphone : ceux des essais sont fabriqués pour leur ressembler.

## Choix faits seul

- Logo : une avance rapide, la pointe en jaune (coin bas droit, à l'opposé de Pics).
- FFmpeg 8.1.4 compilé par nous, pas de version toute faite.
- Temps en entiers (1 s = 705 600 000), comme les « flicks ».
- Vids publie sous `vids-vX.Y.Z` ; Pics ne change pas.
- Mode Simple : les fichiers déposés se posent à la suite. Mode Expert : ils vont dans le panneau Projet.
- Copies légères éteintes par défaut : elles prennent de la place sur le disque, et une vidéo de téléphone ordinaire n'en a pas besoin.
- Stabilisation : l'image est agrandie de 6 % et la correction ne dépasse jamais cette marge, donc aucun bord noir.
- « Avant et après » compare l'étalonnage seul, pas les autres effets.

## À suivre

- Transcription avec un modèle Whisper libre, téléchargé à la fabrication et jamais par l'appli.
- Musique qui s'éteint à la fin du film, même si on rallonge le montage.

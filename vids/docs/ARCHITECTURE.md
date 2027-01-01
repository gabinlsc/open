# OpenVids — Architecture

Même socle que Pics : Rust, Tauri 2, React, wgpu, GPL-3.0-only, image dans une fenêtre native posée sur l'interface. Ce document dit ce qui change pour la vidéo, et pourquoi.

## 1. Crates

| Crate | Rôle | Dépend de |
|---|---|---|
| `core` | Temps, projet, opérations de montage, annulation, images clés, plan d'une image et d'un bloc de son. Pur : ni fichier, ni carte graphique. | — |
| `media` | FFmpeg : analyser, décoder à l'image près, vignettes, formes d'onde, proxys, encoder. Images fixes par `openpics-io` (HEIC, profils de couleur, `.ocv`). | `core` |
| `sound` | Mélange à l'échantillon près, effets, mesure LUFS. Pur. | `core` |
| `gpu` | Assemblage d'une image avec wgpu : couleurs, effets, transitions, texte ; présentation et relecture. | `core` |
| `speech` | Transcription sur l'ordinateur : Silero repère les voix, Whisper écrit (whisper.cpp, MIT). Modèles pris à la fabrication par `modeles/telecharger.sh`, empreinte contrôlée. | `core` |
| `app` | Session, lecture, export, commandes, coque Tauri. | tout |

Pas d'`unwrap` ni de `panic` hors tests (`clippy` en `deny`). Les erreurs portent un message lisible, traduit dans l'interface.

## 2. Le temps

Un `Time` est un entier : 1 seconde = 705 600 000 unités. Ce nombre se divise exactement par toutes les cadences utiles (23,976 = 24000/1001, 29,97, 59,94, 25, 120…) et par toutes les fréquences de son (44,1 et 48 kHz…). L'image *n* tombe donc toujours juste, sans arrondi qui s'accumule, et une heure tient sans perte dans un nombre JavaScript. Aucun temps n'est stocké en nombre à virgule. Les vidéos à cadence variable gardent les dates de leurs images : on affiche celle qui couvre l'instant demandé.

## 3. Le projet

`Project → Media, Sequence → Track → Clip`, chaque niveau derrière un `Arc`. Une modification ne recopie que ce qu'elle touche ; **l'annulation garde simplement les anciens projets**, sans limite, pour quelques Ko par étape.

- Un clip vidéo et son audio sont deux clips *liés*. Une transition appartient au clip qui commence : elle suit quand on le déplace.
- Toute valeur réglable est un `Param` : une valeur, ou des images clés avec courbes. Les effets sont décrits dans un registre (nom, réglages, bornes) ; l'interface se construit à partir de lui.
- `.ovid` est du JSON lisible, versionné, écrit dans un fichier temporaire puis renommé. Les médias y sont notés par chemin absolu **et** relatif : un dossier déplacé se retrouve seul.
- Copie de récupération toutes les 20 s pendant le travail, proposée au redémarrage.

## 4. Un seul moteur

`core::plan(séquence, instant)` dit quoi dessiner ; `gpu` le dessine ; `sound` fait de même pour un bloc de son. **L'aperçu et l'export appellent les mêmes fonctions**, seule la destination change (fenêtre ou encodeur).

- **Lecture** : l'horloge est le nombre d'échantillons joués par la carte son. L'image affichée est celle de cet instant ; en retard, on saute des images, jamais du son. Sans carte son, une horloge monotone prend le relais.
- **Décodage** : un lecteur par média, un cache d'images borné en octets (un quart de la mémoire, 1,5 Go au plus), des images préparées à l'avance pendant la lecture. Tous les décodeurs puisent dans la même réserve d'images, et les fichiers ouverts depuis longtemps se ferment d'eux-mêmes. Le reste relit le disque : la durée du montage ne change rien à la mémoire occupée.
- **Affichage** : une fenêtre enfant native par moniteur, comme Pics. L'interface web ne reçoit que des vignettes, des formes d'onde et des mesures.
- **Couleurs** : on assemble dans le signal Rec.709, en 16 bits flottants. Une vidéo ordinaire ressort donc à l'identique, sans aller-retour. L'exposition et la balance calculent en linéaire ; le flou reste dans le signal, comme les monteurs en ont l'habitude. Le HDR (HLG, PQ) est ramené en Rec.709 à l'entrée, avec une épaule douce dans les hautes lumières.

- **Coulisses** : un seul fil prépare, un travail à la fois, ce qui rendra la suite fluide : copies légères des médias lourds, passages déjà rendus, analyse du mouvement pour la stabilisation. Les deux premiers s'effacent pendant la lecture. Un passage rendu est nommé par l'empreinte de tout ce qui le compose : dès qu'on y touche, il ne sert plus. L'export n'utilise jamais ni copie ni passage rendu.
- **Caméras** : l'écart entre deux prises se trouve en comparant l'enveloppe de leurs sons, puis le signal lui-même, à l'échantillon près.

## 5. Décision : FFmpeg, construit par nous

| | FFmpeg (retenu) | Media Foundation |
|---|---|---|
| Formats | MP4, MOV, MKV, WebM, tous les codecs courants | Dépend de la machine ; HEVC et AV1 à installer ; MKV partiel |
| Précision à l'image | Totale | Variable selon le décodeur |
| Matériel | D3D11VA, NVENC, Quick Sync, AMF, et Media Foundation | Oui |
| Mêmes essais sous Linux et Windows | Oui | Non |
| Poids | environ 15 Mo compressés | 0 |

FFmpeg est lié en DLL, posées à côté du programme. **Nous les compilons nous-mêmes** (`ffmpeg/construire.sh`) depuis les sources officielles, figées par SHA-256 ou par commit, avec mingw-w64 dans GitHub Actions : provenance vérifiable, un dixième du poids des versions toutes faites, et rien d'inutile. Le réseau, les périphériques et les programmes en sont retirés : Vids *ne peut pas* se connecter. Pas de `ffmpeg.exe` lancé en cachette, ce que les antivirus n'aiment pas.

- **Licence** : x264 et x265 rendent l'ensemble GPL, ce qui convient à un logiciel GPL-3.0. Les sources exactes sont dans le script.
- **Brevets.** H.264, H.265 et AAC sont des formats brevetés dans certains pays, y compris pour un logiciel libre. Vids est gratuit, publié depuis la France, où un programme n'est pas brevetable en tant que tel : c'est la position de VLC et de HandBrake, sur laquelle nous nous alignons. Les brevets du H.264 et de l'AAC-LC arrivent à leur terme ; ceux du H.265 sont récents et éclatés entre plusieurs groupes. Conséquences : H.264 par défaut ; H.265 encodé d'abord par la carte graphique, dont le fabricant a payé la licence ; AV1, VP9 et Opus, sans redevance, toujours proposés. **Vendre Vids, ou l'intégrer dans un produit vendu, demanderait un vrai avis juridique.** Ceci n'en est pas un.
- **Matériel** : le premier encodeur qui s'ouvre et encode une image d'essai est pris, sinon x264. Une panne en cours d'export relance l'export en logiciel.

## 6. Antivirus

Ce qui a réglé l'alerte de Pics 0.2.0 est repris : rien de téléchargé pendant l'installation (WebView2 embarqué), NSIS en `zlib`, aucun programme annexe, contrôle Microsoft Defender au réglage le plus sévère avec témoin EICAR, sur chaque DLL et chaque installeur. Rien n'est publié s'il trouve quelque chose.

## 7. Deux modules, un dépôt

Pics garde ses étiquettes `vX.Y.Z` et la « dernière version » de GitHub, dont dépendent les liens en ligne. Vids publie sous `vids-vX.Y.Z`, avec `--latest=false`. Chaque module a son `releases.json`. `deploy/install.sh` cherche la dernière version de chacun par son préfixe. Les essais d'un module ne tournent que si son dossier, ou ce qu'il partage, a changé.

## 8. Essais

Le banc de Pics est repris : la vraie interface, dans un navigateur, sur le vrai moteur sans fenêtre (lavapipe pour l'image, horloge simulée pour le son). Les parcours font ce que ferait une personne, puis **relisent le fichier exporté** : durée, nombre d'images, cadence, décalage entre le son et l'image, couleur de quelques pixels. Les médias d'essai sont fabriqués par `tools/medias.sh` et ne sont pas dans git, sauf deux phrases de 45 Ko lues par une voix de synthèse.

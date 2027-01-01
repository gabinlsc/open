<picture><source media="(prefers-color-scheme: dark)" srcset="../site/assets/brand/vids-logo-fond-sombre.svg"><img src="../site/assets/brand/vids-logo.svg" alt="OpenVids" height="56"></picture>

[English version](README.en.md)

Éditeur vidéo libre (GPL-3.0-only), 100 % local : pas de compte, pas de télémétrie, aucune connexion. Windows 10/11 x64.

![Vids, l'éditeur vidéo d'Open](../site/vids/captures/monter.webp)

## Ce qu'il fait
On dépose ses vidéos, elles se posent à la suite, et cinq espaces suffisent : **Monter** (couper, raccourcir, enchaîner), **Image** (ambiances, lumière, cadre, stabilisation, fond vert), **Son** (volume, musique qui s'efface quand on parle, voix off), **Texte** (titres animés, sous-titres écrits automatiquement), **Exporter** (YouTube, TikTok et Reels, Instagram carré, avec le poids du fichier).

L'interrupteur **Expert** montre le reste, sur le même projet, et Vids s'en souvient :
- **Montage** : moniteurs source et programme, insertion et écrasement, trois et quatre points, propagation, compensation, coulissement, déplacement dessous, J-K-L, marqueurs, séquences imbriquées, calques de réglage, vitesse variable, image figée, lecture inversée, multicaméra calé par le son, copies légères et passages rendus en arrière-plan.
- **Image** : tout s'anime par images clés avec courbes. Recadrage, modes de fusion, transitions, masques, fond vert, stabilisation, flou, netteté, grain, vignettage. Roues, courbes, teinte par teinte, LUT `.cube`, oscilloscope, vecteurscope, histogramme. Les vidéos HDR de téléphone sont converties.
- **Son** : mixeur, automation, égaliseur, compresseur, limiteur, réduction de bruit, mesure LUFS, normalisation.
- **Texte** : titres, formes, générique, sous-titres SRT et VTT, transcription sur l'ordinateur en 16 langues.
- **Confort** : raccourcis modifiables, palette Ctrl+K, espaces de travail, file d'export, détection des changements de plan et des silences, aller-retour avec OpenPics, échange en OpenTimelineIO, XML (Final Cut 7) et EDL.

**En entrée** : MP4, MOV, MKV, WebM, MTS, AVI, les sons et les images courants, y compris les vidéos de téléphone verticales ou à cadence variable et les films de caméscope entrelacés. **En sortie** : H.264, H.265, AV1, ProRes, DNxHR, WebM, GIF, suite de PNG, M4A, MP3, WAV, FLAC.

Le projet est un fichier `.ovid`, du JSON lisible. Vids en garde une copie de secours toutes les quinze secondes et la propose après un plantage.

## Limites connues
- Binaires non signés : Windows affiche un avertissement, et Smart App Control les bloque.
- **Jamais essayé sur une vraie carte graphique** : la fluidité en 4K, le décodage par la carte (D3D11VA) et ses encodeurs (NVENC, Quick Sync, AMF) restent à vérifier. Sans eux, Vids passe par le processeur.
- L'export est en Rec.709 et en 8 bits (10 bits en ProRes) : pas de sortie HDR.
- Pas de RAW de caméra (BRAW, R3D, ARRIRAW), pas de modules d'effets extérieurs (VST, OFX).
- Le son est en stéréo : pas de 5.1.
- La transcription se trompe sur les noms propres, le bruit et les voix qui se chevauchent : relisez-la. Elle demande un processeur AVX2 (2013 ou après).
- Pas de suivi d'objet : un masque se déplace par images clés.
- Les échanges avec d'autres logiciels transportent les coupes, pas les effets. Vids dit ce qui ne passera pas.
- Un seul poste à la fois sur un projet : pas de travail en équipe.

## Construire
```bash
bash ffmpeg/construire.sh linux        # ou windows : FFmpeg, une fois
export LD_LIBRARY_PATH=$PWD/ffmpeg/sortie/lib
cargo test --workspace --exclude openvids-app
cargo test -p openvids-app --no-default-features
```
L'application Windows, les installeurs et la publication : [`docs/RELEASE.md`](docs/RELEASE.md). Les parcours, les captures et le film : [`tools/README.md`](tools/README.md). Comment c'est fait : [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), avec les licences et les brevets des codecs. Ce qui a été essayé, et ce qui ne l'a pas été : [`docs/AVANCEMENT.md`](docs/AVANCEMENT.md).

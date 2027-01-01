# Avancement d'OpenVids

Tenu à jour à chaque étape. Si la session s'interrompt, tout repart d'ici.

## État

| Étape | État |
|---|---|
| Socle (FFmpeg, logo, CI) | fait ; Vids s'installe, monte et exporte sur les Windows de GitHub |
| 1. Le cœur | fait |
| 2. Le montage pro | fait |
| 3. L'image | fait |
| 4. Le son | fait |
| 5. Le texte | fait |
| 6. Le confort des pros | fait |
| Site, spot, README, 0.1.0 | fait ; rien n'est publié |

## Essayé

Tout passe par la vraie interface et le vrai moteur, puis le fichier exporté est relu. Un parcours par sujet, dans `tools/parcours/parcours.mjs`.

- **Étape 1** : `premier`, `synchro`, `coupes`, `expert`, `projet`, `abime`, `formats`, `camescope`, `carte`, `panne`, `export`, `lecture`, `langue`.
- **Étape 2** : `points` (trois et quatre points, insérer, écraser), `raccords` (propagation, compensation, coulissement, déplacement), `vitesses` (rampes, image figée, arrière), `cameras` (calage par le son), `coulisses` (copies légères, passages rendus).
- **Étape 3** : `cadre` (images clés, fond vert, masque animé, fusion), `couleurs` (ambiance, avant et après, copie, LUT, fondu), `vrais` (stabilisation, HDR HLG de téléphone).
- **Étape 4** : `son` (musique qui s'efface, volume, fondus, courbe, −14 LUFS relus par un autre logiciel, souffle retiré), `voix` (voix off).
- **Étape 5** : `texte` (titre, forme, générique, sous-titres à la main, SRT et VTT dans les deux sens, incrustés ou à côté), `parole` (transcription en français et en anglais : mots, dates, arrêt, film muet).
- **Étape 6** : `cherche` (plans, silences), `retouche` (aller-retour avec OpenPics, joué par un faux programme qui récrit le vrai `.ocv`), `echange` (XML, OTIO, EDL : le montage repart, revient, et donne le même film), `images` (GIF, suite de PNG), `confort` (raccourcis à soi, palette, espaces de travail), `file` (neuf formats d'un coup, codecs, durée et couleurs relus).
- **Windows (GitHub)** : installeurs NSIS et MSI, version portable, sur Windows Server 2022 et 2025. Image composée, lecture, montage, export, désinstallation. Defender ne signale rien.
- **Passe de finition** : tous les écrans regardés à 1000, 1024 et 1920 px de large, dans les deux langues et les deux thèmes ; un montage de 2 857 clips (image médiane à 17 ms en défilant, contre 33 avant ; glisser un plan, 6 à 7 fois plus vite) ; la carte graphique qui redémarre en plein travail (parcours `carte`).
- **Site** : `/vids/`, `/en/vids/` et les deux accueils, regardés sur ordinateur et téléphone, clair et sombre, avant et après publication (avec un faux `releases.json`). Le film anglais a été refait après un « RVB » oublié dans l'interface anglaise ; un essai cherche maintenant ces oublis.

## Pas essayé

Il n'y a ici ni carte graphique, ni haut-parleur, ni Windows autre que celui des machines de GitHub, sans carte graphique non plus.

- La lecture sur une vraie carte graphique, et sa fluidité en 4K.
- Le décodage D3D11VA, et les encodeurs NVENC, Quick Sync, AMF.
- L'écoute du son : il est mesuré, jamais entendu.
- Un vrai micro : ici, la voix off enregistre un son fabriqué.
- La transcription de vraies voix : les essais utilisent deux voix de synthèse. Bruit, accents et plusieurs personnes à la fois restent à juger.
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
- Volume pour Internet : mesuré à la demande, sur un bouton, puis réglé par un limiteur en sortie (crêtes sous −1 dB).
- Voix off : chaque prise est un fichier WAV, rangé à côté du projet (« <nom> - voix ») ou dans les données de l'appli tant que le projet n'est pas enregistré. Mettre en pause arrête la prise.
- Transcription : Silero repère les voix, Whisper « base » réduit à 5 bits écrit (60 Mo dans l'installeur, 16 langues proposées). Le modèle « small » écrit mieux mais pèse 190 Mo.
- Processeur sans AVX2 (avant 2013 environ) : la transcription le dit et s'arrête là, le reste marche.
- Retouche dans OpenPics : l'image part en `.ocv`, le format d'OpenPics ; Vids regarde le fichier chaque seconde et le relit quand il ne bouge plus.
- Silences : seuil proposé d'après le niveau de la voix et du fond ; la musique ne compte pas et ne bouge pas.
- Plans : coupes franches seulement. Un fondu enchaîné n'est pas reconnu, un flash n'est pas pris pour une coupe.
- Échanges : ce qui ne passe pas est dit avant d'enregistrer. Un montage reçu s'ouvre dans une séquence de plus.

## À essayer ailleurs

- Ouvrir nos XML, OTIO et EDL dans d'autres logiciels de montage. Ils sont relus par Vids et par OpenTimelineIO, la bibliothèque officielle (coupes, fondus, vitesses, marqueurs, chemins) ; jamais encore par un vrai banc de montage.
- OpenPics installé par le Microsoft Store : il devrait s'ouvrir par l'association du `.ocv`, sans l'avoir vu faire.

## Incidents connus

- **Réglé** : un moteur d'image qui s'ouvrait pendant qu'un autre dessinait (un export pendant l'aperçu) pouvait faire planter le programme, sur les cartes pilotées par Vulkan. Chacun ouvrait sa propre connexion au pilote ; il n'y en a plus qu'une. Reproduit avec le pilote de GitHub (Mesa 26.2, Ubuntu 26.04) : plusieurs plantages en 60 passages avant, aucun en 162 après.
- **Réglé** : une vidéo dont l'image commence un peu après le son (caméscope, certains téléphones) restait sur sa première image, à l'aperçu comme à l'export. Trouvé en comparant quinze fichiers difficiles, image par image, à ce qu'en sort FFmpeg : entrelacé, 5.1, 10 bits, ProRes, tronqué, à l'envers, pixels non carrés, côtés impairs. Les quinze sont justes ; `camescope` monte la garde.
- **Ajouté** : les films entrelacés perdent leurs peignes, à l'aperçu comme à l'export. Seules les lignes qui jurent sont refaites ; 2 ms par image en haute définition.
- **Réglé** : le dessin d'un fondu cachait le nom du plan dans la timeline.
- **Réglé** : sur deux essais Windows sur sept, le mode Expert devenait une page blanche et l'export par la carte graphique n'avançait pas. Au démarrage, Vids essaie les encodeurs de la carte ; un pilote figé bloquait tout ce qui attendait la réponse. Panne reproduite ici en simulant ce pilote ; sur Windows, c'est la cause la plus probable, pas observée directement. Quatre essais sur quatre passent depuis. Les pilotes sont maintenant essayés à part, une seule fois, dix secondes au plus chacun. Et si l'affichage casse un jour, un bouton le rouvre, le montage intact (parcours `panne`).
- **Réglé** : une image enregistrée dans OpenPics moins d'une seconde après l'envoi pouvait ne pas se mettre à jour dans le montage.
- **Réglé** : la première publication s'est arrêtée parce que zlib.net avait répondu autre chose que l'archive. Chaque archive de FFmpeg a maintenant une adresse de secours, avec la même empreinte obligatoire.
- **Réglé** : coller ou ajouter un plan pendant la lecture échouait parfois (la tête de lecture tombait entre deux unités de temps). Trouvé par `tools/parcours/singe.mjs`, qui fait des gestes au hasard : plus de 2 700 depuis, dans les deux modes, sans erreur ni plantage.
- **Réglé** : une piste verrouillée en mode Expert ne pouvait pas se déverrouiller en mode Simple. Un cadenas apparaît.
- **Réglé** : les vignettes d'une vidéo tournée à la verticale étaient écrasées dans la timeline.
- **Réglé** : la mémoire grimpait sans fin en sautant d'un fichier 4K à l'autre (9,8 Go après 40 sauts dans une heure de montage). FFmpeg gardait pour lui les images rendues, fichier par fichier. Tous les décodeurs partagent maintenant une réserve plafonnée, et les fichiers qui ne servent plus se ferment : 3,3 Go, stables, dont les images que garderait la carte graphique.
- **Réglé** : si la carte graphique redémarrait (pilote mis à jour, sortie de veille), l'image restait noire jusqu'à la relance de Vids et l'export échouait. Le moteur se rouvre maintenant seul, et l'export repart. Essayé en détruisant la carte logicielle ; une vraie carte reste à essayer.
- **Réglé** : une EDL dont un fondu précédait la première image du plan arrivant contenait un temps négatif, que personne ne sait lire. Le fondu part alors de la coupe, et Vids le dit.
- Defender met parfois du temps à redémarrer sur les machines Windows de GitHub (`0x800106ba`) : l'analyse est relancée. Une menace trouvée, elle, arrête toujours tout.

## À suivre

- Essayer sur un vrai PC avec une carte graphique, et y écouter le son (voir « Pas essayé »).
- Signature des installeurs, en même temps que ceux de Pics.
- Export HDR, suivi d'objet, son 5.1, modules d'effets extérieurs.

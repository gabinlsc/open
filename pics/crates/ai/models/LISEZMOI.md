# Réseau de détourage livré avec Pics

`u2netp.f16` contient les poids de **U²-Net p**, la petite version de U²-Net.

- Auteurs : Xuebin Qin, Zichen Zhang, Chenyang Huang, Masood Dehghan, Osmar R. Zaiane et Martin Jagersand,
  « U²-Net: Going Deeper with Nested U-Structure for Salient Object Detection », 2020.
- Source : <https://github.com/xuebinqin/U-2-Net>, licence Apache-2.0 (texte dans `LICENSE-APACHE-2.0`).
- Fichier de départ : `u2netp.onnx`, SHA-256 `309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8`.
- Changement : les poids des 119 convolutions, dans l'ordre du réseau (poids puis biais), convertis en demi-précision
  (16 bits, petit-boutiste). Aucun nouvel apprentissage.

Le calcul est écrit dans `src/subject.rs`. Un test compare ses sorties à celles d'ONNX Runtime sur la même image.

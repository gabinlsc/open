#!/usr/bin/env bash
# Installe / met à jour open.glsc.fr SUR LE SERVEUR, depuis le dépôt public.
#
#   curl -fsSL https://raw.githubusercontent.com/gabinlsc/open/main/deploy/install.sh | sudo bash
#   curl -fsSL .../install.sh | sudo bash -s -- --dir /var/www/open.glsc.fr --release --nginx
#
# Options (variables d'environnement équivalentes entre parenthèses) :
#   --dir CHEMIN   dossier web (DIR, défaut /var/www/open.glsc.fr)
#   --ref REF      branche ou étiquette à déployer (REF, défaut main)
#   --release      télécharge aussi la dernière version publiée de chaque module (installeurs + releases.json), SHA-256 vérifiés
#   --nginx        installe la config nginx fournie, ou ajoute les pages « introuvable » à celle en place (testé avant de recharger)
#   --dry-run      n'écrit rien, montre ce qui serait fait
# Relancer le script = mettre à jour. Les téléchargements déjà publiés ne sont jamais supprimés.
set -euo pipefail

REPO="${REPO:-gabinlsc/open}"
DIR="${DIR:-/var/www/open.glsc.fr}"
REF="${REF:-main}"
RELEASE=0 NGINX=0 DRY=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dir) DIR="$2"; shift 2 ;;
    --ref) REF="$2"; shift 2 ;;
    --release) RELEASE=1; shift ;;
    --nginx) NGINX=1; shift ;;
    --dry-run) DRY=1; shift ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    *) echo "option inconnue : $1" >&2; exit 2 ;;
  esac
done

for c in curl tar sha256sum; do command -v "$c" >/dev/null || { echo "$c est requis" >&2; exit 1; }; done
run() { if [[ $DRY -eq 1 ]]; then echo "[simulation] $*"; else "$@"; fi; }

WORK="$(mktemp -d)"; trap 'rm -rf "$WORK"' EXIT

# 1. Le site, depuis le dépôt (TARBALL_URL permet de tester avec un fichier local).
URL="${TARBALL_URL:-https://codeload.github.com/$REPO/tar.gz/$REF}"
echo "→ téléchargement du site ($REPO @ $REF)"
curl -fsSL "$URL" -o "$WORK/src.tgz"
tar -xzf "$WORK/src.tgz" -C "$WORK"
SRC="$(find "$WORK" -mindepth 2 -maxdepth 2 -type d -name site | head -n1)"
[[ -f "$SRC/index.html" ]] || { echo "site/ introuvable dans l'archive" >&2; exit 1; }
REPO_DIR="$(dirname "$SRC")"

# 2. Copie dans le dossier web. Avec rsync : les fichiers retirés du dépôt disparaissent aussi (sauf les téléchargements).
run mkdir -p "$DIR"
if command -v rsync >/dev/null; then
  O=(-a --delete --exclude 'pics/download/' --exclude 'pics/releases.json' --exclude 'vids/download/' --exclude 'vids/releases.json'); [[ $DRY -eq 1 ]] && O+=(--dry-run --itemize-changes)
  rsync "${O[@]}" "$SRC/" "$DIR/"
else
  run cp -a "$SRC/." "$DIR/"
fi
echo "✓ site copié dans $DIR"

# 3. Dernière version publiée de chaque module : releases.json + fichiers listés, empreintes vérifiées avant mise en ligne.
#    Pics publie des étiquettes vX.Y.Z et reste « la dernière version » du dépôt ; Vids publie des étiquettes vids-vX.Y.Z.
publiee() { # module motif-d'étiquette adresse-de-secours
  local MODULE="$1" MOTIF="$2" SECOURS="${3:-}" TAG BASE
  TAG="$(grep -o '"tag_name": *"[^"]*"' "$WORK/versions.json" 2>/dev/null | sed 's/.*"\([^"]*\)"$/\1/' | grep -E "$MOTIF" | sort -V | tail -n1 || true)"
  if [[ -n "$TAG" ]]; then BASE="${RELEASE_ROOT:-https://github.com/$REPO/releases/download}/$TAG"; else BASE="$SECOURS"; fi
  if [[ -n "$BASE" ]] && curl -fsSL "$BASE/releases.json" -o "$WORK/$MODULE.json"; then
    run mkdir -p "$DIR/$MODULE/download"
    local FLAT N WANT GOT NAMES
    FLAT="$(tr -d '\r\n ' < "$WORK/$MODULE.json")"
    mapfile -t NAMES < <(grep -o '"name":"[^"]*"' <<<"$FLAT" | sed 's/"name":"//; s/"$//')
    for N in "${NAMES[@]}"; do
      [[ "$N" =~ ^[A-Za-z0-9._-]+$ ]] || { echo "nom de fichier suspect : $N" >&2; exit 1; }
      WANT="$(tr '}' '\n' <<<"$FLAT" | grep -F "\"name\":\"$N\"" | grep -o '"sha256":"[0-9a-f]*"' | head -n1 | sed 's/"sha256":"//; s/"$//')"
      echo "→ $MODULE : $N"
      curl -fsSL "$BASE/$N" -o "$WORK/$N"
      GOT="$(sha256sum "$WORK/$N" | cut -d' ' -f1)"
      [[ -n "$WANT" && "$GOT" == "$WANT" ]] || { echo "empreinte incorrecte pour $N : attendue '$WANT', obtenue $GOT" >&2; exit 1; }
      run install -m 0644 "$WORK/$N" "$DIR/$MODULE/download/$N"
    done
    run install -m 0644 "$WORK/$MODULE.json" "$DIR/$MODULE/releases.json"
    echo "✓ $MODULE ${TAG:-(dernière version)} : ${#NAMES[@]} fichier(s)"
  else
    echo "ℹ $MODULE : aucune version publiée pour l'instant."
  fi
}
if [[ $RELEASE -eq 1 ]]; then
  # Sans réponse de GitHub (quota), Pics se trouve encore par « latest » ; Vids attendra la prochaine mise à jour.
  curl -fsSL "${RELEASES_URL:-https://api.github.com/repos/$REPO/releases?per_page=100}" -o "$WORK/versions.json" || rm -f "$WORK/versions.json"
  publiee pics '^v[0-9]' "${RELEASE_BASE:-https://github.com/$REPO/releases/latest/download}"
  publiee vids '^vids-v[0-9]'
fi

# 4. nginx (optionnel). Config HTTP seule ; le HTTPS est ajouté par certbot. Une config existante n'est jamais écrasée
#    (certbot l'a modifiée), et une config qui ne passe pas `nginx -t` est retirée pour ne pas bloquer les autres sites.
if [[ $NGINX -eq 1 ]]; then
  [[ $EUID -eq 0 || $DRY -eq 1 ]] || { echo "--nginx demande les droits root (sudo)" >&2; exit 1; }
  CONF=/etc/nginx/sites-available/open.glsc.fr
  LINK=/etc/nginx/sites-enabled/open.glsc.fr
  if [[ -e "$CONF" ]]; then
    if grep -q '/404.html' "$CONF"; then
      echo "ℹ $CONF existe déjà : conservée (certbot y a peut-être ajouté le HTTPS)."
    elif [[ $DRY -eq 1 ]]; then
      echo "[simulation] ajout des pages « introuvable » dans $CONF"
    else
      # Seul ajout permis dans une config existante : les pages « introuvable », juste après sa ligne `index`.
      cp -a "$CONF" "$WORK/nginx.avant"
      grep '/404.html' "$REPO_DIR/deploy/nginx.conf" > "$WORK/404.conf"
      sed -i "/^ *index index.html;/r $WORK/404.conf" "$CONF"
      if grep -q '/404.html' "$CONF" && nginx -t 2>/dev/null; then
        systemctl reload nginx && echo "✓ pages « introuvable » ajoutées à $CONF"
      else
        cp -a "$WORK/nginx.avant" "$CONF"
        echo "✗ pages « introuvable » non ajoutées : $CONF est inchangée. Détail : nginx -t" >&2
        exit 1
      fi
    fi
  else
    sed "s#root /var/www/open.glsc.fr;#root $DIR;#" "$REPO_DIR/deploy/nginx.conf" > "$WORK/nginx.conf"
    run install -m 0644 "$WORK/nginx.conf" "$CONF"
    run ln -sfn "$CONF" "$LINK"
    if [[ $DRY -eq 0 ]]; then
      if nginx -t 2>/dev/null; then
        systemctl reload nginx && echo "✓ nginx rechargé (HTTP). Pour le HTTPS : certbot --nginx -d open.glsc.fr"
      else
        rm -f "$LINK"
        echo "✗ nginx -t échoue avec cette config : elle a été désactivée (aucun autre site n'est touché). Détail : nginx -t" >&2
        exit 1
      fi
    fi
  fi
fi

echo "Terminé. Vérifiez : curl -fsSI https://open.glsc.fr/pics/"

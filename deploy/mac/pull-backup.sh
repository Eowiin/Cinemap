#!/usr/bin/env bash
#
# Récupère sur ce Mac la dernière sauvegarde de la base de prod (docs/DEPLOY.md,
# « Sauvegarde »). Lancé chaque jour par launchd (deploy/mac/cinemap-backup.plist), ou à la
# main. Ne fait rien si la sauvegarde du jour est déjà là.
#
# Réglages par variables d'environnement (posées dans le plist) :
#   CINEMAP_BACKUP_HOST        utilisateur@hôte SSH du VPS (obligatoire)
#   CINEMAP_BACKUP_KEY         clé SSH (défaut : celle de l'agent / de ~/.ssh/config)
#   CINEMAP_BACKUP_REMOTE_DIR  dossier des sauvegardes sur le VPS
#   CINEMAP_BACKUP_DIR         dossier local
#   CINEMAP_BACKUP_KEEP        nombre de copies gardées ici
#   CINEMAP_BACKUP_MIN_FREE_GB place libre minimale avant de copier

set -euo pipefail

HOST="${CINEMAP_BACKUP_HOST:?CINEMAP_BACKUP_HOST manquant (ex. root@vps)}"
KEY="${CINEMAP_BACKUP_KEY:-}"
REMOTE_DIR="${CINEMAP_BACKUP_REMOTE_DIR:-/var/backups/cinemap}"
LOCAL_DIR="${CINEMAP_BACKUP_DIR:-$HOME/Backups/Cinemap}"
KEEP="${CINEMAP_BACKUP_KEEP:-30}"
MIN_FREE_GB="${CINEMAP_BACKUP_MIN_FREE_GB:-5}"

log() { echo "[$(date '+%Y-%m-%d %H:%M:%S')] $*"; }

SSH_OPTS=(-o BatchMode=yes -o ConnectTimeout=15)
if [ -n "$KEY" ]; then SSH_OPTS+=(-i "$KEY" -o IdentitiesOnly=yes); fi

mkdir -p "$LOCAL_DIR"

free_kb="$(df -Pk "$LOCAL_DIR" | awk 'NR == 2 { print $4 }')"
if [ "$free_kb" -lt $((MIN_FREE_GB * 1024 * 1024)) ]; then
  log "ÉCHEC : moins de ${MIN_FREE_GB} Gio libres sur le disque de $LOCAL_DIR, rien copié"
  exit 1
fi

# Noms horodatés (cinemap-AAAAMMJJ-HHMMSS.db) : le dernier dans l'ordre est le plus récent.
latest="$(ssh "${SSH_OPTS[@]}" "$HOST" \
  "find '$REMOTE_DIR' -maxdepth 1 -name 'cinemap-*.db' -printf '%f\n' | sort | tail -n 1")"
if [ -z "$latest" ]; then
  log "Aucune sauvegarde sur le VPS pour l'instant"
  exit 0
fi
if [ -e "$LOCAL_DIR/$latest.gz" ]; then
  log "$latest déjà récupérée"
  exit 0
fi

partial="$LOCAL_DIR/.$latest.partiel"
trap 'rm -f "$partial" "$partial.gz"' EXIT
log "Copie de $latest"
scp -q "${SSH_OPTS[@]}" "$HOST:$REMOTE_DIR/$latest" "$partial"

# Une copie jamais relue n'est pas une sauvegarde.
check="$(sqlite3 -readonly "$partial" 'PRAGMA integrity_check;' 2>&1)" || true
if [ "$check" != "ok" ]; then
  log "ÉCHEC : $latest illisible ($check), rien gardé"
  exit 1
fi

gzip -9 "$partial"
mv "$partial.gz" "$LOCAL_DIR/$latest.gz"
chmod 600 "$LOCAL_DIR/$latest.gz"
log "OK : $LOCAL_DIR/$latest.gz ($(du -h "$LOCAL_DIR/$latest.gz" | cut -f1))"

# Rotation, seulement après une copie vérifiée.
find "$LOCAL_DIR" -maxdepth 1 -name 'cinemap-*.db.gz' | sort -r | tail -n "+$((KEEP + 1))" |
  while read -r old; do
    rm -f "$old"
    log "Supprimée : $(basename "$old")"
  done

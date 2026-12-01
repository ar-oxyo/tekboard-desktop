#!/bin/sh
# Every BACKUP_INTERVAL_HOURS: a consistent copy of the database, encrypted with age for
# AGE_RECIPIENT (public key only), kept BACKUP_KEEP_DAYS days. The clear copy lives in a
# tmpfs and is removed right after. Nothing here can decrypt a backup.
set -eu
: "${AGE_RECIPIENT:?AGE_RECIPIENT (clé publique age1…) manquant}"
DB=${TEKCONNECT_DB:-/data/tekconnect.db}
OUT=${BACKUP_DIR:-/backups}
KEEP=${BACKUP_KEEP_DAYS:-14}
EVERY=$(( ${BACKUP_INTERVAL_HOURS:-24} * 3600 ))
case "$AGE_RECIPIENT" in age1*) ;; *) echo "AGE_RECIPIENT doit être une clé publique age (age1…)" >&2; exit 2 ;; esac
# Group-readable (the folder is setgid to the host user's group): the host user can copy
# these files off the server; they are age-encrypted anyway. The clear copy stays in the 0700 tmpfs.
umask 027
while :; do
  if [ -f "$DB" ]; then
    stamp=$(date -u +%Y%m%dT%H%M%SZ)
    tmp=/tmp/tekconnect-$stamp.db
    if sqlite3 "$DB" ".backup '$tmp'" && age -r "$AGE_RECIPIENT" -o "$OUT/tekconnect-$stamp.db.age.part" "$tmp"; then
      mv "$OUT/tekconnect-$stamp.db.age.part" "$OUT/tekconnect-$stamp.db.age"
      echo "sauvegarde $stamp chiffrée"
      touch /tmp/backup-ok
    else
      echo "sauvegarde $stamp échouée" >&2
      rm -f "$OUT/tekconnect-$stamp.db.age.part"
    fi
    rm -f "$tmp"
    # Rotation: older than KEEP days goes (a deleted account leaves the backups by then).
    find "$OUT" -name 'tekconnect-*.db.age' -type f -mtime +"$KEEP" -exec rm -f {} +
  else
    touch /tmp/backup-ok   # nothing to back up yet
  fi
  sleep "$EVERY"
done

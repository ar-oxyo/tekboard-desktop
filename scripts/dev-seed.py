"""Copie les données de la TekBoard officielle vers TekBoard Dev, sans jamais écrire
dans l'original.

    python3 -I scripts/dev-seed.py <dossier officiel> <dossier de TekBoard Dev>

- La base est copiée par l'API de sauvegarde de SQLite (cohérente même si la 1.2 tourne),
  ouverte en lecture seule côté source.
- `connect/` et `cloud/` ne sont pas copiés : Dev a ses propres identités Connect et TekConnect, pour ne pas se
  faire passer pour TekBoard auprès de tes appareils associés.
- Les caches WebKit ne sont pas copiés.
- Les chemins absolus vers le dossier officiel rangés dans la base (bibliothèques) sont
  réécrits vers le dossier de la variante.
"""
import os
import shutil
import sqlite3
import sys

SKIP = {"connect", "cloud", "WebKitCache", "CacheStorage", "tekboard.db", "tekboard.db-wal", "tekboard.db-shm"}


def main(src: str, dst: str) -> None:
    src, dst = os.path.abspath(src), os.path.abspath(dst)
    if src == dst or not os.path.isdir(src):
        sys.exit("dossiers invalides")
    if os.path.exists(dst):
        sys.exit(f"{dst} existe déjà : rien n'est écrasé")
    tmp = dst + ".copie-en-cours"
    shutil.rmtree(tmp, ignore_errors=True)
    shutil.copytree(src, tmp, symlinks=True, ignore=lambda d, names: [n for n in names if d == src and n in SKIP])
    os.chmod(tmp, 0o700)

    db_src = os.path.join(src, "tekboard.db")
    if os.path.exists(db_src):
        s = sqlite3.connect(f"file:{db_src}?mode=ro", uri=True)
        d = sqlite3.connect(os.path.join(tmp, "tekboard.db"))
        s.backup(d)
        s.close()
        rewrite_paths(d, src, dst)
        d.close()
        os.chmod(os.path.join(tmp, "tekboard.db"), 0o600)
    os.rename(tmp, dst)


def rewrite_paths(db: sqlite3.Connection, old: str, new: str) -> None:
    """Remplace le préfixe `old/` par `new/` dans les colonnes de chemins."""
    tables = [r[0] for r in db.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'")]
    for t in tables:
        for col in [r[1] for r in db.execute(f'pragma table_info("{t}")')]:
            if "path" in col.lower() or col.lower().endswith("dir"):
                db.execute(
                    f'update "{t}" set "{col}" = ? || substr("{col}", ?) where "{col}" like ? or "{col}" = ?',
                    (new, len(old) + 1, old + "/%", old),
                )
    db.commit()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])

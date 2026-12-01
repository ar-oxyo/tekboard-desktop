#!/usr/bin/env bash
# Installe TekBoard Server (TekConnect Cloud) sur ce VPS : vérifie les prérequis, pose la
# configuration, construit l'image, démarre et contrôle. Relançable sans rien écraser.
# Il ne touche jamais au pare-feu, à SSH, ni aux autres services ou conteneurs, et
# n'installe aucune dépendance : il affiche la commande à lancer toi-même.
# shellcheck disable=SC1091,SC2034
set -euo pipefail

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib/common.sh
source "$SCRIPT_DIR/lib/common.sh"

OPT_DOMAIN='' OPT_CONTACT='' OPT_MODE='' OPT_RECIPIENT='' OPT_PREBUILT=''
KEY_DIR=${TEKBOARD_KEY_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/tekboard-server}

usage() {
  cat << 'EOF'
Usage : server/install.sh [options]

  --domain NOM         domaine du serveur (ex. tekboard.exemple.org)
  --contact ADRESSE    adresse de contact (suppression de données, certificat)
  --mode officiel|personnel
  --age-recipient KEY  clé publique age existante (sinon une paire est générée ici)
  --key-dir DOSSIER    où écrire la clé privée générée (défaut : ~/.config/tekboard-server)
  --prebuilt CHEMIN    binaire tekconnect-server déjà compilé (linux, même CPU) :
                       évite de compiler du Rust sur un petit VPS
  --yes, -y            répond oui aux confirmations (réinstallation sans question)
  --dry-run, -n        montre ce qui serait fait, sans rien modifier
  --help, -h           cette aide

Une valeur déjà présente dans deploy/.env passe avant l'option correspondante.
EOF
}

while [ $# -gt 0 ]; do
  case $1 in
    --domain) OPT_DOMAIN=${2:-}; shift 2 ;;
    --contact) OPT_CONTACT=${2:-}; shift 2 ;;
    --mode) OPT_MODE=${2:-}; shift 2 ;;
    --age-recipient) OPT_RECIPIENT=${2:-}; shift 2 ;;
    --key-dir) KEY_DIR=${2:-}; shift 2 ;;
    --prebuilt) OPT_PREBUILT=${2:-}; shift 2 ;;
    --yes | -y) YES=1; shift ;;
    --dry-run | -n) DRY=1; shift ;;
    --help | -h) usage; exit 0 ;;
    *) usage >&2; die "Option inconnue : $1" ;;
  esac
done

[ "$DRY" = 1 ] && info "SIMULATION : rien ne sera modifié sur cette machine."

# ---------------------------------------------------------------------------------------
step "1. Prérequis"
MISSING=0

os_id() { sed -n 's/^ID=//p' /etc/os-release 2> /dev/null | tr -d '"' | head -n 1; }

hint() { # hint WHAT: prints the command to run, never runs it
  local id
  id=$(os_id)
  case $1 in
    docker)
      info "    Installer Docker (script officiel : lis-le avant de l'exécuter) :"
      info "      curl -fsSL https://get.docker.com -o get-docker.sh && sudo sh get-docker.sh"
      info "    puis autoriser ton utilisateur : sudo usermod -aG docker \"\$USER\" (et te reconnecter)." ;;
    compose)
      case $id in
        debian | ubuntu) info "    sudo apt-get install docker-compose-plugin   (dépôt officiel de Docker)" ;;
        *) info "    Voir https://docs.docker.com/compose/install/linux/ (Compose v2, plugin « docker compose »)." ;;
      esac ;;
    *)
      case $id in
        debian | ubuntu) info "    sudo apt-get install $1" ;;
        fedora | rhel | centos | rocky | almalinux) info "    sudo dnf install $1" ;;
        alpine) info "    sudo apk add $1" ;;
        arch) info "    sudo pacman -S $1" ;;
        *) info "    Installe « $1 » avec le gestionnaire de paquets de ta distribution." ;;
      esac ;;
  esac
}

need() { # need BIN "why" HINT
  if command -v "$1" > /dev/null 2>&1; then
    ok "$1"
  else
    warn "$1 est absent ($2)."
    hint "$3"
    MISSING=$((MISSING + 1))
  fi
}

[ "$(uname -s)" = Linux ] || die "Ce script prépare un serveur Linux (ici : $(uname -s))."
ok "Linux"

ARCH=$(uname -m)
case $ARCH in
  x86_64 | aarch64 | arm64) ok "Architecture $ARCH" ;;
  *) die "Architecture $ARCH non prise en charge (x86_64 ou aarch64 seulement)." ;;
esac

need docker "moteur de conteneurs" docker
if command -v docker > /dev/null 2>&1; then
  if docker info > /dev/null 2>&1; then
    ok "Docker répond"
  else
    warn "Docker ne répond pas (démon arrêté, ou ton utilisateur n'est pas dans le groupe docker)."
    info "    sudo systemctl enable --now docker ; sudo usermod -aG docker \"\$USER\" (puis reconnecte-toi)"
    MISSING=$((MISSING + 1))
  fi
  COMPOSE_V=$(docker compose version --short 2> /dev/null | sed 's/^v//' || true)
  case ${COMPOSE_V%%.*} in
    '' | *[!0-9]*) warn "Docker Compose v2 est absent (« docker compose version » échoue)."; hint compose; MISSING=$((MISSING + 1)) ;;
    0 | 1) warn "Docker Compose $COMPOSE_V est trop ancien : il faut la v2."; hint compose; MISSING=$((MISSING + 1)) ;;
    *) ok "Docker Compose $COMPOSE_V" ;;
  esac
fi
need openssl "contrôle du certificat" openssl
need curl "contrôles HTTPS, DNS" curl
need age "chiffrement des sauvegardes (age et age-keygen)" age

# Published ports: 80 and 443 unless deploy/.env (or TEKCONNECT_HTTP_PORT / TEKCONNECT_HTTPS_PORT in
# the environment) says otherwise: only for a local try next to another service.
HTTP_P=$(env_get TEKCONNECT_HTTP_PORT); HTTP_P=${HTTP_P:-${TEKCONNECT_HTTP_PORT:-80}}
HTTPS_P=$(env_get TEKCONNECT_HTTPS_PORT); HTTPS_P=${HTTPS_P:-${TEKCONNECT_HTTPS_PORT:-443}}
for p in "$HTTP_P" "$HTTPS_P"; do
  case $p in '' | *[!0-9]*) die "Port invalide : « $p »." ;; esac
  [ "$p" -ge 1 ] && [ "$p" -le 65535 ] || die "Port invalide : « $p »."
done

# Ports (80 and 443 by default): free, or held by our own Caddy.
port_busy() { ss -ltn 2> /dev/null | awk -v p=":$1\$" '$4 ~ p {f = 1} END {exit !f}'; }
OURS=''
if command -v docker > /dev/null 2>&1 && [ -f "$ENV_FILE" ]; then
  OURS=$(dc ps -q caddy 2> /dev/null || true)
fi
if command -v ss > /dev/null 2>&1; then
  for p in "$HTTP_P" "$HTTPS_P"; do
    if port_busy "$p"; then
      if [ -n "$OURS" ]; then
        ok "Port $p tenu par notre Caddy"
      else
        warn "Le port $p est déjà utilisé par un autre service. Libère-le (ce script n'y touche pas), puis relance."
        MISSING=$((MISSING + 1))
      fi
    else
      ok "Port $p libre"
    fi
  done
else
  warn "« ss » est absent : impossible de contrôler les ports $HTTP_P et $HTTPS_P."
fi

MEM_MB=$(awk '/^MemTotal/ {m = $2} /^SwapTotal/ {s = $2} END {print int((m + s) / 1024)}' /proc/meminfo)
DISK_MB=$(df -Pk "$DEPLOY" | awk 'NR == 2 {print int($4 / 1024)}')

PREBUILT=''
if [ -n "$OPT_PREBUILT" ]; then
  [ -f "$OPT_PREBUILT" ] || die "--prebuilt : $OPT_PREBUILT introuvable."
  PREBUILT=$OPT_PREBUILT
elif [ -f "$PREBUILT_DIR/tekconnect-server" ]; then
  PREBUILT=$PREBUILT_DIR/tekconnect-server
  info "  Binaire précompilé déjà présent (deploy/.prebuilt) : réutilisé. Supprime-le pour compiler ici."
fi
if [ -n "$PREBUILT" ]; then
  [ "$(head -c 4 "$PREBUILT" | od -An -tx1 | tr -d ' \n')" = 7f454c46 ] || die "$PREBUILT n'est pas un exécutable Linux (ELF)."
  case "$(od -An -tx1 -j 18 -N 1 "$PREBUILT" | tr -d ' \n'):$ARCH" in
    3e:x86_64 | b7:aarch64 | b7:arm64) ok "Binaire précompilé de la bonne architecture" ;;
    *) die "Le binaire précompilé ne correspond pas au processeur de ce serveur ($ARCH)." ;;
  esac
  [ "$DISK_MB" -ge 1500 ] || warn "Disque : $DISK_MB Mo libres, 1,5 Go conseillés."
else
  if [ "$MEM_MB" -lt 2000 ]; then
    warn "Mémoire (RAM + swap) : $MEM_MB Mo. Compiler Rust en demande environ 2 Go : compile ailleurs et utilise --prebuilt CHEMIN."
  else
    ok "Mémoire : $MEM_MB Mo (RAM + swap)"
  fi
  [ "$DISK_MB" -ge 4000 ] || warn "Disque : $DISK_MB Mo libres, 4 Go conseillés pour construire l'image."
  [ "$DISK_MB" -lt 4000 ] || ok "Disque : $DISK_MB Mo libres"
fi
[ "$MEM_MB" -ge 512 ] || die "Mémoire insuffisante ($MEM_MB Mo) : 512 Mo au minimum."
[ "$DISK_MB" -ge 800 ] || die "Disque insuffisant ($DISK_MB Mo libres) : 800 Mo au minimum."

if [ "$MISSING" -gt 0 ]; then
  if [ "$DRY" = 1 ]; then
    warn "$MISSING prérequis à régler avant une vraie installation (la simulation continue)."
  else
    die "$MISSING prérequis à régler (commandes ci-dessus, à lancer toi-même), puis relance ce script."
  fi
fi

# ---------------------------------------------------------------------------------------
step "2. Configuration"

DOMAIN=$(env_get TEKCONNECT_DOMAIN)
if [ -n "$DOMAIN" ]; then
  info "  Domaine (deploy/.env) : $DOMAIN"
  [ -z "$OPT_DOMAIN" ] || [ "$OPT_DOMAIN" = "$DOMAIN" ] || warn "--domain ignoré : deploy/.env garde $DOMAIN (modifie-le à la main si tu veux changer)."
else
  DOMAIN=${OPT_DOMAIN:-$(ask "Domaine du serveur (ex. tekboard.exemple.org) :" '')}
fi
printf '%s' "$DOMAIN" | grep -Eq '^[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?$' || die "Domaine invalide : « $DOMAIN »."

CONTACT=$(env_get TEKCONNECT_CONTACT)
if [ -z "$CONTACT" ]; then
  CONTACT=${OPT_CONTACT:-$(ask "Adresse de contact (suppression de données, certificat) :" '')}
fi
printf '%s' "$CONTACT" | grep -Eq '^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$' || die "Adresse de contact invalide : « $CONTACT »."

MODE=$(env_get TEKBOARD_MODE)
if [ -z "$MODE" ]; then
  MODE=${OPT_MODE:-$(ask "Mode, officiel ou personnel :" personnel)}
fi
case $MODE in
  officiel | official) MODE=official ;;
  personnel | personal) MODE=personal ;;
  *) die "Mode inconnu : « $MODE » (officiel ou personnel)." ;;
esac

TLS_MODE=$(env_get TEKCONNECT_TLS_MODE)
if [ -z "$TLS_MODE" ]; then
  case $DOMAIN in localhost | *.localhost) TLS_MODE=internal ;; *) TLS_MODE=auto ;; esac
fi
if [ "$MODE" = official ] && [ "$TLS_MODE" != auto ]; then
  die "Mode officiel : un domaine public et un certificat réel (TEKCONNECT_TLS_MODE=auto) sont obligatoires."
fi
ok "Domaine $DOMAIN, contact $CONTACT, mode $MODE, TLS $TLS_MODE"

step "3. DNS"
dns_report "$DOMAIN"

# ---------------------------------------------------------------------------------------
step "4. Clé des sauvegardes (age)"
RECIPIENT=$(env_get AGE_RECIPIENT)
KEY_FILE=$KEY_DIR/backup-age.key
GENERATE=0
case $RECIPIENT in
  *replacewith*) die "AGE_RECIPIENT de deploy/.env est encore l'exemple : remplace-le par ta clé publique (age1…), ou supprime la ligne." ;;
esac
if [ -n "$RECIPIENT" ]; then
  info "  Clé publique déjà dans deploy/.env : rien à générer."
elif [ -n "$OPT_RECIPIENT" ]; then
  RECIPIENT=$OPT_RECIPIENT
elif [ -f "$KEY_FILE" ]; then
  info "  Clé privée déjà présente ($KEY_FILE) : on en déduit la clé publique."
  RECIPIENT=$(age-keygen -y "$KEY_FILE")
else
  ANSWER=''
  if [ "$YES" != 1 ] && [ "$DRY" != 1 ]; then
    printf '%s' "Clé publique age que tu possèdes déjà (age1…), ou Entrée pour en générer une ici : " >&2
    read -r ANSWER || ANSWER=''
  fi
  if [ -n "$ANSWER" ]; then RECIPIENT=$ANSWER; else GENERATE=1; fi
fi

if [ "$GENERATE" = 1 ]; then
  BDIR_REAL=$(backup_dir)
  case $KEY_FILE in
    "$BDIR_REAL"/* | "$DEPLOY"/*) die "La clé privée ne doit pas être dans deploy/ ni à côté des sauvegardes ($KEY_FILE). Choisis un autre --key-dir." ;;
  esac
  if [ "$DRY" = 1 ]; then
    info "  (simulation) age-keygen -o $KEY_FILE   (dossier 0700, fichier 0600)"
    RECIPIENT=age1simulation
  else
    mkdir -p "$KEY_DIR"
    chmod 700 "$KEY_DIR"
    (umask 077 && age-keygen -o "$KEY_FILE" 2> /dev/null)
    chmod 600 "$KEY_FILE"
    RECIPIENT=$(age-keygen -y "$KEY_FILE")
    ok "Paire de clés générée : la clé PRIVÉE est dans $KEY_FILE"
  fi
  info "    Cette clé privée est la seule façon de relire une sauvegarde. Elle ne doit JAMAIS"
  info "    rester à côté des sauvegardes : copie-la sur ton ordinateur et dans ton gestionnaire"
  info "    de mots de passe (scp ce fichier), puis, si tu veux, retire-la de ce serveur"
  info "    (shred -u $KEY_FILE) : le serveur n'a besoin que de la clé publique, ta clé privée"
  info "    ne servira que pour restaurer (tekboard-server restore --key FICHIER)."
fi
case $RECIPIENT in
  age1[a-z0-9]*) ;;
  *) die "Clé publique age invalide : « $RECIPIENT » (elle commence par age1)." ;;
esac

# ---------------------------------------------------------------------------------------
step "5. Fichier .env"
want() { # want KEY: the value this installation would write
  case $1 in
    TEKCONNECT_DOMAIN) printf '%s' "$DOMAIN" ;;
    TEKCONNECT_TLS_MODE) printf '%s' "$TLS_MODE" ;;
    TEKCONNECT_CONTACT) printf '%s' "$CONTACT" ;;
    AGE_RECIPIENT) printf '%s' "$RECIPIENT" ;;
    TEKBOARD_MODE) printf '%s' "$MODE" ;;
    BACKUP_KEEP_DAYS) printf '%s' 14 ;;
    BACKUP_INTERVAL_HOURS) printf '%s' 24 ;;
    BACKUP_HOST_DIR) printf '%s' ./backups ;;
    TEKCONNECT_HTTP_PORT) printf '%s' "$HTTP_P" ;;
    TEKCONNECT_HTTPS_PORT) printf '%s' "$HTTPS_P" ;;
  esac
}
# Optional keys, written only when they differ from the default.
OPT_ENV_KEYS=''
[ "$HTTP_P" = 80 ] || OPT_ENV_KEYS="$OPT_ENV_KEYS TEKCONNECT_HTTP_PORT"
[ "$HTTPS_P" = 443 ] || OPT_ENV_KEYS="$OPT_ENV_KEYS TEKCONNECT_HTTPS_PORT"
ENV_KEYS="TEKCONNECT_DOMAIN TEKCONNECT_TLS_MODE TEKCONNECT_CONTACT AGE_RECIPIENT TEKBOARD_MODE BACKUP_KEEP_DAYS BACKUP_INTERVAL_HOURS BACKUP_HOST_DIR$OPT_ENV_KEYS"

if [ ! -f "$ENV_FILE" ]; then
  if [ "$DRY" = 1 ]; then
    info "  (simulation) créerait deploy/.env (0600) depuis .env.example :"
    for k in $ENV_KEYS; do info "      $k=$(want "$k")"; done
  else
    TMP_ENV=$ENV_FILE.new
    (umask 077 && cp "$DEPLOY/.env.example" "$TMP_ENV")
    for k in $ENV_KEYS; do
      if grep -q "^$k=" "$TMP_ENV"; then
        sed -i "s|^$k=.*|$k=$(want "$k")|" "$TMP_ENV"
      else
        printf '%s=%s\n' "$k" "$(want "$k")" >> "$TMP_ENV"
      fi
    done
    chmod 600 "$TMP_ENV"
    mv "$TMP_ENV" "$ENV_FILE"
    ok "deploy/.env créé (0600)"
  fi
else
  ADD=''
  for k in $ENV_KEYS; do env_has "$k" || ADD="$ADD $k"; done
  if [ -z "$ADD" ]; then
    ok "deploy/.env existe et est complet : laissé tel quel."
  else
    info "  deploy/.env existe ; il manque :$ADD"
    if confirm "Ajouter ces clés à la fin (les valeurs existantes ne sont pas touchées) ?"; then
      if [ "$DRY" = 1 ]; then
        for k in $ADD; do info "      + $k=$(want "$k")"; done
      else
        [ -z "$(tail -c 1 "$ENV_FILE")" ] || printf '\n' >> "$ENV_FILE"
        for k in $ADD; do printf '%s=%s\n' "$k" "$(want "$k")" >> "$ENV_FILE"; done
        chmod 600 "$ENV_FILE"
        ok "Clés ajoutées à deploy/.env"
      fi
    else
      die "Clés manquantes dans deploy/.env : ajoute-les (voir .env.example) puis relance."
    fi
  fi
fi
if [ -f "$ENV_FILE" ] && [ "$(stat -c %a "$ENV_FILE")" != 600 ]; then
  act chmod 600 "$ENV_FILE"
fi

# ---------------------------------------------------------------------------------------
step "6. Dossier des sauvegardes"
if [ "$DRY" = 1 ] && [ ! -f "$ENV_FILE" ]; then BDIR=$DEPLOY/backups; else BDIR=$(backup_dir); fi
act mkdir -p "$BDIR"
# setgid: the backup files inherit the host user's group (see deploy/backup/backup.sh).
{ [ ! -d "$BDIR" ] || [ "$(stat -c %u "$BDIR")" = "$(id -u)" ]; } && act chmod 2750 "$BDIR"
NEED_CHOWN=0
if [ ! -d "$BDIR" ] || [ "$(stat -c %u "$BDIR")" != 65532 ] || [ "$(stat -c %a "$BDIR")" != 2750 ]; then NEED_CHOWN=1; fi

# ---------------------------------------------------------------------------------------
step "7. Image"
SOURCE=build
if [ -n "$PREBUILT" ]; then
  SOURCE=prebuilt
  if [ "$PREBUILT" != "$PREBUILT_DIR/tekconnect-server" ]; then
    act mkdir -p "$PREBUILT_DIR"
    act install -m 0755 "$PREBUILT" "$PREBUILT_DIR/tekconnect-server"
  fi
  TAG=$(compute_tag "$PREBUILT")
else
  TAG=$(compute_tag)
fi
CURRENT=$(release_get TAG)
PREVIOUS=$(release_get PREVIOUS)
export TEKCONNECT_TAG=$TAG TEKCONNECT_SERVER_SOURCE=$SOURCE
info "  Version : $TAG ($SOURCE) ; précédente : ${CURRENT:-aucune}"

if command -v docker > /dev/null 2>&1 \
  && docker image inspect "tekconnect-server:$TAG" > /dev/null 2>&1 \
  && docker image inspect "tekconnect-backup:$TAG" > /dev/null 2>&1; then
  ok "Image tekconnect-server:$TAG déjà construite : rien à refaire."
else
  if [ "$SOURCE" = build ]; then info "  Construction depuis les sources (compilation Rust : plusieurs minutes)."; fi
  if confirm "Construire l'image maintenant ?"; then
    act dc build
  else
    die "Construction refusée : rien n'a été démarré."
  fi
fi

# The backup container writes as 65532. Root chowns directly; anyone else does it through
# Docker (the user is in the docker group already): no sudo, no password.
if [ "$NEED_CHOWN" = 1 ]; then
  if [ "$(id -u)" = 0 ]; then
    act chown "65532:$(id -g)" "$BDIR"
    act chmod 2750 "$BDIR"
  elif confirm "Donner le dossier $BDIR à l'identifiant 65532 (le conteneur de sauvegarde écrit avec lui, via docker, sans sudo) ?"; then
    act docker run --rm --network none --user 0 --cap-drop ALL --cap-add CHOWN --cap-add FOWNER --cap-add FSETID --entrypoint sh \
      -v "$BDIR:/b" "tekconnect-backup:$TAG" -c "chown 65532:$(id -g) /b && chmod 2750 /b"
  else
    warn "Sans cela, les sauvegardes échoueront : sudo chown 65532:$(id -g) $BDIR"
  fi
fi

if [ "$CURRENT" != "$TAG" ]; then
  if [ "$DRY" = 1 ]; then
    info "  (simulation) deploy/.release : TAG=$TAG PREVIOUS=${CURRENT:-$PREVIOUS}"
  else
    release_set "$TAG" "${CURRENT:-$PREVIOUS}"
    ok "Tag $TAG posé (précédent gardé : ${CURRENT:-$PREVIOUS})"
  fi
fi

# ---------------------------------------------------------------------------------------
step "8. Démarrage"
if confirm "Démarrer TekBoard Server (docker compose up -d) ?"; then
  act dc up -d
else
  die "Démarrage refusé. Pour le faire plus tard : server/tekboard-server restart"
fi

if [ "$DRY" = 1 ]; then
  info "  (simulation) attendrait le healthcheck, puis contrôlerait https://$DOMAIN/healthz, /m/shell.json et le WebSocket."
else
  info "  Attente du healthcheck (jusqu'à 2 minutes)..."
  if wait_healthy 120; then
    ok "Le serveur est « healthy »."
  else
    warn "Le serveur n'est pas « healthy » : server/tekboard-server logs"
    [ -z "${PREVIOUS:-$CURRENT}" ] || warn "Pour revenir à la version précédente : server/tekboard-server rollback"
    exit 1
  fi
  PUBLIC=$(public_host)
  info "  Contrôle de https://$PUBLIC (le certificat peut demander une minute)..."
  HTTPS_OK=0
  for _ in 1 2 3 4 5 6 7 8 9 10 11 12; do
    if [ "$(https_get /healthz)" = ok ]; then HTTPS_OK=1; break; fi
    sleep 5
  done
  if [ "$HTTPS_OK" = 1 ]; then
    ok "https://$PUBLIC/healthz répond."
    WS=$(ws_code)
    if [ "$WS" = 101 ]; then ok "WebSocket /v1/ws : poignée de main acceptée (101)."; else warn "WebSocket /v1/ws : code $WS (101 attendu). Voir : server/tekboard-server doctor"; fi
  else
    warn "https://$PUBLIC ne répond pas encore : DNS pas propagé, ou certificat en cours. Lance : server/tekboard-server doctor"
  fi
fi

# ---------------------------------------------------------------------------------------
step "9. À saisir dans TekBoard"
info "  Réglages > Confidentialité > TekConnect"
if [ "$DRY" = 1 ] || [ "$HTTPS_P" = 443 ]; then PUBLIC=$DOMAIN; else PUBLIC=$DOMAIN:$HTTPS_P; fi
info "    Adresse du serveur : https://$PUBLIC"
if [ "$DRY" = 1 ]; then
  info "    Empreinte de la page du téléphone : (lue sur /m/shell.json une fois le serveur lancé)"
else
  FP=$(shell_fingerprint)
  if [ -n "$FP" ]; then
    info "    Empreinte de la page du téléphone : $FP"
    info "    (TekBoard la compare à la sienne avec « Tester la page servie »)"
  else
    info "    Empreinte de la page du téléphone : indisponible pour l'instant (/m/shell.json ne répond pas)."
  fi
fi
info ""
info "  Administration : server/tekboard-server status | logs | backup | update | doctor"
info "  Rappel : le serveur voit la présence et le graphe d'amis (pas de chiffrement de bout en bout pour eux) ; seules les copies Mobile Sync sont chiffrées. Voir docs/server/TECHNICAL.md."
[ "$DRY" = 1 ] && info "SIMULATION terminée : rien n'a été modifié."
exit 0

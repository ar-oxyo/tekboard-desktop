# shellcheck shell=bash
# Shared by install.sh and tekboard-server (sourced, never run). Messages are in French.
# The caller sets SCRIPT_DIR (the server/ folder) before sourcing this file.

ROOT=$(cd "$SCRIPT_DIR/.." && pwd)
DEPLOY=$ROOT/deploy
ENV_FILE=$DEPLOY/.env
RELEASE_FILE=$DEPLOY/.release
PREBUILT_DIR=$DEPLOY/.prebuilt
YES=${YES:-0}
DRY=${DRY:-0}

if [ -t 2 ]; then
  C_RED=$'\033[31m'; C_GRN=$'\033[32m'; C_YEL=$'\033[33m'; C_DIM=$'\033[2m'; C_OFF=$'\033[0m'
else
  C_RED=''; C_GRN=''; C_YEL=''; C_DIM=''; C_OFF=''
fi

info() { printf '%s\n' "$*" >&2; }
step() { printf '\n%s== %s%s\n' "$C_DIM" "$*" "$C_OFF" >&2; }
ok()   { printf '%s[ok]%s %s\n' "$C_GRN" "$C_OFF" "$*" >&2; }
warn() { printf '%s[!]%s %s\n' "$C_YEL" "$C_OFF" "$*" >&2; }
die()  { printf '%s[erreur]%s %s\n' "$C_RED" "$C_OFF" "$*" >&2; exit 1; }

# Asks a yes/no question (default: no). --yes answers yes; a simulation never asks.
confirm() {
  local answer
  if [ "$DRY" = 1 ]; then info "  (simulation) $1"; return 0; fi
  if [ "$YES" = 1 ]; then info "$1 : oui (--yes)"; return 0; fi
  printf '%s [o/N] ' "$1" >&2
  read -r answer || answer=''
  case $answer in o | O | oui | Oui | OUI | y | Y | yes) return 0 ;; *) return 1 ;; esac
}

# ask "question" "default": prints the answer; with --yes (or no input), the default.
ask() {
  local answer=''
  if [ "$YES" = 1 ]; then
    [ -n "${2:-}" ] || die "Valeur manquante : $1 (donne-la par une option, voir --help)"
    printf '%s' "$2"; return 0
  fi
  if [ -n "${2:-}" ]; then printf '%s [%s] ' "$1" "$2" >&2; else printf '%s ' "$1" >&2; fi
  read -r answer || answer=''
  printf '%s' "${answer:-${2:-}}"
}

# Runs a command, or only shows it in a simulation.
act() {
  if [ "$DRY" = 1 ]; then info "  (simulation) $*"; return 0; fi
  "$@"
}

# env_get KEY: the value in deploy/.env (last assignment, quotes removed), empty if absent.
env_get() {
  [ -f "$ENV_FILE" ] || return 0
  sed -n "s/^$1=//p" "$ENV_FILE" | tail -n 1 | sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'\$/\1/"
}

env_has() { [ -f "$ENV_FILE" ] && grep -q "^$1=" "$ENV_FILE"; }

# Release state (deploy/.release): TAG and PREVIOUS, read by grep, never sourced.
release_get() {
  [ -f "$RELEASE_FILE" ] || return 0
  sed -n "s/^$1=//p" "$RELEASE_FILE" | tail -n 1
}

release_set() { # release_set TAG PREVIOUS
  local tmp="$RELEASE_FILE.tmp"
  printf 'TAG=%s\nPREVIOUS=%s\n' "$1" "$2" > "$tmp"
  mv "$tmp" "$RELEASE_FILE"
}

# Points docker compose at the current tag (and the prebuilt binary, when there is one).
load_release() {
  local tag
  tag=$(release_get TAG)
  if [ -n "$tag" ]; then export TEKCONNECT_TAG=$tag; fi
  if [ -f "$PREBUILT_DIR/tekconnect-server" ]; then export TEKCONNECT_SERVER_SOURCE=prebuilt; fi
}

dc() { docker compose --project-directory "$DEPLOY" -f "$DEPLOY/compose.yaml" "$@"; }

# A version tag that changes with the sources (and so is stable when nothing changed).
compute_tag() { # compute_tag [prebuilt-binary]
  local version sum
  version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$ROOT/server/Cargo.toml" | head -n 1)
  version=${version:-0}
  if [ -n "${1:-}" ]; then
    # The binary, plus everything else that goes into the images (phone page, Dockerfiles, backup script).
    sum=$({ sha256sum "$1"; (cd "$ROOT" && find mobile/src mobile/package.json mobile/package-lock.json deploy/Dockerfile deploy/backup -type f -print0 2> /dev/null \
      | sort -z | xargs -0 sha256sum 2> /dev/null); } | sha256sum | cut -c1-7)
    printf 'v%s-pre%s' "$version" "$sum"
    return 0
  fi
  sum=$(cd "$ROOT" && find server/src server/Cargo.toml server/Cargo.lock mobile/src mobile/package.json mobile/package-lock.json deploy/Dockerfile deploy/backup -type f -print0 2> /dev/null \
    | sort -z | xargs -0 sha256sum 2> /dev/null | sha256sum | cut -c1-7)
  printf 'v%s-%s' "$version" "$sum"
}

# prune_images: removes the tekconnect images of versions older than TAG and PREVIOUS
# (each update leaves two images behind; the disk of a small VPS is not for old ones).
prune_images() {
  local cur prev img
  cur=$(release_get TAG)
  prev=$(release_get PREVIOUS)
  while IFS= read -r img; do
    case $img in
      *":$cur" | *":$prev") ;;
      *) docker rmi "$img" > /dev/null 2>&1 || true ;;
    esac
  done < <(docker image ls --format '{{.Repository}}:{{.Tag}}' | grep -E '^tekconnect-(server|backup):' || true)
}

# Waits until the tekconnect container reports "healthy" (seconds).
wait_healthy() {
  local limit=${1:-120} waited=0 cid state
  while [ "$waited" -lt "$limit" ]; do
    cid=$(dc ps -q tekconnect 2> /dev/null || true)
    if [ -n "$cid" ]; then
      state=$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "$cid" 2> /dev/null || true)
      [ "$state" = healthy ] && return 0
    fi
    sleep 2
    waited=$((waited + 2))
  done
  return 1
}

# The published ports (80 and 443 unless deploy/.env says otherwise, for a local try).
http_port() { local p; p=$(env_get TEKCONNECT_HTTP_PORT); printf '%s' "${p:-80}"; }
https_port() { local p; p=$(env_get TEKCONNECT_HTTPS_PORT); printf '%s' "${p:-443}"; }

# The public host as curl writes it: the domain, plus :port when HTTPS is not on 443.
public_host() {
  local port
  port=$(https_port)
  if [ "$port" = 443 ]; then env_get TEKCONNECT_DOMAIN; else printf '%s:%s' "$(env_get TEKCONNECT_DOMAIN)" "$port"; fi
}

# curl options for the public address (Caddy's own CA is not trusted by this machine).
curl_tls_opts() {
  if [ "$(env_get TEKCONNECT_TLS_MODE)" = internal ]; then printf '%s' '--insecure'; fi
}

# https_get PATH: the body of https://<domain>PATH, empty on failure.
https_get() {
  local host opts
  host=$(public_host)
  opts=$(curl_tls_opts)
  # shellcheck disable=SC2086 # opts is empty or one option
  curl -fsS --max-time 8 $opts "https://$host$1" 2> /dev/null || true
}

# ws_code: the HTTP status of a WebSocket handshake on /v1/ws (101 when it goes through).
# HTTP/1.1 is forced: curl would negotiate HTTP/2 with Caddy, where this Upgrade is refused (400).
ws_code() {
  local host opts code
  host=$(public_host)
  opts=$(curl_tls_opts)
  # shellcheck disable=SC2086 # opts is empty or one option
  code=$(curl -sS -o /dev/null -w '%{http_code}' --max-time 4 --http1.1 $opts \
    -H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13' \
    -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' "https://$host/v1/ws" 2> /dev/null || true)
  printf '%s' "${code:-000}"
}

# The fingerprint of the phone's page, from /m/shell.json (empty when not served).
shell_fingerprint() {
  https_get /m/shell.json | grep -o '"sha256": *"[0-9a-f]\{64\}"' | head -n 1 | grep -o '[0-9a-f]\{64\}' || true
}

public_ip() {
  curl -4 -fsS --max-time 5 https://api.ipify.org 2> /dev/null || true
}

domain_ips() {
  getent ahostsv4 "$1" 2> /dev/null | awk '{print $1}' | sort -u || true
}

# dns_report DOMAIN: warns when the name does not point to this server; never fails.
dns_report() {
  local domain=$1 mine theirs
  case $domain in localhost | *.localhost | 127.* ) info "  Domaine local : pas de contrôle DNS."; return 0 ;; esac
  theirs=$(domain_ips "$domain" | tr '\n' ' ')
  mine=$(public_ip)
  if [ -z "$theirs" ]; then
    warn "Le nom $domain ne se résout pas encore. Crée l'enregistrement A (et AAAA) vers ce serveur : sans lui, le certificat ne sera pas obtenu."
  elif [ -z "$mine" ]; then
    warn "L'adresse publique de ce serveur est introuvable (pas d'accès Internet ?). $domain pointe vers : $theirs"
  elif printf '%s' "$theirs" | grep -qw "$mine"; then
    ok "DNS : $domain pointe vers ce serveur ($mine)."
  else
    warn "DNS : $domain pointe vers $theirs, mais ce serveur est $mine. Corrige l'enregistrement (ou ignore si un proxy est devant)."
  fi
}

# Age of the newest backup in the host folder, in hours (empty when none).
last_backup_hours() {
  local dir newest now mtime
  dir=$(env_get BACKUP_HOST_DIR)
  dir=${dir:-./backups}
  case $dir in /*) ;; *) dir=$DEPLOY/${dir#./} ;; esac
  [ -d "$dir" ] || return 0
  newest=$(find "$dir" -maxdepth 1 -name 'tekconnect-*.db.age' -type f -printf '%T@\n' 2> /dev/null | sort -n | tail -n 1)
  [ -n "$newest" ] || return 0
  now=$(date +%s)
  mtime=${newest%.*}
  printf '%s' $(((now - mtime) / 3600))
}

backup_dir() {
  local dir
  dir=$(env_get BACKUP_HOST_DIR)
  dir=${dir:-./backups}
  case $dir in /*) printf '%s' "$dir" ;; *) printf '%s' "$DEPLOY/${dir#./}" ;; esac
}

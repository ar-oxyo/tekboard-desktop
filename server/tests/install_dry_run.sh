#!/usr/bin/env bash
# Tests install.sh and tekboard-server in a temporary folder, with fake docker, age, curl...
# at the front of the PATH: nothing real is started, nothing is written outside the folder.
#   server/tests/install_dry_run.sh
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SRC=$(cd "$HERE/../.." && pwd)
T=$(mktemp -d)
trap 'rm -rf -- "$T"' EXIT

FAILS=0
pass() { printf 'ok   %s\n' "$1"; }
fail() { printf 'FAIL %s\n' "$1"; FAILS=$((FAILS + 1)); }
check() { # check "label" command...
  local label=$1
  shift
  if "$@" > /dev/null 2>&1; then pass "$label"; else fail "$label"; fi
}
refuse() { # refuse "label" command... : must fail
  local label=$1
  shift
  if "$@" > /dev/null 2>&1; then fail "$label"; else pass "$label"; fi
}

# --- fake commands --------------------------------------------------------------------
mkdir -p "$T/bin" "$T/state"
export FAKE_LOG=$T/docker.log FAKE_STATE=$T/state
: > "$FAKE_LOG"

cat > "$T/bin/docker" << 'EOF'
#!/usr/bin/env bash
echo "docker $*" >> "$FAKE_LOG"
case $1 in
  info | version | rmi | run) exit 0 ;;
  inspect) echo healthy; exit 0 ;;
  image)
    case $2 in
      inspect) grep -qx "$3" "$FAKE_STATE/images" 2> /dev/null; exit $? ;;
      ls) cat "$FAKE_STATE/images" 2> /dev/null || true; exit 0 ;;
    esac ;;
  compose)
    shift
    while [ $# -gt 0 ]; do
      case $1 in --project-directory | -f) shift 2 ;; *) break ;; esac
    done
    sub=$1
    shift
    case $sub in
      version) echo 2.29.0 ;;
      ps) if [ "${1:-}" = -q ] && [ -f "$FAKE_STATE/up" ]; then echo "cid-${2:-all}"; fi ;;
      build) printf 'tekconnect-server:%s\ntekconnect-backup:%s\n' "$TEKCONNECT_TAG" "$TEKCONNECT_TAG" >> "$FAKE_STATE/images" ;;
      up) : > "$FAKE_STATE/up" ;;
    esac ;;
esac
exit 0
EOF
cat > "$T/bin/age" << 'EOF'
#!/usr/bin/env bash
exit 0
EOF
cat > "$T/bin/age-keygen" << 'EOF'
#!/usr/bin/env bash
case $1 in
  -o) echo "AGE-SECRET-KEY-FAKE" > "$2"; echo "Public key: age1fakefakefakefakefakefakefakefakefakefakefakefakefakefake" >&2 ;;
  -y) echo "age1fakefakefakefakefakefakefakefakefakefakefakefakefakefake" ;;
esac
EOF
cat > "$T/bin/sudo" << 'EOF'
#!/usr/bin/env bash
echo "sudo $*" >> "$FAKE_LOG"
EOF
cat > "$T/bin/ss" << 'EOF'
#!/usr/bin/env bash
echo "State Recv-Q Send-Q Local-Address:Port Peer-Address:Port"
EOF
cat > "$T/bin/getent" << 'EOF'
#!/usr/bin/env bash
echo "203.0.113.9 STREAM $2"
EOF
cat > "$T/bin/curl" << 'EOF'
#!/usr/bin/env bash
case "$*" in
  *api.ipify.org*) echo 203.0.113.9 ;;
  *-w*) printf 101 ;;
  *shell.json*) printf '{"files":{},"sha256":"%s","version":"0.1"}' "$(printf 'ab%.0s' {1..32})" ;;
  *healthz*) echo ok ;;
esac
EOF
chmod +x "$T/bin/"*
export PATH="$T/bin:$PATH"
export HOME=$T/home
mkdir -p "$HOME"

# --- a fresh copy of the repository files the scripts use ----------------------------------
new_repo() { # new_repo NAME: prints the path
  local r=$T/$1
  mkdir -p "$r/server/src" "$r/deploy"
  cp -R "$SRC/server/install.sh" "$SRC/server/tekboard-server" "$SRC/server/lib" "$r/server/"
  cp "$SRC/server/Cargo.toml" "$r/server/"
  echo 'fn main() {}' > "$r/server/src/main.rs"
  cp -R "$SRC/deploy/." "$r/deploy/"
  printf '%s' "$r"
}
tree_sum() { (cd "$1" && find . -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum); }
docker_log_has() { grep -q -- "$1" "$FAKE_LOG"; }
INSTALL_ARGS=(--yes --domain tekboard.example.org --contact admin@example.org --mode personal)

# --- 1. first install ------------------------------------------------------------------------
R=$(new_repo r1)
KEYS=$T/keys1
: > "$FAKE_LOG"
OUT=$("$R/server/install.sh" "${INSTALL_ARGS[@]}" --key-dir "$KEYS" 2>&1) || { echo "$OUT"; fail "first install exits 0"; }
check "1. .env created" test -f "$R/deploy/.env"
check "1. .env is 0600" test "$(stat -c %a "$R/deploy/.env")" = 600
check "1. domain written" grep -qx 'TEKCONNECT_DOMAIN=tekboard.example.org' "$R/deploy/.env"
check "1. contact written" grep -qx 'TEKCONNECT_CONTACT=admin@example.org' "$R/deploy/.env"
check "1. age public key written" grep -q '^AGE_RECIPIENT=age1fake' "$R/deploy/.env"
check "1. private key exists, 0600" test "$(stat -c %a "$KEYS/backup-age.key")" = 600
refuse "1. private key is not inside deploy/" test -e "$R/deploy/backup-age.key"
check "1. release tag set" grep -q '^TAG=v' "$R/deploy/.release"
check "1. image built" docker_log_has ' build'
check "1. compose up -d" docker_log_has ' up -d'
check "1. server address printed" grep -q 'https://tekboard.example.org' <<< "$OUT"
check "1. fingerprint printed" grep -q 'abababab' <<< "$OUT"
check "1. no firewall or ssh command run" bash -c "! grep -Eq 'ufw|iptables|sshd|systemctl' '$FAKE_LOG'"

# --- 2. second run: nothing overwritten ---------------------------------------------------------
SUM_ENV=$(sha256sum "$R/deploy/.env")
SUM_KEY=$(sha256sum "$KEYS/backup-age.key")
SUM_REL=$(sha256sum "$R/deploy/.release")
: > "$FAKE_LOG"
"$R/server/install.sh" "${INSTALL_ARGS[@]}" --key-dir "$KEYS" > /dev/null 2>&1 || fail "2. second run exits 0"
check "2. .env unchanged" test "$(sha256sum "$R/deploy/.env")" = "$SUM_ENV"
check "2. private key unchanged" test "$(sha256sum "$KEYS/backup-age.key")" = "$SUM_KEY"
check "2. release unchanged" test "$(sha256sum "$R/deploy/.release")" = "$SUM_REL"
refuse "2. no rebuild" docker_log_has ' build'

# --- 3. existing .env is completed, never rewritten -------------------------------------------------
R3=$(new_repo r3)
cat > "$R3/deploy/.env" << 'EOF'
# my own notes
TEKCONNECT_DOMAIN=mine.example.net
TEKCONNECT_TLS_MODE=auto
AGE_RECIPIENT=age1mymymymymymymymymymymymymymymymymymymymymymymymymymymymymy
BACKUP_KEEP_DAYS=30
EOF
chmod 644 "$R3/deploy/.env"
: > "$FAKE_LOG"
"$R3/server/install.sh" "${INSTALL_ARGS[@]}" --key-dir "$T/keys3" > /dev/null 2>&1 || fail "3. install exits 0"
check "3. comment kept" grep -qx '# my own notes' "$R3/deploy/.env"
check "3. domain kept (flag ignored)" grep -qx 'TEKCONNECT_DOMAIN=mine.example.net' "$R3/deploy/.env"
check "3. custom value kept" grep -qx 'BACKUP_KEEP_DAYS=30' "$R3/deploy/.env"
check "3. own age key kept" grep -q '^AGE_RECIPIENT=age1mymy' "$R3/deploy/.env"
check "3. missing contact added" grep -qx 'TEKCONNECT_CONTACT=admin@example.org' "$R3/deploy/.env"
check "3. missing mode added" grep -qx 'TEKBOARD_MODE=personal' "$R3/deploy/.env"
check "3. no key generated (one was given)" test ! -e "$T/keys3/backup-age.key"
check "3. made 0600" test "$(stat -c %a "$R3/deploy/.env")" = 600

# --- 4. dry run changes nothing ---------------------------------------------------------------------
R4=$(new_repo r4)
BEFORE=$(tree_sum "$R4")
: > "$FAKE_LOG"
"$R4/server/install.sh" --dry-run "${INSTALL_ARGS[@]}" --key-dir "$T/keys4" > "$T/dry.out" 2>&1 || { cat "$T/dry.out"; fail "4. dry run exits 0"; }
check "4. tree unchanged" test "$(tree_sum "$R4")" = "$BEFORE"
refuse "4. no .env" test -e "$R4/deploy/.env"
refuse "4. no key" test -e "$T/keys4"
refuse "4. no .release" test -e "$R4/deploy/.release"
refuse "4. no build or up" bash -c "grep -Eq ' build| up ' '$FAKE_LOG'"
check "4. says simulation" grep -q 'SIMULATION' "$T/dry.out"

# --- 5. purge needs the typed domain --------------------------------------------------------------------
: > "$FAKE_LOG"
refuse "5. purge without input is refused" bash -c "'$R/server/tekboard-server' uninstall --purge < /dev/null"
refuse "5. purge with --yes alone is refused" bash -c "'$R/server/tekboard-server' --yes uninstall --purge < /dev/null"
refuse "5. wrong domain is refused" bash -c "echo wrong.example.org | '$R/server/tekboard-server' uninstall --purge"
refuse "5. nothing was torn down" bash -c "grep -Eq ' down| rmi' '$FAKE_LOG'"
printf 'tekboard.example.org\nsupprimer les données\n' | "$R/server/tekboard-server" uninstall --purge > /dev/null 2>&1 || fail "5. purge with both confirmations"
check "5. both confirmations: down -v" docker_log_has 'down -v'

# --- 6. plain uninstall keeps the volumes ------------------------------------------------------------------
: > "$FAKE_LOG"
"$R3/server/tekboard-server" --yes uninstall > /dev/null 2>&1 || fail "6. uninstall exits 0"
check "6. down without -v" docker_log_has ' down '
refuse "6. volumes kept" docker_log_has 'down -v'

# --- 7. custom ports are written, defaults leave .env without them ----------------------------------
check "7. default install has no port keys" bash -c "! grep -q '^TEKCONNECT_HTTPS_PORT' '$R/deploy/.env'"
R7=$(new_repo r7)
TEKCONNECT_HTTP_PORT=18080 TEKCONNECT_HTTPS_PORT=18443 "$R7/server/install.sh" "${INSTALL_ARGS[@]}" --key-dir "$T/keys7" > /dev/null 2>&1 || fail "7. install with custom ports"
check "7. http port written" grep -qx 'TEKCONNECT_HTTP_PORT=18080' "$R7/deploy/.env"
check "7. https port written" grep -qx 'TEKCONNECT_HTTPS_PORT=18443' "$R7/deploy/.env"

printf '\n%s failure(s)\n' "$FAILS"
[ "$FAILS" -eq 0 ]

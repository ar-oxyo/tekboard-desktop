#!/usr/bin/env bash
# TekBoard Dev and TekBoard Release from the same sources (see docs/WORKFLOW.md).
#
#   scripts/channel.sh dev            run TekBoard Dev with hot reload (Vite on port 1421)
#   scripts/channel.sh build-dev      compile TekBoard Dev (no package)
#   scripts/channel.sh install-dev    compile, then install it in the applications menu (Linux)
#   scripts/channel.sh uninstall-dev  remove the Dev launcher and binary (its data is kept)
#   scripts/channel.sh seed-dev       copy TekBoard's data into Dev once (read-only on the original)
#   scripts/channel.sh build-release  compile and package TekBoard (deb, AppImage; NSIS on Windows)
#   scripts/channel.sh check          typecheck, front tests, Rust tests (release and Dev), build
#
# Dev = `channel-dev` feature (experiments compiled in) + tauri.dev.conf.json (identifier
# dev.tekboard.dev, its own folders, single instance, LAN service and links, no updater).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -d "$HOME/.cargo/bin" ] && export PATH="$HOME/.cargo/bin:$PATH"

DEV_CONF="src-tauri/tauri.dev.conf.json"
DEV_ID=dev.tekboard.dev
OPT=${TEKBOARD_DEV_OPT:-$HOME/.local/opt/tekboard-dev}
APPS=${XDG_DATA_HOME:-$HOME/.local/share}/applications
TARGET=${CARGO_TARGET_DIR:-src-tauri/target}

tauri() { ./scripts/tauri.sh "$@"; }

case "${1:-}" in
  dev)
    shift
    tauri dev --config "$DEV_CONF" --features channel-dev "$@"
    ;;
  build-dev)
    shift
    tauri build --no-bundle --config "$DEV_CONF" --features channel-dev "$@"
    echo "TekBoard Dev : $TARGET/release/tekboard-dev"
    ;;
  install-dev)
    [ "$(uname -s)" = Linux ] || { echo "install-dev : Linux seulement (ailleurs, lance build-dev)" >&2; exit 2; }
    "$0" build-dev
    mkdir -p "$OPT" "$APPS"
    install -m 0755 "$TARGET/release/tekboard-dev" "$OPT/tekboard-dev"
    install -m 0644 src-tauri/icons/dev/icon.png "$OPT/icon.png"
    echo "$(git rev-parse --abbrev-ref HEAD) @ $(git rev-parse --short HEAD), $(date '+%d/%m %H:%M')" >"$OPT/BUILD"
    cat >"$APPS/$DEV_ID.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=TekBoard Dev
Comment=TekBoard, version de développement (données séparées)
Exec=$OPT/tekboard-dev %u
Icon=$OPT/icon.png
Terminal=false
Categories=Development;Education;
StartupWMClass=tekboard-dev
MimeType=x-scheme-handler/tekboard-dev;
EOF
    update-desktop-database -q "$APPS" 2>/dev/null || true
    echo "TekBoard Dev installé : $OPT ($(cat "$OPT/BUILD")). Menu Applications : « TekBoard Dev »."
    ;;
  uninstall-dev)
    rm -f "$APPS/$DEV_ID.desktop"
    rm -rf -- "$OPT"
    update-desktop-database -q "$APPS" 2>/dev/null || true
    echo "Lanceur et binaire retirés. Données gardées : ~/.local/share/$DEV_ID"
    ;;
  seed-dev)
    src=${XDG_DATA_HOME:-$HOME/.local/share}/dev.tekboard.app
    dst=${XDG_DATA_HOME:-$HOME/.local/share}/$DEV_ID
    python3 -I scripts/dev-seed.py "$src" "$dst"
    echo "Données copiées dans $dst (l'original n'a pas été modifié)."
    ;;
  build-release)
    shift
    tauri build "$@"
    ;;
  check)
    npm run typecheck
    npx vitest run --maxWorkers="${VITEST_WORKERS:-2}"
    tauri cargo test
    tauri cargo test --features channel-dev
    npm run build
    if [ -d server ]; then (cd server && cargo test); fi
    if [ -d mobile/node_modules ]; then (cd mobile && npx vitest run --maxWorkers="${VITEST_WORKERS:-2}"); fi
    echo "Tout est vert."
    ;;
  *)
    sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac

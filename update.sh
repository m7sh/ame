#!/usr/bin/env bash
#
# update.sh — self-updater for ame (desktop music player based on BitChord-PC, GPL-3.0)
#
set -euo pipefail

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
    BOLD="\033[1m"; DIM="\033[2m"; RESET="\033[0m"
    GREEN="\033[32m"; YELLOW="\033[33m"; CYAN="\033[36m"; RED="\033[31m"
else
    BOLD=""; DIM=""; RESET=""; GREEN=""; YELLOW=""; CYAN=""; RED=""
fi

log_title()   { printf "${BOLD}${CYAN}▸─ %s ─────────────────────────◂${RESET}\n\n" "$*"; }
log_step()    { printf "  ${CYAN}▸${RESET} %s\n" "$*"; }
log_success() { printf "  ${GREEN}✓${RESET} %s\n" "$*"; }
log_info()    { printf "  ${CYAN}ℹ${RESET} %s\n" "$*"; }
log_warn()    { printf "  ${YELLOW}!${RESET} %s\n" "$*"; }
log_error()   { printf "  ${RED}✗${RESET} %s\n" "$*"; }

CHECK_ONLY=false
FORCE=false

while [ $# -gt 0 ]; do
    case "$1" in
        --check) CHECK_ONLY=true; shift ;;
        --force) FORCE=true; shift ;;
        -y|--yes) shift ;;
        -h|--help)
            printf "Usage: ame --update [--check] [--force]\n"
            exit 0
            ;;
        *) log_error "Unknown option: $1"; exit 1 ;;
    esac
done

SOURCE="${BASH_SOURCE[0]:-}"
while [ -h "$SOURCE" ]; do
    DIR="$(cd -P "$(dirname "$SOURCE")" && pwd)"
    SOURCE="$(readlink "$SOURCE")"
    [[ $SOURCE != /* ]] && SOURCE="$DIR/$SOURCE"
done
DIR="$(cd -P "$(dirname "$SOURCE")" && pwd)"

log_title "ame updater"
cd "$DIR"

CURRENT_BRANCH="$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo "master")"
CURRENT_HASH="$(git rev-parse --short HEAD 2>/dev/null || echo "unknown")"

log_step "Checking for updates on branch '${CURRENT_BRANCH}'..."
git fetch origin "$CURRENT_BRANCH" --quiet 2>/dev/null || git fetch origin --quiet
UPSTREAM="origin/$CURRENT_BRANCH"

LOCAL_FULL="$(git rev-parse HEAD)"
REMOTE_FULL="$(git rev-parse "$UPSTREAM")"
REMOTE_HASH="$(git rev-parse --short "$UPSTREAM")"
BEHIND_COUNT="$(git rev-list --count HEAD.."$UPSTREAM" 2>/dev/null || echo "0")"

if [ "$CHECK_ONLY" = true ]; then
    if [ "$BEHIND_COUNT" -gt 0 ]; then
        log_info "Update available! (${CURRENT_HASH} -> ${REMOTE_HASH}, ${BEHIND_COUNT} commit(s))"
    else
        log_success "ame is already up to date (${CURRENT_HASH})."
    fi
    exit 0
fi

if [ "$LOCAL_FULL" = "$REMOTE_FULL" ] && [ "$FORCE" = false ]; then
    log_success "ame is already up to date (${CURRENT_HASH})."
    exit 0
fi

STASHED=false
if ! git diff-index --quiet HEAD -- 2>/dev/null; then
    log_warn "Stashing local modifications..."
    git stash push -m "ame-auto-stash-$(date +%s)" --quiet
    STASHED=true
fi

log_step "Pulling updates..."
git merge --ff-only "$UPSTREAM" --quiet 2>/dev/null || git pull origin "$CURRENT_BRANCH" --quiet
NEW_HASH="$(git rev-parse --short HEAD)"
log_success "Updated to ${NEW_HASH}."

if [ "$STASHED" = true ]; then
    git stash pop --quiet 2>/dev/null || log_warn "Could not auto-pop stash; retained."
fi

if command -v pnpm >/dev/null 2>&1; then
    PNPM=(pnpm)
elif command -v npx >/dev/null 2>&1; then
    log_warn "pnpm not found on PATH; using npx pnpm@12.11.2."
    PNPM=(npx --yes pnpm@12.11.2)
else
    log_error "pnpm (or npm/npx) is required to install and build ame. Install with: npm i -g pnpm"
    exit 1
fi

log_step "Installing dependencies (pnpm)..."
"${PNPM[@]}" install --no-frozen-lockfile

if [ ! -f "$DIR/desktop/node_modules/electron/dist/electron" ] && [ -f "$DIR/desktop/node_modules/electron/install.js" ]; then
    log_step "Downloading Electron runtime binary..."
    node "$DIR/desktop/node_modules/electron/install.js"
fi

log_step "Building ame desktop app (renderer + Electron main)..."
"${PNPM[@]}" --filter @bitchord/desktop build:app
log_success "Built desktop/renderer and desktop/out."

if [ -f "$DIR/assets/ame.svg" ]; then
    mkdir -p "$HOME/.local/share/icons/hicolor/scalable/apps"
    cp "$DIR/assets/ame.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/ame.svg"
fi
if [ -f "$DIR/desktop/build/icon.png" ]; then
    mkdir -p "$HOME/.local/share/icons/hicolor/512x512/apps"
    cp "$DIR/desktop/build/icon.png" "$HOME/.local/share/icons/hicolor/512x512/apps/ame.png"
fi
if [ -f "$DIR/assets/ame.desktop" ]; then
    mkdir -p "$HOME/.local/share/applications"
    cp "$DIR/assets/ame.desktop" "$HOME/.local/share/applications/ame.desktop"
fi
gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true

printf "\n${BOLD}${GREEN}ame has been successfully updated!${RESET}\n\n"

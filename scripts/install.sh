#!/bin/sh
# One-run installer for rfiles: detects Linux (Wayland/X11) or Windows and
# builds/installs the matching cargo feature.
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO_DIR=$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)

usage() {
    cat <<'EOF'
Usage: scripts/install.sh [--backend wayland|x11|win32] [--dry-run]

Detects the current platform and installs rfiles with cargo:
  Linux  -> wayland when WAYLAND_DISPLAY/XDG_SESSION_TYPE=wayland
            x11 otherwise when DISPLAY/XDG_SESSION_TYPE=x11
  Windows (Git Bash/MSYS/Cygwin) -> win32

Use --backend to override automatic detection and --dry-run to only print
the detected backend and cargo command.
EOF
}

BACKEND=
DRY_RUN=0
while [ "$#" -gt 0 ]; do
    case "$1" in
        --backend)
            [ "$#" -ge 2 ] || { echo "install: --backend needs a value" >&2; exit 2; }
            BACKEND=$2
            shift 2
            ;;
        --backend=*)
            BACKEND=${1#--backend=}
            shift
            ;;
        --dry-run)
            DRY_RUN=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "install: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

case "$BACKEND" in
    ''|wayland|x11|win32) ;;
    *) echo "install: invalid backend '$BACKEND' (expected wayland, x11 or win32)" >&2; exit 2 ;;
esac

UNAME=$(uname -s 2>/dev/null || echo unknown)
case "$UNAME" in
    Linux*)
        OS=linux
        if [ -z "$BACKEND" ]; then
            if [ -n "${WAYLAND_DISPLAY:-}" ] || [ "${XDG_SESSION_TYPE:-}" = "wayland" ]; then
                BACKEND=wayland
            elif [ -n "${DISPLAY:-}" ] || [ "${XDG_SESSION_TYPE:-}" = "x11" ]; then
                BACKEND=x11
            else
                echo "install: could not detect a Wayland or X11 session." >&2
                echo "install: set WAYLAND_DISPLAY/DISPLAY or pass --backend wayland|x11" >&2
                exit 1
            fi
        fi
        case "$BACKEND" in
            wayland|x11) ;;
            *) echo "install: backend '$BACKEND' is not valid on Linux" >&2; exit 2 ;;
        esac
        ;;
    MINGW*|MSYS*|CYGWIN*)
        OS=windows
        if [ -z "$BACKEND" ]; then
            BACKEND=win32
        elif [ "$BACKEND" != "win32" ]; then
            echo "install: backend '$BACKEND' is not valid on Windows (use win32)" >&2
            exit 2
        fi
        ;;
    *)
        echo "install: unsupported platform '$UNAME' (rfiles supports Linux and Windows)" >&2
        exit 1
        ;;
esac

if ! command -v cargo >/dev/null 2>&1; then
    echo "install: cargo was not found. Install Rust from https://rustup.rs and rerun." >&2
    exit 1
fi

set -- install --path "$REPO_DIR" --locked --force
case "$BACKEND" in
    wayland) ;;
    x11) set -- "$@" --no-default-features --features x11 ;;
    win32) set -- "$@" --no-default-features --features win32 ;;
esac

echo "install: detected OS=$OS backend=$BACKEND"
if [ "$DRY_RUN" -eq 1 ]; then
    echo "install: cargo $*"
    exit 0
fi

cargo "$@"

if [ -n "${CARGO_INSTALL_ROOT:-}" ]; then
    BIN="${CARGO_INSTALL_ROOT%/}/bin/rfiles"
elif [ -n "${CARGO_HOME:-}" ]; then
    BIN="${CARGO_HOME%/}/bin/rfiles"
else
    BIN="${HOME}/.cargo/bin/rfiles"
fi
if [ "$OS" = "windows" ] && [ -f "${BIN}.exe" ]; then
    BIN="${BIN}.exe"
fi
if [ -f "$BIN" ]; then
    echo "install: installed $BIN"
else
    echo "install: cargo finished; check cargo's bin directory for rfiles"
fi

#!/bin/sh
# Install rfiles as the xdg-desktop-portal FileChooser backend used by
# browsers such as Firefox for upload/open dialogs.
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO_DIR=$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)

BIN=${1:-}
if [ -z "$BIN" ]; then
    BIN=$(command -v rfiles || true)
fi
if [ -z "$BIN" ] || [ ! -x "$BIN" ]; then
    echo "install-portal: rfiles binary not found; pass its path as the first argument" >&2
    exit 1
fi
BIN=$(readlink -f "$BIN")

XDG_DATA_HOME=${XDG_DATA_HOME:-"$HOME/.local/share"}
XDG_CONFIG_HOME=${XDG_CONFIG_HOME:-"$HOME/.config"}

if [ "$(id -u)" -eq 0 ]; then
    PORTAL_DIR=/usr/share/xdg-desktop-portal/portals
    DBUS_SERVICE_DIR=/usr/share/dbus-1/services
    CONF_DIR=/etc/xdg-desktop-portal
    SCOPE=system
else
    PORTAL_DIR="$XDG_DATA_HOME/xdg-desktop-portal/portals"
    DBUS_SERVICE_DIR="$XDG_DATA_HOME/dbus-1/services"
    CONF_DIR="$XDG_CONFIG_HOME/xdg-desktop-portal"
    SCOPE=user
fi

DESKTOP=$(printf '%s' "${XDG_CURRENT_DESKTOP:-}" | cut -d: -f1 | tr '[:upper:]' '[:lower:]')
case "$DESKTOP" in
    kde) DEFAULT_BACKEND=kde ;;
    wlroots|sway|hyprland|river|wayfire) DEFAULT_BACKEND=wlr ;;
    *) DEFAULT_BACKEND="gnome;gtk" ;;
esac

mkdir -p "$PORTAL_DIR" "$DBUS_SERVICE_DIR" "$CONF_DIR"
cp "$REPO_DIR/portal/rfiles.portal" "$PORTAL_DIR/rfiles.portal"

cat > "$DBUS_SERVICE_DIR/org.freedesktop.impl.portal.desktop.rfiles.service" <<EOF
[D-BUS Service]
Name=org.freedesktop.impl.portal.desktop.rfiles
Exec=$BIN --portal
EOF

CONF="$CONF_DIR/portals.conf"
if [ ! -f "$CONF" ]; then
    cat > "$CONF" <<EOF
[preferred]
default=$DEFAULT_BACKEND
org.freedesktop.impl.portal.FileChooser=rfiles
EOF
else
    tmp="$CONF.tmp.$$"
    awk '
        BEGIN { in_preferred = 0; inserted = 0 }
        /^\[preferred\]/ {
            in_preferred = 1
            print
            if (!inserted) {
                print "org.freedesktop.impl.portal.FileChooser=rfiles"
                inserted = 1
            }
            next
        }
        /^\[/ {
            in_preferred = 0
        }
        /^org\.freedesktop\.impl\.portal\.FileChooser=/ {
            next
        }
        { print }
        END {
            if (!inserted) {
                print "[preferred]"
                print "org.freedesktop.impl.portal.FileChooser=rfiles"
            }
        }
    ' "$CONF" > "$tmp"
    mv "$tmp" "$CONF"
fi

# The Forge GNOME extension tiles every new window by default. Mark the
# picker as floating so GNOME keeps it at its compact size and centered.
FORGE_CONF="$XDG_CONFIG_HOME/forge/config/windows.json"
FORGE_DEFAULT="$HOME/.local/share/gnome-shell/extensions/forge@jmmaranan.com/config/windows.json"
if command -v python3 >/dev/null 2>&1; then
    if [ ! -f "$FORGE_CONF" ] && [ -f "$FORGE_DEFAULT" ]; then
        mkdir -p "$(dirname "$FORGE_CONF")"
        cp "$FORGE_DEFAULT" "$FORGE_CONF"
    fi
    if [ -f "$FORGE_CONF" ]; then
        python3 - "$FORGE_CONF" <<'PY'
import json, sys
path = sys.argv[1]
with open(path, encoding="utf-8") as handle:
    data = json.load(handle)
overrides = data.setdefault("overrides", [])
if not any(item.get("wmClass") == "org.rgui.filepicker" for item in overrides):
    overrides.append({"wmClass": "org.rgui.filepicker", "mode": "float"})
with open(path, "w", encoding="utf-8") as handle:
    json.dump(data, handle, indent=4)
    handle.write("\n")
PY
        FORGE_SCHEMA="$HOME/.local/share/gnome-shell/extensions/forge@jmmaranan.com/schemas"
        if [ -d "$FORGE_SCHEMA" ]; then
            gsettings --schemadir "$FORGE_SCHEMA" set \
                org.gnome.shell.extensions.forge window-overrides-reload-trigger \
                "$(date +%s)" >/dev/null 2>&1 || true
        fi
    fi
fi

# Ask Firefox to use the xdg-desktop-portal file picker. user.js is read at
# startup and is not overwritten when Firefox exits.
for base in "$HOME/.mozilla/firefox" "$HOME/.config/mozilla/firefox" \
            "$HOME/snap/firefox/common/.mozilla/firefox"; do
    [ -d "$base" ] || continue
    for profile in "$base"/*; do
        [ -d "$profile" ] || continue
        if [ ! -f "$profile/prefs.js" ] && [ ! -f "$profile/user.js" ]; then
            continue
        fi
        userjs="$profile/user.js"
        touch "$userjs"
        if grep -q 'widget.use-xdg-desktop-portal.file-picker' "$userjs"; then
            sed -i 's/.*widget\.use-xdg-desktop-portal\.file-picker.*/user_pref("widget.use-xdg-desktop-portal.file-picker", 1);/' "$userjs"
        else
            {
                printf '\n// Use the xdg-desktop-portal FileChooser from rfiles\n'
                printf 'user_pref("widget.use-xdg-desktop-portal.file-picker", 1);\n'
            } >> "$userjs"
        fi
        echo "install-portal: updated $userjs"
    done
done

echo "install-portal: installed rfiles portal backend ($SCOPE) for $BIN"
echo "install-portal: portal=$PORTAL_DIR/rfiles.portal"
echo "install-portal: service=$DBUS_SERVICE_DIR/org.freedesktop.impl.portal.desktop.rfiles.service"
echo "install-portal: config=$CONF"
echo "install-portal: restart xdg-desktop-portal (or log out/in) and restart Firefox to apply"

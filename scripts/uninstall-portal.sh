#!/bin/sh
# Remove the rfiles xdg-desktop-portal FileChooser integration.
set -eu

XDG_DATA_HOME=${XDG_DATA_HOME:-"$HOME/.local/share"}
XDG_CONFIG_HOME=${XDG_CONFIG_HOME:-"$HOME/.config"}

if [ "$(id -u)" -eq 0 ]; then
    PORTAL_DIR=/usr/share/xdg-desktop-portal/portals
    DBUS_SERVICE_DIR=/usr/share/dbus-1/services
    CONF_DIR=/etc/xdg-desktop-portal
else
    PORTAL_DIR="$XDG_DATA_HOME/xdg-desktop-portal/portals"
    DBUS_SERVICE_DIR="$XDG_DATA_HOME/dbus-1/services"
    CONF_DIR="$XDG_CONFIG_HOME/xdg-desktop-portal"
fi

rm -f "$PORTAL_DIR/rfiles.portal"
rm -f "$DBUS_SERVICE_DIR/org.freedesktop.impl.portal.desktop.rfiles.service"

CONF="$CONF_DIR/portals.conf"
if [ -f "$CONF" ]; then
    tmp="$CONF.tmp.$$"
    awk '
        /^org\.freedesktop\.impl\.portal\.FileChooser=rfiles$/ { next }
        { print }
    ' "$CONF" > "$tmp"
    mv "$tmp" "$CONF"
fi

FORGE_CONF="${XDG_CONFIG_HOME:-$HOME/.config}/forge/config/windows.json"
if [ -f "$FORGE_CONF" ] && command -v python3 >/dev/null 2>&1; then
    python3 - "$FORGE_CONF" <<'PY'
import json, sys
path = sys.argv[1]
with open(path, encoding="utf-8") as handle:
    data = json.load(handle)
data["overrides"] = [
    item for item in data.get("overrides", [])
    if item.get("wmClass") != "org.rgui.filepicker"
]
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

for base in "$HOME/.mozilla/firefox" "$HOME/.config/mozilla/firefox" \
            "$HOME/snap/firefox/common/.mozilla/firefox"; do
    [ -d "$base" ] || continue
    for userjs in "$base"/*/user.js; do
        [ -f "$userjs" ] || continue
        sed -i '/widget\.use-xdg-desktop-portal\.file-picker/d;/Use the xdg-desktop-portal FileChooser from rfiles/d' "$userjs"
    done
done

echo "uninstall-portal: removed rfiles portal integration; restart xdg-desktop-portal and Firefox"

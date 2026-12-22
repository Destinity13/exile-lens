#!/bin/sh
# Installs Exile Lens for the current user. Nothing is written outside your home folder.
set -e
SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="${XDG_DATA_HOME:-$HOME/.local/share}/exile-lens"
APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
AUTO="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"

"$DEST/exile-lens" --quit 2>/dev/null || true
mkdir -p "$DEST/lib" "$APPS" "$AUTO"
cp "$SRC/exile-lens" "$DEST/exile-lens.new"
chmod 755 "$DEST/exile-lens.new"
mv -f "$DEST/exile-lens.new" "$DEST/exile-lens"
cp "$SRC/lib/"* "$DEST/lib/"

cat > "$APPS/exile-lens.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Exile Lens
Comment=Price check overlay for Path of Exile 2
Exec=$DEST/exile-lens
Terminal=false
Categories=Game;Utility;
EOF
cp "$APPS/exile-lens.desktop" "$AUTO/exile-lens.desktop"

# versions before 0.5 bound the key through a launcher entry; the program registers its key itself now
rm -f "$APPS/exile-lens-price-check.desktop"

if [ ! -w /dev/uinput ]; then
    echo "Note: /dev/uinput is not writable for you. Exile Lens needs it to send the copy shortcut."
fi
echo "Installed to $DEST. Start it from the menu, or it starts with your next login."
echo "The price check key is Alt+E. Pick another one in the panel under the gear."

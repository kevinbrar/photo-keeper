#!/bin/sh
# Install Photo Keeper for this user, or update it: builds a release from this
# folder and puts it in the app launcher. No sudo. `--uninstall` takes it out
# again. Photos, the library's records and the app's settings are never touched.
set -eu

bin="$HOME/.local/bin/photo-keeper"
share="${XDG_DATA_HOME:-$HOME/.local/share}"
entry="$share/applications/photo-keeper.desktop"
icons="$share/icons/hicolor"

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin" "$entry" "$icons/128x128/apps/photo-keeper.png" "$icons/256x256/apps/photo-keeper.png"
    echo "Removed. Photos and settings were left where they are."
    exit 0
fi

cd "$(dirname "$0")/.."
unset CARGO_TARGET_DIR
pnpm install --frozen-lockfile
pnpm tauri build --no-bundle

# Beside it, then renamed over: an open Photo Keeper keeps the old one.
install -Dm755 src-tauri/target/release/rollport "$bin.new"
mv -f "$bin.new" "$bin"
install -Dm644 src-tauri/icons/128x128.png "$icons/128x128/apps/photo-keeper.png"
install -Dm644 "src-tauri/icons/128x128@2x.png" "$icons/256x256/apps/photo-keeper.png"
mkdir -p "$(dirname "$entry")"
cat >"$entry" <<EOF
[Desktop Entry]
Type=Application
Name=Photo Keeper
Comment=Copy photos and videos from an iPhone and check the copies
Exec="$bin"
Icon=photo-keeper
Terminal=false
Categories=Graphics;Photography;
StartupWMClass=photo-keeper
EOF

echo "Installed $(git describe --always --dirty 2>/dev/null || echo it). Open Photo Keeper from the app launcher."

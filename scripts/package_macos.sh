#!/usr/bin/env bash
# Package the game as a standalone macOS .app bundle. See scripts/PACKAGING.md.
#
#   scripts/package_macos.sh [--zip]
#
# Output goes to target/package/macos/<Title>.app (change the base with PACKAGE_OUT=/path).
# The game is read from resources/ unless GAME_ROOT=/path/to/game says otherwise.
# The development tree is read, never modified: the bundle is built entirely from copies, and
# only the files the game actually uses (game --export-assets) are staged.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

OUT_BASE="${PACKAGE_OUT:-$REPO_ROOT/target/package}"
GAME_ROOT="${GAME_ROOT:-resources}"
MAKE_ZIP=0
if [[ "${1:-}" == "--zip" ]]; then
    MAKE_ZIP=1
fi

echo "==> building release binary"
cargo build --release

echo "==> exporting used-asset manifest"
./target/release/game --game "$GAME_ROOT" --export-assets "$OUT_BASE/used_assets.json"

# App metadata comes from the game's own window config.
TITLE=$(python3 -c "import json; print(json.load(open('$GAME_ROOT/game/presentation.json'))['window']['title'])")
ICON_RUNTIME=$(python3 -c "import json; print(json.load(open('$GAME_ROOT/game/presentation.json'))['window']['icon'])")
BUNDLE_ID=$(GAME_ROOT="$GAME_ROOT" python3 - <<'PYEOF'
import json, os, re
window = json.load(open(os.path.join(os.environ["GAME_ROOT"], "game/presentation.json")))["window"]
clean = lambda value: re.sub(r"[^A-Za-z0-9-]+", "-", value).strip("-").lower() or "game"
print(f"com.{clean(window['author'])}.{clean(window['id'])}")
PYEOF
)
VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
VERSION="${VERSION:-0.1.0}"

APP="$OUT_BASE/macos/$TITLE.app"
case "$APP" in
    "$OUT_BASE"/*) ;;
    *) echo "refusing to stage outside $OUT_BASE" >&2; exit 1 ;;
esac
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/resources" "$APP/Contents/Frameworks"

echo "==> staging binary and $(python3 -c "import json; print(json.load(open('$OUT_BASE/used_assets.json'))['file_count'])") asset files into $APP"
cp target/release/game "$APP/Contents/MacOS/game"
python3 -c "
import json
manifest = json.load(open('$OUT_BASE/used_assets.json'))
print('\n'.join(manifest['files']))
" > "$OUT_BASE/staged_files.txt"
# Assets live under Contents/Resources/resources (main() makes Contents/Resources the CWD inside
# a bundle); codesign rejects data files placed next to the executable in Contents/MacOS.
# Manifest paths are relative to the game root.
tar -C "$GAME_ROOT" -cf - -T "$OUT_BASE/staged_files.txt" | tar -xf - -C "$APP/Contents/Resources/resources"

echo "==> writing Info.plist"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>$TITLE</string>
    <key>CFBundleDisplayName</key><string>$TITLE</string>
    <key>CFBundleExecutable</key><string>game</string>
    <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleIconFile</key><string>app</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
</dict>
</plist>
PLIST
printf 'APPL????' > "$APP/Contents/PkgInfo"

echo "==> building app icon from ${GAME_ROOT}${ICON_RUNTIME}"
ICONSET="$OUT_BASE/macos/app.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
ICON_SRC="${GAME_ROOT}${ICON_RUNTIME}"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$ICON_SRC" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$ICON_SRC" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns -o "$APP/Contents/Resources/app.icns" "$ICONSET"
rm -rf "$ICONSET"

# Extended attributes (Finder info, quarantine) ride along with copied files and make
# codesign reject the bundle as "detritus"; strip them from the staged copies.
xattr -cr "$APP"

echo "==> bundling dynamic libraries (FFmpeg)"
python3 scripts/macos_bundle_dylibs.py "$APP/Contents/MacOS/game" "$APP/Contents/Frameworks"

echo "==> verifying the staged bundle is complete (lint inside the bundle)"
# The dev tree legitimately references some not-yet-authored art; only a file that lint could
# find in the dev tree but not in the bundle is a packaging failure.
./target/release/game --game "$GAME_ROOT" --lint | sed -n 's/.* file //p' | sort -u > "$OUT_BASE/lint_missing_dev.txt"
(
    cd "$APP/Contents/Resources"
    ../MacOS/game --lint | sed -n 's/.* file //p' | sort -u > "$OUT_BASE/lint_missing_staged.txt"
)
NEW_MISSING=$(comm -13 "$OUT_BASE/lint_missing_dev.txt" "$OUT_BASE/lint_missing_staged.txt")
if [[ -n "$NEW_MISSING" ]]; then
    echo "error: files referenced by scripts are absent from the staged bundle:" >&2
    echo "$NEW_MISSING" >&2
    exit 1
fi
echo "    bundle lint matches the dev tree (no newly missing files)"

echo "==> ad-hoc signing the bundle"
xattr -cr "$APP"
codesign --force --sign - "$APP"

if [[ "$MAKE_ZIP" == 1 ]]; then
    echo "==> zipping"
    ditto -c -k --keepParent "$APP" "$OUT_BASE/macos/${TITLE}-macos.zip"
fi

echo
echo "done: $APP ($(du -sh "$APP" | cut -f1))"
if [[ "$MAKE_ZIP" == 1 ]]; then
    echo "      $OUT_BASE/macos/${TITLE}-macos.zip"
fi
echo "note: the app is ad-hoc signed; on another Mac, first launch needs right-click > Open"
echo "      (or: xattr -dr com.apple.quarantine \"$TITLE.app\")."

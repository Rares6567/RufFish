#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BINARY="${1:-$ROOT/target/release/ruffle_desktop}"
OUT="${2:-$ROOT/Ruffle-AIR-x86_64.AppImage}"

if [[ ! -x "$BINARY" ]]; then
  cargo build --release -p ruffle_desktop --manifest-path "$ROOT/Cargo.toml"
  BINARY="$ROOT/target/release/ruffle_desktop"
fi

APPDIR="$(mktemp -d "${TMPDIR:-/tmp}/ruffle-air-appdir.XXXXXX")"
chmod 755 "$APPDIR"
trap 'rm -rf "$APPDIR"' EXIT

mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/ruffle-air"
install -m 755 "$BINARY" "$APPDIR/usr/bin/ruffle_desktop"
install -m 755 "$ROOT/air-runtime/launch.py" "$APPDIR/usr/share/ruffle-air/launch.py"
install -m 644 "$ROOT/desktop/assets/Assets.xcassets/RuffleMacIcon.iconset/icon_256x256.png" "$APPDIR/ruffle-air.png"

cat > "$APPDIR/ruffle-air.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Ruffle AIR
Comment=Run Adobe AIR applications natively on Linux
Exec=AppRun %f
Icon=ruffle-air
Categories=Game;Emulator;
Terminal=false
EOF

cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env sh
HERE="$(dirname "$(readlink -f "$0")")"
exec python3 "$HERE/usr/share/ruffle-air/launch.py" --binary "$HERE/usr/bin/ruffle_desktop" "$@"
EOF
chmod +x "$APPDIR/AppRun"

APPIMAGETOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
if [[ -z "$APPIMAGETOOL" ]]; then
  APPIMAGETOOL="$ROOT/target/appimagetool-x86_64.AppImage"
  if [[ ! -x "$APPIMAGETOOL" ]]; then
    mkdir -p "$ROOT/target"
    curl -fsSL -o "$APPIMAGETOOL" \
      https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
    chmod +x "$APPIMAGETOOL"
  fi
fi

chmod -R a+rX "$APPDIR"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL" "$APPDIR" "$OUT"
echo "Built $OUT"

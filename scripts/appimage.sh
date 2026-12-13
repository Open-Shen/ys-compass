#!/usr/bin/env bash
# Usage: appimage.sh <binary> <output.AppImage>
set -euo pipefail
bin=$1 out=$2
root=$(cd "$(dirname "$0")/.." && pwd)
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

mkdir -p "$dir/AppDir/usr/bin"
install -m755 "$bin" "$dir/AppDir/usr/bin/ys-compass"
install -Dm644 -t "$dir/AppDir/usr/share/doc/ys-compass" "$root/THIRD-PARTY-NOTICES.md"
ln -s usr/bin/ys-compass "$dir/AppDir/AppRun"
cp "$root/assets/icon/ys-compass.png" "$dir/AppDir/"
cat > "$dir/AppDir/ys-compass.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=YS Compass
Exec=ys-compass
Icon=ys-compass
StartupWMClass=ys-compass
Categories=Game;
DESKTOP

curl -fsSLo "$dir/appimagetool" \
  https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
echo "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  $dir/appimagetool" | sha256sum -c
chmod +x "$dir/appimagetool"
# type2-runtime only publishes `continuous`, so a new upload fails here until this hash is bumped.
curl -fsSLo "$dir/runtime" \
  https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64
echo "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46  $dir/runtime" | sha256sum -c
# CI runners have no FUSE.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$dir/appimagetool" --runtime-file "$dir/runtime" \
  "$dir/AppDir" "$out"

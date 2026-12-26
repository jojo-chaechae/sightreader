#!/usr/bin/env bash
# Builds dist/sightreader-x86_64.AppImage with the score library and soundfonts
# inside. Run the library and soundfont scripts first.
set -euo pipefail
cd "$(dirname "$0")/.."

[[ -f data/library/index.json ]] || { echo "run scripts/build_library.py first" >&2; exit 1; }

tool=data/tools/linuxdeploy-x86_64.AppImage
if [[ ! -x $tool ]]; then
  mkdir -p data/tools
  curl -fL --retry 3 -o "$tool" \
    https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage
  chmod +x "$tool"
fi

cargo build --release

rm -rf dist/AppDir
mkdir -p dist/AppDir/usr/share/sightreader
cp -r data/library dist/AppDir/usr/share/sightreader/
[[ -d data/soundfonts ]] && cp -r data/soundfonts dist/AppDir/usr/share/sightreader/
cp LICENSE README.md dist/AppDir/usr/share/sightreader/

# Built under another name and then renamed, so a running copy is not in the way.
out=dist/sightreader-x86_64.AppImage
# NO_STRIP: linuxdeploy's own strip cannot read newer distributions' libraries.
NO_STRIP=1 LDAI_OUTPUT="$out.new" "$tool" --appimage-extract-and-run \
  --appdir dist/AppDir \
  --executable target/release/sightreader \
  --desktop-file packaging/sightreader.desktop \
  --icon-file packaging/sightreader.png \
  --output appimage
mv "$out.new" "$out"
ls -lh "$out"

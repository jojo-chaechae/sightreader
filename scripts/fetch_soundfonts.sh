#!/usr/bin/env bash
# Downloads free piano soundfonts from FreePats into data/soundfonts.
# Any other .sf2 or .sf3 placed there is listed too.
set -euo pipefail

out="$(cd "$(dirname "$0")/.." && pwd)/data/soundfonts"
base=https://freepats.zenvoid.org/Piano
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"

fetch() { # url, installed name
  [[ -e "$out/$2" ]] && return
  mkdir "$tmp/unpacked"
  curl -fL --retry 3 -o "$tmp/archive" "$1"
  bsdtar -xf "$tmp/archive" -C "$tmp/unpacked"
  find "$tmp/unpacked" -name '*.sf2' -exec cp {} "$out/$2" \;
  rm -rf "$tmp/unpacked" "$tmp/archive"
}

# CC BY 3.0, Zenph Studios samples, soundfont by FreePats
fetch "$base/YDP-GrandPiano/YDP-GrandPiano-SF2-20160804.tar.bz2" "YDP Grand Piano.sf2"
# CC0, FreePats
fetch "$base/UprightPianoKW/UprightPianoKW-SF2-20220221.7z" "Upright Piano KW.sf2"

python3 -I - "$out" <<'PY'
import json, pathlib, sys
out = pathlib.Path(sys.argv[1])
names = sorted(p.name for p in out.iterdir() if p.suffix in (".sf2", ".sf3"))
(out / "index.json").write_text(json.dumps(names))
PY
ls -lh "$out"

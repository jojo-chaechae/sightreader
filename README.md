# sightreader

Sight-reading practice for a MIDI piano, using public domain scores. A native
Linux app written in Rust with egui.

## Run

Download `sightreader-x86_64.AppImage` from the
[latest release](https://github.com/jojo-chaechae/sightreader/releases/latest)
(x86_64 Linux, glibc 2.35 or newer). Scores and pianos are included.

```sh
chmod +x sightreader-x86_64.AppImage
./sightreader-x86_64.AppImage
```

## Build from source

Needs Rust, a C++20 compiler, `pkg-config`, FluidSynth and ALSA headers.

```sh
mkdir -p data/pdmx && cd data/pdmx
curl -LO https://zenodo.org/records/15571083/files/PDMX.csv
curl -LO https://zenodo.org/records/15571083/files/mxl.tar.gz   # 1.9 GB
cd ../..
python3 scripts/build_library.py     # data/library
scripts/fetch_soundfonts.sh          # data/soundfonts, optional
cargo run --release
scripts/package.sh                   # dist/*.AppImage
```

The first compile builds Verovio from source and takes several minutes.

`cargo test` includes a headless run of the whole app; set `SCREENSHOTS=<folder>`
to get pictures of each screen.

## Playing

Pick a piece, or let "Surprise me" pick one.

- In tempo: a count-in, then the cursor keeps going. Notes turn green or red as
  they pass.
- Wait for me: the cursor advances only when the right keys are down.

| Action          | Keyboard | Piano (88 keys) |
| --------------- | -------- | --------------- |
| Start / restart | Space    | lowest A        |
| Next piece      | Enter    | highest C       |
| Library         | Esc      |                 |

"Unplayed only" hides pieces you have already started, so what you see is
actually sight-reading. History and settings live in
`~/.local/share/sightreader/`.

## Sound

Off by default apart from the metronome, for pianos with their own speakers. The
"Sound" button in the bottom bar opens the FluidSynth settings: soundfont (or
add your own `.sf2` / `.sf3`), instrument, volume, reverb, chorus, audio buffer
and polyphony. The keys sound while the window is open, so changes can be heard.

The fetched pianos are from
[FreePats](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html): YDP
Grand Piano (CC BY 3.0, samples by Zenph Studios) and Upright Piano KW (CC0).

## Scores

From [PDMX](https://zenodo.org/records/15571083) (Long, Novack, Berg-Kirkpatrick
and McAuley; dataset CC BY 4.0), made of MuseScore uploads marked public domain
or CC0. The build script keeps piano pieces without license conflicts whose
composer died before 1956 or is traditional. Those tags come from uploaders, so
treat them as very likely correct, not guaranteed.

Levels 1 to 5 are estimated from key signature, chord size, range, note values
and accidentals.

## License

GPL-3.0-or-later.

Includes [Verovio](https://www.verovio.org) (LGPL-3.0),
[FluidSynth](https://www.fluidsynth.org) (LGPL-2.1), and the Noto Sans and
Leipzig fonts (SIL Open Font License).

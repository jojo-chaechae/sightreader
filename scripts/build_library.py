#!/usr/bin/env python3
"""Build data/library from the PDMX dataset: PD composers, piano only, graded 1-5.

Expects data/pdmx/PDMX.csv and data/pdmx/mxl.tar.gz (https://zenodo.org/records/15571083).
"""

import csv
import io
import json
import re
import shutil
import sys
import tarfile
import unicodedata
import zipfile
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PDMX = ROOT / "data" / "pdmx"
OUT = ROOT / "data" / "library"

# The PD/CC0 tag on a MuseScore upload only reflects what the uploader chose, so
# a piece is kept only if its composer is also long dead (before 1956) or unknown.
COMPOSERS = {
    "J. S. Bach": r"\bbach\b",
    "Mozart": r"\bmozart\b",
    "Beethoven": r"\bbeethoven",
    "Haydn": r"\bhaydn",
    "Handel": r"\bh(a|ae)ndel\b",
    "Chopin": r"\bchopin",
    "Schubert": r"\bschubert",
    "Schumann": r"\bschumann",
    "Tchaikovsky": r"\bt?chaikovsk",
    "Debussy": r"\bdebussy",
    "Satie": r"\bsatie\b",
    "Grieg": r"\bgrieg\b",
    "Brahms": r"\bbrahms",
    "Liszt": r"\bliszt",
    "Mendelssohn": r"\bmendelssohn",
    "Dvořák": r"\bdvorak",
    "Fauré": r"\bfaure\b",
    "Ravel": r"\bravel\b",
    "Bartók": r"\bbartok",
    "Mussorgsky": r"\bm(u|ou)ss?orgsk",
    "Rachmaninoff": r"\brach?mani",
    "Scriabin": r"\bs[ck]r[iy]abin",
    "Rossini": r"\brossini",
    "Verdi": r"\bverdi\b",
    "Albéniz": r"\balbeniz",
    "Granados": r"\bgranados",
    "MacDowell": r"\bmacdowell",
    "Scott Joplin": r"\b(scott|s\.) ?joplin",
    "Stephen Foster": r"\b(stephen( c(\.|ollins)?)?|s\. ?c\.) foster",
    "Czerny": r"\bczerny",
    "Burgmüller": r"\bburgm(u|ue)ller",
    "Clementi": r"\bclementi\b",
    "Diabelli": r"\bdiabelli",
    "Duvernoy": r"\bduvernoy",
    "Gurlitt": r"\bgurlitt",
    "Köhler": r"\bko(e)?hler\b",
    "Türk": r"\b(d\. ?g\.|daniel gottlob) turk\b",
    "Kuhlau": r"\bkuhlau",
    "Heller": r"\bstephen heller|\bs\. heller",
    "Lemoine": r"\blemoine",
    "Hanon": r"\bhanon\b",
    "Beyer": r"\bferdinand beyer|\bf\. beyer",
    "Bertini": r"\bbertini",
    "Reinecke": r"\breinecke",
    "Streabbog": r"\bstreabbog",
    "Telemann": r"\btelemann",
    "Purcell": r"\bpurcell",
    "Scarlatti": r"\bscarlatti",
    "Rameau": r"\brameau",
    "Couperin": r"\bcouperin",
    "Vivaldi": r"\bvivaldi",
    "Pachelbel": r"\bpachelbel",
    "Petzold": r"\bpet?zold",
    "Susato": r"\bsusato",
    "Carolan": r"\bcarolan\b",
    "Traditional": r"^(trad(\b|ition|icional)|anon|folk|misc traditional)",
}
PATTERNS = [(name, re.compile(p)) for name, p in COMPOSERS.items()]
STEPS = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}
SHARPS = "FCGDAEB"


def normalise(text):
    text = unicodedata.normalize("NFKD", text).encode("ascii", "ignore").decode()
    return " ".join(text.lower().split())


def composer_of(row):
    field = row["composer_name"]
    if field in ("", "NA"):
        field = row["artist_name"]
    field = normalise(field)
    if "p.d.q" in field or "pdq" in field:
        return None
    return next((name for name, p in PATTERNS if p.search(field)), None)


def read_musicxml(blob):
    with zipfile.ZipFile(io.BytesIO(blob)) as z:
        container = ET.fromstring(z.read("META-INF/container.xml"))
        path = container.find(".//{*}rootfile").get("full-path")
        return ET.fromstring(z.read(path))


def percentile(values, share):
    return sorted(values)[int(share * (len(values) - 1))]


def analyse(score):
    """Return the features used for filtering and grading, or None to reject."""
    parts = score.findall("part")
    if len(parts) != 1:
        return None
    measures = parts[0].findall("measure")
    if not 4 <= len(measures) <= 80:
        return None

    divisions, fifths, mode, time, staves = 1, 0, "major", None, 1
    max_fifths, tuplets = 0, False
    durations = []
    onsets = {}  # (measure, position, staff) -> [midi]
    sounding = {}  # (measure, position) -> set of staves
    notes = accidentals = 0

    for index, measure in enumerate(measures):
        position = previous = 0.0
        altered = {}  # accidentals carry to the end of the bar
        for el in measure:
            if el.tag == "attributes":
                divisions = int(el.findtext("divisions", str(divisions)))
                staves = max(staves, int(el.findtext("staves", "1")))
                if el.find("key/fifths") is not None:
                    fifths = int(el.findtext("key/fifths"))
                    mode = el.findtext("key/mode", "major")
                    max_fifths = max(max_fifths, abs(fifths))
                if time is None and el.find("time/beats") is not None:
                    time = f"{el.findtext('time/beats')}/{el.findtext('time/beat-type')}"
            elif el.tag in ("backup", "forward"):
                step = float(el.findtext("duration", "0")) / divisions
                position += step if el.tag == "forward" else -step
            elif el.tag == "note":
                if el.find("unpitched") is not None:
                    return None
                if el.find("grace") is not None or el.find("cue") is not None:
                    continue
                duration = float(el.findtext("duration", "0")) / divisions
                chord = el.find("chord") is not None
                start = previous if chord else position
                if not chord:
                    previous, position = position, position + duration
                pitch = el.find("pitch")
                if pitch is None:
                    continue
                staff = int(el.findtext("staff", "1"))
                step = pitch.findtext("step")
                alter = int(float(pitch.findtext("alter", "0")))
                octave = int(pitch.findtext("octave"))
                key = (step in SHARPS[: max(fifths, 0)]) - (
                    step in SHARPS[::-1][: max(-fifths, 0)]
                )
                notes += 1
                accidentals += alter != altered.get((step, octave), key)
                altered[(step, octave)] = alter
                if duration:
                    durations.append(duration)
                tuplets |= el.find("time-modification") is not None
                at = (index, round(start, 3))
                onsets.setdefault((*at, staff), []).append(
                    12 * (octave + 1) + STEPS[step] + alter
                )
                length = max(duration, 0.001)
                sounding.setdefault(at, {})[staff] = start + length

    if staves > 2 or notes < 16 or not durations or time is None:
        return None

    pitches = [p for chord in onsets.values() for p in chord]
    spans = []
    for staff in (1, 2):
        own = [p for k, v in onsets.items() if k[2] == staff for p in v]
        if own:
            spans.append(max(own) - min(own))

    # Share of onsets at which both staves have a note sounding.
    together = 0
    ends = {}
    measure = None
    for at in sorted(sounding):
        if at[0] != measure:
            measure, ends = at[0], {}
        ends.update(sounding[at])
        together += sum(end > at[1] for end in ends.values()) > 1

    return {
        "bars": len(measures),
        "time": time,
        "fifths": fifths if max_fifths == abs(fifths) else max_fifths,
        "mode": mode,
        "hands": 2 if together / len(sounding) > 0.15 else 1,
        "staves": staves,
        "low": min(pitches),
        "high": max(pitches),
        "maxFifths": max_fifths,
        # Percentiles, so one ornament or final chord does not decide the level.
        "shortest": percentile(durations, 0.05),
        "tuplets": tuplets,
        "chord": percentile([len(set(v)) for v in onsets.values()], 0.95),
        "stretch": percentile([max(v) - min(v) for v in onsets.values()], 0.95),
        "accidentals": accidentals / notes,
        "span": max(spans),
    }


def grade(f):
    """1 (easiest) to 5: the hardest single feature decides."""

    def band(value, limits):
        return next((i + 1 for i, limit in enumerate(limits) if value <= limit), 5)

    return max(
        band(f["maxFifths"], (1, 2, 3, 4)),
        band(f["chord"], (1, 2, 3, 4)),
        band(f["accidentals"], (0.02, 0.05, 0.10, 0.18)),
        band(f["span"], (19, 26, 32, 40)),
        band(f["stretch"], (7, 12, 12, 16)),
        2 if f["hands"] == 2 else 1,
        1 if f["shortest"] >= 0.5 else 3 if f["shortest"] >= 0.25 else 5,
        3 if f["tuplets"] else 1,
    )


def popularity(row):
    return (int(row["n_ratings"]) > 0, float(row["rating"]), int(row["n_favorites"]))


def main():
    csv.field_size_limit(10**9)
    wanted = {}
    with open(PDMX / "PDMX.csv", newline="") as fh:
        for row in csv.DictReader(fh):
            if (
                row["subset:no_license_conflict"] == "True"
                and row["subset:all_valid"] == "True"
                and row["tracks"] in ("0", "0-0")
                and (composer := composer_of(row))
            ):
                wanted[row["mxl"].removeprefix("./")] = (row, composer)
    print(f"{len(wanted)} candidates", file=sys.stderr)

    best = {}
    with tarfile.open(PDMX / "mxl.tar.gz", "r|gz") as tar:
        for member in tar:
            name = member.name.removeprefix("./")
            if name not in wanted:
                continue
            row, composer = wanted[name]
            blob = tar.extractfile(member).read()
            try:
                features = analyse(read_musicxml(blob))
            except Exception as error:  # user uploads: skip whatever is malformed
                print(f"skip {name}: {error!r}", file=sys.stderr)
                continue
            if not features:
                continue
            title = row["title"] if row["title"] not in ("", "NA") else row["song_name"]
            key = (composer, normalise(title), features["staves"], features["bars"])
            if key in best and popularity(best[key][0]) >= popularity(row):
                continue
            entry = {
                "id": Path(name).stem,
                "title": title,
                "composer": composer,
                "level": grade(features),
                "rating": float(row["rating"]),
                "ratings": int(row["n_ratings"]),
                **{k: features[k] for k in ("bars", "time", "fifths", "mode", "hands")},
            }
            best[key] = (row, entry, blob)

    shutil.rmtree(OUT, ignore_errors=True)
    (OUT / "scores").mkdir(parents=True)
    for _, entry, blob in best.values():
        (OUT / "scores" / f"{entry['id']}.mxl").write_bytes(blob)
    entries = [entry for _, entry, _ in best.values()]
    (OUT / "index.json").write_text(json.dumps(entries, ensure_ascii=False))

    print(f"{len(entries)} pieces written to {OUT}", file=sys.stderr)
    for hands in (1, 2):
        counts = [
            sum(e["hands"] == hands and e["level"] == lv for e in entries)
            for lv in range(1, 6)
        ]
        print(f"hands={hands} per level: {counts}", file=sys.stderr)


if __name__ == "__main__":
    main()

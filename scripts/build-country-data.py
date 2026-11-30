#!/usr/bin/env python3
"""Build the present-day country layer for the F-03 country map modes.

Inputs (verified downloads in the data cache, never committed):
  * Natural Earth 1:50m Admin 0 countries (ne_50m_admin_0_countries.zip, public domain)
  * optional: Maddison Project Database 2023 (mpd2023_web.xlsx, CC BY 4.0)
  * optional: Glottolog 5.4 languoids (glottolog_languoid.csv.zip, CC BY 4.0)

Outputs:
  * ne_admin0_3600x1800_u8.raw: uint8 country index per 0.1° cell (0 = no country),
    north-up, row 0 at 90° N, column 0 at 180° W (same grid as the climate raster).
  * countries.json: index -> ADM0_A3 / ISO codes / German name (NAME_DE), plus,
    with --maddison, GDP per capita (2011 USD) and population (thousands) per year
    exactly as published. Countries without a Maddison series get no values; former
    states (e.g. SUN, YUG, CSK) are listed as unmatched in the report, not mapped.
    With --glottolog, each country gets the language families with the most Glottolog
    languages listed for it (country_ids). This counts languages, not speakers.

Only the standard library and numpy are used, so CI can run --self-test.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import struct
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

import numpy as np

COLS, ROWS = 3600, 1800


# --- Shapefile (polygon) and dBASE readers -------------------------------------------

def read_dbf(data: bytes) -> list[dict[str, str]]:
    count, header_len, record_len = struct.unpack("<IHH", data[4:12])
    fields = []
    pos = 32
    while data[pos] != 0x0D:
        name = data[pos:pos + 11].split(b"\0", 1)[0].decode("ascii")
        length = data[pos + 16]
        fields.append((name, length))
        pos += 32
    records = []
    for i in range(count):
        start = header_len + i * record_len
        if data[start:start + 1] == b"*":  # deleted
            continue
        off = start + 1
        rec = {}
        for name, length in fields:
            rec[name] = data[off:off + length].decode("utf-8", "replace").strip(" \x00")
            off += length
        records.append(rec)
    return records


def read_shp_polygons(data: bytes) -> list[list[np.ndarray]]:
    """Return per record the list of rings as (n, 2) lon/lat arrays."""
    shapes = []
    pos = 100
    while pos + 8 <= len(data):
        _, content_len = struct.unpack(">ii", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + content_len * 2]
        pos += 8 + content_len * 2
        shape_type = struct.unpack("<i", body[:4])[0]
        if shape_type == 0:
            shapes.append([])
            continue
        if shape_type not in (5, 15, 25):
            raise SystemExit(f"unsupported shape type {shape_type}")
        num_parts, num_points = struct.unpack("<ii", body[36:44])
        parts = list(struct.unpack(f"<{num_parts}i", body[44:44 + 4 * num_parts]))
        pts = np.frombuffer(body, dtype="<f8", count=2 * num_points,
                            offset=44 + 4 * num_parts).reshape(-1, 2)
        bounds = parts + [num_points]
        shapes.append([pts[bounds[k]:bounds[k + 1]] for k in range(num_parts)])
    return shapes


def read_countries_zip(path: Path) -> list[tuple[dict[str, str], list[np.ndarray]]]:
    with zipfile.ZipFile(path) as z:
        names = z.namelist()
        shp = next(n for n in names if n.endswith(".shp"))
        dbf = shp[:-4] + ".dbf"
        shapes = read_shp_polygons(z.read(shp))
        records = read_dbf(z.read(dbf))
    if len(shapes) != len(records):
        raise SystemExit(f"shp/dbf mismatch {len(shapes)} != {len(records)}")
    return list(zip(records, shapes))


# --- Rasterisation (even-odd scanline at cell centres) -------------------------------

def rasterize(rings: list[np.ndarray], cols: int = COLS, rows: int = ROWS) -> np.ndarray:
    mask = np.zeros((rows, cols), dtype=bool)
    if not rings:
        return mask
    segs = []
    for ring in rings:
        a = ring
        b = np.roll(ring, -1, axis=0)
        segs.append(np.hstack([a, b]))
    s = np.vstack(segs)
    x0, y0, x1, y1 = s[:, 0], s[:, 1], s[:, 2], s[:, 3]
    ymin, ymax = np.minimum(y0, y1), np.maximum(y0, y1)
    cell = 180.0 / rows
    lat_top = ymax.max()
    lat_bottom = ymin.min()
    r0 = max(0, int(np.floor((90.0 - lat_top) / cell)))
    r1 = min(rows - 1, int(np.ceil((90.0 - lat_bottom) / cell)))
    centres_x = -180.0 + (np.arange(cols) + 0.5) * (360.0 / cols)
    for r in range(r0, r1 + 1):
        lat = 90.0 - (r + 0.5) * cell
        hit = (ymin <= lat) & (ymax > lat)
        if not hit.any():
            continue
        t = (lat - y0[hit]) / (y1[hit] - y0[hit])
        xs = np.sort(x0[hit] + t * (x1[hit] - x0[hit]))
        # Number of crossings left of each cell centre; odd = inside.
        crossings = np.searchsorted(xs, centres_x)
        mask[r] |= (crossings % 2) == 1
    return mask


# --- XLSX (first matching sheet) reader ----------------------------------------------

NS = {"m": "http://schemas.openxmlformats.org/spreadsheetml/2006/main",
      "r": "http://schemas.openxmlformats.org/officeDocument/2006/relationships"}


def _col_index(ref: str) -> int:
    n = 0
    for ch in ref:
        if ch.isalpha():
            n = n * 26 + (ord(ch.upper()) - 64)
        else:
            break
    return n - 1


def read_xlsx_rows(path: Path, sheet: str) -> list[list[str]]:
    with zipfile.ZipFile(path) as z:
        shared = []
        if "xl/sharedStrings.xml" in z.namelist():
            for si in ET.fromstring(z.read("xl/sharedStrings.xml")).findall("m:si", NS):
                shared.append("".join(t.text or "" for t in si.iter(f"{{{NS['m']}}}t")))
        wb = ET.fromstring(z.read("xl/workbook.xml"))
        rels = ET.fromstring(z.read("xl/_rels/workbook.xml.rels"))
        rel_target = {r.get("Id"): r.get("Target") for r in rels}
        target = None
        for s in wb.find("m:sheets", NS):
            if s.get("name") == sheet:
                target = rel_target[s.get(f"{{{NS['r']}}}id")]
        if target is None:
            raise SystemExit(f"sheet {sheet!r} not found")
        target = target.lstrip("/")
        if not target.startswith("xl/"):
            target = "xl/" + target
        root = ET.fromstring(z.read(target))
    rows = []
    for row in root.iter(f"{{{NS['m']}}}row"):
        values: dict[int, str] = {}
        for c in row.findall("m:c", NS):
            v = c.find("m:v", NS)
            if c.get("t") == "inlineStr":
                text = "".join(t.text or "" for t in c.iter(f"{{{NS['m']}}}t"))
            elif v is None:
                continue
            elif c.get("t") == "s":
                text = shared[int(v.text)]
            else:
                text = v.text or ""
            values[_col_index(c.get("r"))] = text
        if values:
            rows.append([values.get(i, "") for i in range(max(values) + 1)])
    return rows


def read_maddison(path: Path) -> dict[str, dict]:
    rows = read_xlsx_rows(path, "Full data")
    header = [h.strip() for h in rows[0]]
    idx = {name: header.index(name) for name in ("countrycode", "country", "year", "gdppc", "pop")}
    series: dict[str, dict] = {}
    for row in rows[1:]:
        row = row + [""] * (len(header) - len(row))
        code = row[idx["countrycode"]].strip()
        if not code:
            continue
        entry = series.setdefault(code, {"name": row[idx["country"]].strip(), "gdppc": {}, "pop": {}})
        year = str(int(float(row[idx["year"]])))
        for key in ("gdppc", "pop"):
            raw = row[idx[key]].strip()
            if raw:
                entry[key][year] = float(raw)
    return series


# --- Build ---------------------------------------------------------------------------

# Glottolog ids of non-genealogical groupings (artificial, mixed, sign, pidgin,
# speech register, unattested, unclassifiable).
PSEUDO_FAMILIES = {"arti1236", "mixe1287", "sign1238", "pidg1258", "spee1234", "unat1236", "uncl1493"}


def read_glottolog(path: Path) -> dict[str, dict[str, int]]:
    """Language counts per family and ISO 3166-1 alpha-2 country (level=language,
    bookkeeping languoids excluded, isolates as their own family)."""
    with zipfile.ZipFile(path) as z:
        name = next(n for n in z.namelist() if n.endswith(".csv"))
        rows = list(csv.DictReader(io.TextIOWrapper(z.open(name), encoding="utf-8")))
    names = {r["id"]: r["name"] for r in rows}
    # Glottolog pseudo-families are not genealogical families; their languages are skipped.
    counts: dict[str, dict[str, int]] = {}
    for r in rows:
        if (r.get("level") != "language" or r.get("bookkeeping", "").lower() in ("true", "1")
                or r.get("family_id") in PSEUDO_FAMILIES):
            continue
        family = names.get(r.get("family_id") or "", "") or f"{r['name']} (isolierte Sprache)"
        for country in filter(None, (r.get("country_ids") or "").split()):
            per = counts.setdefault(country, {})
            per[family] = per.get(family, 0) + 1
    return counts


def country_code(rec: dict[str, str]) -> str:
    # ISO_A3 is -99 for some countries (France, Norway, Kosovo); ISO_A3_EH fills most.
    for key in ("ISO_A3", "ISO_A3_EH", "ADM0_A3"):
        code = rec.get(key, "")
        if code and code != "-99":
            return code
    return ""


def build(countries_zip: Path, maddison: Path | None, out_dir: Path,
          cols: int = COLS, rows: int = ROWS, glottolog: Path | None = None) -> dict:
    features = read_countries_zip(countries_zip)
    features.sort(key=lambda f: f[0].get("ADM0_A3", ""))
    if len(features) > 255:
        raise SystemExit(f"{len(features)} countries do not fit into uint8")
    raster = np.zeros((rows, cols), dtype=np.uint8)
    entries = []
    for i, (rec, rings) in enumerate(features, start=1):
        mask = rasterize(rings, cols, rows)
        raster[mask & (raster == 0)] = i
        entries.append({"index": i, "adm0_a3": rec.get("ADM0_A3", ""), "iso_a3": country_code(rec),
                        "iso_a2": next((rec[k] for k in ("ISO_A2", "ISO_A2_EH")
                                       if len(rec.get(k, "")) == 2 and rec[k].isalpha()), ""),
                        "name": rec.get("NAME_DE") or rec.get("NAME", ""), "cells": int(mask.sum())})
    report = {"countries": len(entries), "cells_with_country": int((raster > 0).sum())}
    if maddison is not None:
        series = read_maddison(maddison)
        used = set()
        for e in entries:
            s = series.get(e["iso_a3"])
            if s:
                e["gdppc"], e["pop"] = s["gdppc"], s["pop"]
                used.add(e["iso_a3"])
        report["maddison_series"] = len(series)
        report["matched"] = len(used)
        report["maddison_unmatched"] = sorted(set(series) - used)
        report["countries_without_series"] = sorted(e["adm0_a3"] for e in entries if "gdppc" not in e)
    if glottolog is not None:
        counts = read_glottolog(glottolog)
        for e in entries:
            per = counts.get(e["iso_a2"])
            if per:
                top = sorted(per.items(), key=lambda kv: (-kv[1], kv[0]))
                e["languages"] = {"total": sum(per.values()), "families": [[f, n] for f, n in top[:3]]}
        report["countries_without_languages"] = sorted(e["adm0_a3"] for e in entries if "languages" not in e)
    out_dir.mkdir(parents=True, exist_ok=True)
    raw = out_dir / f"ne_admin0_{cols}x{rows}_u8.raw"
    raw.write_bytes(raster.tobytes())
    meta = {"grid": {"cols": cols, "rows": rows, "cell_degrees": 180.0 / rows,
                     "origin": "row 0 at 90 N, column 0 at 180 W"},
            "countries": entries}
    (out_dir / "countries.json").write_text(json.dumps(meta, ensure_ascii=False, separators=(",", ":")),
                                            encoding="utf-8")
    report["raster_sha256"] = hashlib.sha256(raw.read_bytes()).hexdigest()
    report["countries_sha256"] = hashlib.sha256((out_dir / "countries.json").read_bytes()).hexdigest()
    return report


# --- Self-test with synthetic fixtures (no downloads) --------------------------------

def _write_fixture_zip(path: Path) -> None:
    squares = {  # ADM0_A3: rings (lon/lat); BBB has a hole, CCC is a multipart polygon.
        "AAA": [[(-10, 10), (10, 10), (10, -10), (-10, -10), (-10, 10)]],
        "BBB": [[(20, 20), (40, 20), (40, 0), (20, 0), (20, 20)],
                [(25, 15), (35, 15), (35, 5), (25, 5), (25, 15)]],
        "CCC": [[(-60, 50), (-50, 50), (-50, 40), (-60, 40), (-60, 50)],
                [(170, -10), (180, -10), (180, -20), (170, -20), (170, -10)]],
    }
    shp = io.BytesIO()
    records = []
    for code, rings in squares.items():
        pts = [p for ring in rings for p in ring]
        parts, n = [], 0
        for ring in rings:
            parts.append(n)
            n += len(ring)
        body = struct.pack("<i4d2i", 5, -180, -90, 180, 90, len(parts), len(pts))
        body += struct.pack(f"<{len(parts)}i", *parts)
        body += b"".join(struct.pack("<2d", *p) for p in pts)
        records.append(body)
    total = 100 + sum(8 + len(b) for b in records)
    shp.write(struct.pack(">7i", 9994, 0, 0, 0, 0, 0, total // 2))
    shp.write(struct.pack("<2i4d4d", 1000, 5, -180, -90, 180, 90, 0, 0, 0, 0))
    for i, body in enumerate(records, start=1):
        shp.write(struct.pack(">2i", i, len(body) // 2) + body)
    fields = [("ADM0_A3", 3), ("ISO_A3", 3), ("ISO_A2", 3), ("NAME", 10)]
    dbf = io.BytesIO()
    header_len = 32 + 32 * len(fields) + 1
    record_len = 1 + sum(l for _, l in fields)
    dbf.write(struct.pack("<4BIHH20x", 3, 126, 1, 1, len(squares), header_len, record_len))
    for name, length in fields:
        dbf.write(name.encode().ljust(11, b"\0") + b"C" + b"\0" * 4 + bytes([length]) + b"\0" * 15)
    dbf.write(b"\x0d")
    for code in squares:
        iso = "-99" if code == "CCC" else code
        iso2 = {"AAA": "AA", "BBB": "BB", "CCC": "-99"}[code]
        dbf.write(b" " + code.encode() + iso.encode() + iso2.encode().ljust(3) + f"Land {code}".encode().ljust(10))
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("fx/fx.shp", shp.getvalue())
        z.writestr("fx/fx.dbf", dbf.getvalue())


def _write_fixture_xlsx(path: Path) -> None:
    rows = [["countrycode", "country", "region", "year", "gdppc", "pop"],
            ["AAA", "Land A", "X", "1950", "1000.5", "200"],
            ["AAA", "Land A", "X", "1960", "", "220"],
            ["BBB", "Land B", "X", "1950", "3000", "50"],
            ["SUN", "Former USSR", "X", "1950", "2800", "180000"]]
    strings = sorted({c for r in rows for c in r if not c.replace(".", "").isdigit()})
    def cell(ref, value):
        if value == "":
            return ""
        if value.replace(".", "").isdigit():
            return f'<c r="{ref}"><v>{value}</v></c>'
        return f'<c r="{ref}" t="s"><v>{strings.index(value)}</v></c>'
    sheet_rows = "".join(
        f'<row r="{i + 1}">' + "".join(cell(f"{chr(65 + j)}{i + 1}", v) for j, v in enumerate(r)) + "</row>"
        for i, r in enumerate(rows))
    m = NS["m"]
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("xl/workbook.xml", f'<workbook xmlns="{m}" xmlns:r="{NS["r"]}"><sheets>'
                   '<sheet name="Notes" sheetId="1" r:id="rId1"/><sheet name="Full data" sheetId="2" r:id="rId2"/>'
                   '</sheets></workbook>')
        z.writestr("xl/_rels/workbook.xml.rels",
                   '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                   '<Relationship Id="rId1" Target="worksheets/sheet1.xml"/>'
                   '<Relationship Id="rId2" Target="worksheets/sheet2.xml"/></Relationships>')
        z.writestr("xl/sharedStrings.xml", f'<sst xmlns="{m}">' + "".join(
            f"<si><t>{s}</t></si>" for s in strings) + "</sst>")
        z.writestr("xl/worksheets/sheet1.xml", f'<worksheet xmlns="{m}"><sheetData/></worksheet>')
        z.writestr("xl/worksheets/sheet2.xml", f'<worksheet xmlns="{m}"><sheetData>{sheet_rows}</sheetData></worksheet>')


def _write_fixture_glottolog(path: Path) -> None:
    rows = [["id", "family_id", "parent_id", "name", "bookkeeping", "level", "country_ids"],
            ["fam1", "", "", "Familie Eins", "False", "family", ""],
            ["fam2", "", "", "Familie Zwei", "False", "family", ""],
            ["l1", "fam1", "fam1", "Sprache 1", "False", "language", "AA"],
            ["l2", "fam1", "fam1", "Sprache 2", "False", "language", "AA BB"],
            ["l3", "fam2", "fam2", "Sprache 3", "False", "language", "AA"],
            ["l4", "", "", "Iso", "False", "language", "BB"],
            ["d1", "fam2", "l3", "Dialekt", "False", "dialect", "AA"],
            ["b1", "fam2", "fam2", "Buchhaltung", "True", "language", "AA"]]
    buf = io.StringIO()
    csv.writer(buf).writerows(rows)
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("languoid.csv", buf.getvalue())


def self_test() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        t = Path(tmp)
        _write_fixture_zip(t / "countries.zip")
        _write_fixture_xlsx(t / "mpd.xlsx")
        _write_fixture_glottolog(t / "glottolog.zip")
        report = build(t / "countries.zip", t / "mpd.xlsx", t / "out", cols=360, rows=180, glottolog=t / "glottolog.zip")
        raster = np.frombuffer((t / "out" / "ne_admin0_360x180_u8.raw").read_bytes(), np.uint8).reshape(180, 360)
        meta = json.loads((t / "out" / "countries.json").read_text(encoding="utf-8"))
        by_code = {c["adm0_a3"]: c for c in meta["countries"]}
        def at(lon, lat):
            return int(raster[int((90 - lat) / 1.0), int((lon + 180) / 1.0)])
        assert at(0, 0) == by_code["AAA"]["index"], "AAA centre"
        assert at(22, 18) == by_code["BBB"]["index"], "BBB outside hole"
        assert at(30, 10) == 0, "BBB hole stays empty"
        assert at(-55, 45) == by_code["CCC"]["index"] and at(175, -15) == by_code["CCC"]["index"], "CCC parts"
        assert at(100, 60) == 0, "no country"
        assert by_code["AAA"]["cells"] == 400, by_code["AAA"]["cells"]
        assert by_code["CCC"]["iso_a3"] == "CCC", "ISO -99 falls back"
        assert by_code["AAA"]["gdppc"] == {"1950": 1000.5}, "missing values stay missing"
        assert by_code["AAA"]["pop"] == {"1950": 200.0, "1960": 220.0}
        assert "gdppc" not in by_code["CCC"], "no invented series"
        assert report["maddison_unmatched"] == ["SUN"], report
        assert report["countries_without_series"] == ["CCC"], report
        assert by_code["AAA"]["languages"] == {"total": 3, "families": [["Familie Eins", 2], ["Familie Zwei", 1]]}, by_code["AAA"]
        assert by_code["BBB"]["languages"]["families"] == [["Familie Eins", 1], ["Iso (isolierte Sprache)", 1]]
        assert report["countries_without_languages"] == ["CCC"], report
    print("self-test ok")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("countries_zip", type=Path, nargs="?")
    parser.add_argument("output_dir", type=Path, nargs="?")
    parser.add_argument("--maddison", type=Path, help="mpd2023_web.xlsx")
    parser.add_argument("--glottolog", type=Path, help="glottolog_languoid.csv.zip")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if not args.countries_zip or not args.output_dir:
        parser.error("countries_zip and output_dir are required")
    report = build(args.countries_zip, args.maddison, args.output_dir, glottolog=args.glottolog)
    json.dump(report, sys.stdout, ensure_ascii=False, indent=1)
    print()


if __name__ == "__main__":
    main()

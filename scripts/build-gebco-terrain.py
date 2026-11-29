#!/usr/bin/env python3
"""Downsample the official GEBCO_2026 elevation grid to the game's map raster.

Requires Python 3, NumPy and h5py. The NetCDF file is not redistributed by
this script; it writes a north-up, west-to-east, little-endian int16 raster.
"""
from __future__ import annotations

import argparse
import hashlib
from pathlib import Path

import h5py
import numpy as np


SOURCE_ROWS = 43_200
SOURCE_COLS = 86_400
OUT_WIDTH = 4_096
OUT_HEIGHT = 2_048


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(8 * 1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gebco_nc", type=Path, help="GEBCO_2026.nc")
    parser.add_argument("output", type=Path, help="Output little-endian int16 raw raster")
    args = parser.parse_args()

    args.output.parent.mkdir(parents=True, exist_ok=True)
    x_edges = np.linspace(0, SOURCE_COLS, OUT_WIDTH + 1, dtype=np.int64)
    x_widths = np.diff(x_edges)
    with h5py.File(args.gebco_nc, "r") as grid:
        elevation = grid["elevation"]
        if elevation.shape != (SOURCE_ROWS, SOURCE_COLS) or elevation.dtype != np.dtype("int16"):
            raise SystemExit(f"unexpected GEBCO elevation grid: {elevation.shape}, {elevation.dtype}")
        lat = grid["lat"]
        lon = grid["lon"]
        if lat[0] >= lat[-1] or lon[0] >= lon[-1]:
            raise SystemExit("expected GEBCO rows south-to-north and columns west-to-east")

        with args.output.open("wb") as out:
            for image_row in range(OUT_HEIGHT):
                # Source latitude is south-to-north; the output is north-up.
                south_row = OUT_HEIGHT - 1 - image_row
                y0 = south_row * SOURCE_ROWS // OUT_HEIGHT
                y1 = (south_row + 1) * SOURCE_ROWS // OUT_HEIGHT
                row_sum = elevation[y0:y1, :].astype(np.int64).sum(axis=0)
                prefix = np.empty(SOURCE_COLS + 1, dtype=np.int64)
                prefix[0] = 0
                np.cumsum(row_sum, out=prefix[1:])
                sums = prefix[x_edges[1:]] - prefix[x_edges[:-1]]
                values = np.rint(sums / ((y1 - y0) * x_widths)).astype("<i2")
                out.write(values.tobytes())

    expected_size = OUT_WIDTH * OUT_HEIGHT * 2
    actual_size = args.output.stat().st_size
    if actual_size != expected_size:
        raise SystemExit(f"bad output size: {actual_size} != {expected_size}")
    print(f"wrote {args.output}: {OUT_WIDTH} x {OUT_HEIGHT}, {actual_size} bytes")
    print(f"sha256 {sha256(args.output)}")


if __name__ == "__main__":
    main()

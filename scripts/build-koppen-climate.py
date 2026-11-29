#!/usr/bin/env python3
"""Convert the Beck et al. (2023) Köppen-Geiger 0.1° map for 1991-2020 into the
shipped raster: 3600 x 1800 uint8 class ids (0 = sea, 1..30 = legend.txt),
north-up, west-to-east, row 0 at 90° N, column 0 at 180° W."""
import argparse
import hashlib
from pathlib import Path

import numpy as np
import tifffile

COLS, ROWS = 3600, 1800


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tif", type=Path, help="1991_2020/koppen_geiger_0p1.tif")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with tifffile.TiffFile(args.tif) as tif:
        page = tif.pages[0]
        scale = page.tags[33550].value
        tie = page.tags[33922].value
        classes = page.asarray()
    if classes.shape != (ROWS, COLS) or classes.dtype != np.uint8:
        raise SystemExit(f"unexpected grid {classes.shape} {classes.dtype}")
    if tuple(scale[:2]) != (0.1, 0.1) or tuple(tie[3:5]) != (-180.0, 90.0):
        raise SystemExit(f"unexpected georeference {scale} {tie}")
    if int(classes.max()) > 30:
        raise SystemExit(f"unexpected class id {int(classes.max())}")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(np.ascontiguousarray(classes).tobytes())
    print(f"sha256 {hashlib.sha256(args.output.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    main()

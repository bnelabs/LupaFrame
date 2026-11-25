"""Convert one scalar NRRD volume with a patient-space affine to NIfTI."""

import argparse
from pathlib import Path

import nibabel as nib
import nrrd
import numpy as np


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    volume, header = nrrd.read(str(args.input), index_order="F")
    spaces = {"right-anterior-superior": np.eye(4), "left-posterior-superior": np.diag([-1, -1, 1, 1])}
    if volume.ndim != 3 or header.get("space") not in spaces:
        raise ValueError("Expected a scalar 3D NRRD in RAS or LPS patient space.")
    unit = header.get("space units", ["mm"] * 3)
    if any(str(u).strip('"').lower() != "mm" for u in unit):
        raise ValueError("The NRRD must use millimetres.")
    affine = np.eye(4)
    affine[:3, :3] = np.asarray(header["space directions"], dtype=float).T
    affine[:3, 3] = np.asarray(header["space origin"], dtype=float)
    if not np.isfinite(affine).all() or abs(np.linalg.det(affine[:3, :3])) < 1e-9:
        raise ValueError("The NRRD needs a finite, invertible affine.")
    info = np.asarray(volume)
    if info.dtype == np.dtype(np.int64) or info.dtype == np.dtype(np.uint64):
        info = info.astype(np.float32)
    nib.save(nib.Nifti1Image(info, spaces[header["space"]] @ affine), args.output)


if __name__ == "__main__":
    main()

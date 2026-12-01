"""Resample acquired preoperative and follow-up MRI onto a LupaFrame display grid."""

import argparse
import gzip
import json
import struct
from hashlib import file_digest
from pathlib import Path

import nibabel as nib
import numpy as np
from scipy.ndimage import affine_transform


def digest(path):
    with path.open("rb") as source:
        return file_digest(source, "sha256").hexdigest()


def read_reference(path):
    with path.open("rb") as bundle:
        if bundle.read(8) != b"LFCASE\x01\x00":
            raise ValueError("Expected a prepared LupaFrame case.")
        metadata = json.loads(bundle.read(struct.unpack("<I", bundle.read(4))[0]))
        channels = gzip.decompress(bundle.read(struct.unpack("<I", bundle.read(4))[0]))
    shape = tuple(metadata["dimensions"])
    if len(shape) != 3 or any(not 2 <= dimension <= 512 for dimension in shape):
        raise ValueError("Invalid reference grid dimensions.")
    data = np.frombuffer(channels, dtype=np.uint8).reshape((*shape, 3), order="F")
    return metadata, data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("preoperative", type=Path, help="Original preoperative MRI in NIfTI format")
    parser.add_argument("followup", type=Path, help="Acquired follow-up MRI in NIfTI format")
    parser.add_argument("registration", type=Path, help="Rigid preoperative RAS to follow-up RAS transform and follow-up interval")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.output.name != "followup.lfmri.gz":
        parser.error("Use followup.lfmri.gz for the optional reference-case asset.")

    metadata, reference = read_reference(args.reference)
    spacing = np.asarray(metadata["spacing_mm"], dtype=np.float32)
    origin = np.asarray(metadata["ras_origin_mm"], dtype=np.float32)
    if np.any(spacing <= 0) or not np.isfinite(np.r_[spacing, origin]).all():
        raise ValueError("Invalid preoperative RAS grid.")
    registration = json.loads(args.registration.read_text())
    transform = np.asarray(registration["fixed_to_followup_ras"], dtype=float)
    days = registration["cohort_record_followup_days"]
    if transform.shape != (4, 4) or not np.isfinite(transform).all():
        raise ValueError("Expected a finite 4x4 RAS transform.")
    rotation = transform[:3, :3]
    if (not np.allclose(transform[3], [0, 0, 0, 1])
        or not np.allclose(rotation.T @ rotation, np.eye(3), atol=1e-5)
        or np.linalg.det(rotation) <= 0
        or type(days) is not int or not 0 < days <= 0xFFFFFFFF):
        raise ValueError("Expected a rigid RAS transform and a positive follow-up interval.")

    grid = np.diag([*spacing, 1.0])
    grid[:3, 3] = origin
    shape = reference.shape[:3]
    normal_tissue = (reference[..., 1] > 0) & (reference[..., 2] == 0)
    scans = {}
    channels = []
    for name, path, pose in (
        ("preoperative", args.preoperative, np.eye(4)),
        ("followup", args.followup, transform),
    ):
        scan = nib.load(path)
        if scan.ndim != 3:
            raise ValueError(f"Choose a three-dimensional {name} MRI.")
        mapping = np.linalg.solve(scan.affine, pose @ grid)
        voxels = np.asarray(scan.dataobj, dtype=np.float32)
        signal = affine_transform(voxels, mapping, output_shape=shape, order=1)
        in_brain = normal_tissue & (signal > 0)
        if not np.isfinite(signal).all() or not in_brain.any():
            raise ValueError(f"The {name} MRI has no usable signal on the reference brain grid.")
        high = float(np.percentile(signal[in_brain], 99.7))
        display = (np.clip(signal / high, 0, 1) * 255).astype(np.uint8)
        channels.append(display.tobytes(order="F"))
        scans[name] = {
            "source_sha256": digest(path),
            "display_window": [0.0, high],
            "grid_to_acquired_voxels": mapping.tolist(),
        }

    header = struct.pack("<8s3I6fI", b"LFMRI\x02\0\0", *shape, *spacing, *origin, days)
    compressed = gzip.compress(b"".join([header, *channels]), mtime=0)
    with args.output.open("xb") as output:
        output.write(compressed)
    print(json.dumps({
        "base_bundle_sha256": digest(args.reference),
        "scans": scans,
        "registration_sha256": digest(args.registration),
        "followup_asset_sha256": digest(args.output),
        "dimensions": list(shape),
        "followup_days": days,
    }, indent=2))


if __name__ == "__main__":
    main()

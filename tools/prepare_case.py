"""One-time scientific preparation for the bundled demo. The app itself runs in Rust."""

import argparse
import gzip
import hashlib
import json
import struct
from pathlib import Path

import nibabel as nib
import numpy as np
from nibabel.processing import resample_from_to, resample_to_output
from scipy import ndimage
from skimage.measure import marching_cubes


def file_sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def write_gzip(path, content):
    path.write_bytes(gzip.compress(content, compresslevel=6, mtime=0))


def surface(path, mask, spacing, smooth_voxels):
    padding = 2
    field = ndimage.gaussian_filter(
        np.pad(mask, padding).astype(np.float32), smooth_voxels
    )
    points, faces, _, _ = marching_cubes(
        field, 0.5, spacing=spacing, allow_degenerate=False
    )
    points -= (np.asarray(mask.shape) - 1) * spacing / 2 + padding * spacing
    a, b, c = points[faces].transpose(1, 0, 2)
    signed_volume = np.einsum("ij,ij->", a, np.cross(b, c))
    if signed_volume < 0:
        faces = faces[:, [0, 2, 1]]
    payload = struct.pack("<II", len(points), faces.size)
    payload += points.astype("<f4").tobytes() + faces.astype("<u4").tobytes()
    write_gzip(path, payload)
    return len(points), len(faces)


def largest_component(mask):
    labels, _ = ndimage.label(mask)
    counts = np.bincount(labels.ravel())
    counts[0] = 0
    return labels == counts.argmax()


def display_brain(brain, signal, finding, spacing):
    # Use local MRI contrast to open dark sulci near the extracted surface.
    # Preserve the fill of the deeper volume. This is a display surface.
    depth = ndimage.distance_transform_edt(brain, sampling=spacing)
    image = ndimage.gaussian_filter(signal.astype(np.float32), 0.34 / spacing)
    outer = (depth > 1.0) & (depth < 4.5) & ~finding
    if not np.any(outer):
        return brain & ~finding
    threshold = np.percentile(image[outer], 23)
    refined = brain & ((depth > 4.5) | (image >= threshold))
    return ndimage.binary_fill_holes(largest_component(refined)) & ~finding


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("t1ce", type=Path)
    parser.add_argument("finding", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--brain-mask", type=Path)
    parser.add_argument("--preserve-scan", action="store_true", help="Keep the complete MRI field of view in the slice viewer")
    parser.add_argument("--registered-labels", action="store_true",
                        help="Map separate mask grids already verified to share the MRI's physical coordinates")
    parser.add_argument("--metadata", type=Path)
    parser.add_argument("--label", type=int, default=1)
    parser.add_argument("--bundle", type=Path, help="Also write a single .lfcase for local import")
    args = parser.parse_args()
    supplied = json.loads(args.metadata.read_text()) if args.metadata else None
    lumbar = supplied is not None and supplied["provenance"].get("requires_lumbar_numbering") is True
    if lumbar and not args.brain_mask:
        raise ValueError("Provide the registered lumbar context mask for this case.")
    preserve_scan = args.preserve_scan or lumbar
    source, finding_source = map(nib.load, (args.t1ce, args.finding))
    if not args.registered_labels and (source.shape != finding_source.shape or not np.allclose(
        source.affine, finding_source.affine, atol=1e-4
    )):
        raise ValueError("The source mask must align with the MRI affine.")
    source_labels = np.asanyarray(finding_source.dataobj)
    original_finding = source_labels == args.label
    if args.label == 0 or not original_finding.any():
        raise ValueError("The selected non-background label must be present.")
    finding_affine = finding_source.affine if args.registered_labels else source.affine
    finding_source = nib.Nifti1Image(original_finding.astype(np.uint8), finding_affine)

    # The released case has already been brain-extracted and zeroed outside
    # the specimen. Keep its connected support and fill enclosed signal voids.
    if args.brain_mask:
        brain_source = nib.load(args.brain_mask)
        if not args.registered_labels and (source.shape != brain_source.shape
                or not np.allclose(source.affine, brain_source.affine, atol=1e-4)):
            raise ValueError("The context mask must match the image grid.")
        if not np.any(np.asanyarray(brain_source.dataobj) > 0.5):
            raise ValueError("The context mask is empty.")
    else:
        original_signal = np.asanyarray(source.dataobj)
        native_support = ndimage.binary_fill_holes(largest_component(original_signal > 0))
        brain_source = nib.Nifti1Image(native_support.astype(np.uint8), source.affine)
    canonical = nib.as_closest_canonical(source)
    native_spacing = np.diag(canonical.affine[:3, :3])
    if np.all(native_spacing > 0) and np.allclose(canonical.affine[:3, :3], np.diag(native_spacing), atol=1e-6):
        spacing = native_spacing
        aligned = canonical
    else:
        spacing = np.array([0.6, 0.6, 0.8])
        aligned = resample_to_output(source, voxel_sizes=spacing, order=1)
    if not np.allclose(aligned.affine[:3, :3], np.diag(spacing), atol=1e-6):
        raise ValueError("Expected an axis-aligned grid in RAS space.")
    grid = (aligned.shape, aligned.affine)
    # On a cropped SEG, the last label voxel extends half a voxel past its center.
    boundary = "grid-constant" if args.registered_labels else "constant"
    brain_on_grid = np.asanyarray(resample_from_to(brain_source, grid, order=0, mode=boundary).dataobj) > 0.5
    finding = np.asanyarray(resample_from_to(finding_source, grid, order=0, mode=boundary).dataobj) > 0.5
    if not brain_on_grid.any() or not finding.any():
        raise ValueError("Both supplied masks must overlap the MRI display grid.")
    brain = brain_on_grid if args.registered_labels or lumbar else largest_component(brain_on_grid)
    signal = np.asarray(aligned.dataobj, dtype=np.float32)

    lo = np.zeros(3, dtype=int)
    if not preserve_scan:
        extent = np.where(brain | finding)
        lo = np.maximum([points.min() - 7 for points in extent], 0)
        hi = np.minimum([points.max() + 8 for points in extent], aligned.shape)
        crop = tuple(slice(int(start), int(end)) for start, end in zip(lo, hi))
        brain, finding, signal = brain[crop], finding[crop], signal[crop]
    if any(not 2 <= size <= 512 for size in signal.shape):
        raise ValueError("This viewer supports MRI grids between 2 and 512 voxels per axis.")
    source_volume = np.count_nonzero(np.asanyarray(finding_source.dataobj)) * abs(
        np.linalg.det(finding_source.affine[:3, :3])
    )
    displayed_volume = finding.sum() * np.prod(spacing)
    if abs(displayed_volume / source_volume - 1) > 0.05:
        raise ValueError("Resampling changed the finding volume by more than 5%.")
    origin = nib.affines.apply_affine(aligned.affine, lo)

    region = brain | finding
    window_top = np.percentile(signal[region], 99.7)
    window_bottom = min(float(np.min(signal)), 0) if preserve_scan else 0
    if not np.isfinite(window_top) or window_top <= window_bottom:
        raise ValueError("The MRI has no usable intensity range within the supplied masks.")
    signal = (np.clip((signal - window_bottom) / (window_top - window_bottom), 0, 1) * 255).astype(np.uint8)
    if not preserve_scan:
        signal[~region] = 0

    args.output.mkdir(parents=True, exist_ok=True)
    write_gzip(args.output / "volume.gz", b"".join(
        array.astype(np.uint8).tobytes(order="F") for array in (signal, brain, finding)
    ))
    context = brain if lumbar else display_brain(brain, signal, finding, spacing)
    brain_mesh = surface(args.output / "brain.gz", context, spacing, 0 if lumbar else 0.59 / spacing)
    finding_mesh = surface(args.output / "finding.gz", finding, spacing, 0.50)

    coords = np.argwhere(brain | finding)
    bounds = np.stack([coords.min(axis=0), coords.max(axis=0)])
    center = (bounds.mean(axis=0) - (np.asarray(brain.shape) - 1) / 2) * spacing
    finding_voxel = np.array(np.unravel_index(
        ndimage.distance_transform_edt(finding, sampling=spacing).argmax(),
        finding.shape,
    ))
    finding_coords = np.argwhere(finding)
    lateral = (finding_voxel[0] - bounds.mean(axis=0)[0]) * spacing[0]
    anterior = (finding_voxel[1] - bounds.mean(axis=0)[1]) * spacing[1]
    location = "near the middle of the brain"
    if abs(anterior) >= 22:
        location = f"near the {'front' if anterior > 0 else 'back'} of the brain"
    if abs(lateral) >= 10:
        side = "right" if lateral > 0 else "left"
        location = f"on the {side} side of the brain"
        if abs(anterior) >= 22:
            location = f"toward the {'front' if anterior > 0 else 'back'} on the {side} side"
    metadata = {
        "dimensions": list(brain.shape),
        "spacing_mm": spacing.tolist(),
        "ras_origin_mm": origin.tolist(),
        "finding": finding_voxel.tolist(),
        "model_center_mm": center.tolist(),
        "model_extent_mm": ((bounds[1] - bounds[0] + 1) * spacing).tolist(),
        "finding_volume_ml": round(displayed_volume / 1000, 3),
        "finding_extent_mm": ((np.ptp(finding_coords, axis=0) + 1) * spacing).tolist(),
        "overview": f"The coral area is the meningioma, a growth that starts in the lining around the brain. Here it sits {location}.",
        "provenance": {
            "collection": "Seoul National University meningioma MRI dataset",
            "url": "https://doi.org/10.5281/zenodo.5945963",
            "licence": "CC BY 4.0",
            "case_label": "One published meningioma case",
            "sequence": "Contrast-enhanced T1-weighted MRI",
            "segmentation": "Published binary lesion mask. Two radiologists manually labelled lesions in the source study.",
            "preparation": "MRI and label affines matched in the source. The released MRI is brain-extracted. Its oblique grid was reformatted to RAS and cropped. MRI uses linear interpolation and display windowing. Masks use nearest neighbour. Local scan contrast refines the outer brain surface for display. The lesion surface follows the published mask.",
            "space": "Source RAS coordinates after reformatting",
        },
    }
    if supplied:
        metadata["overview"] = supplied["overview"]
        metadata["provenance"] = supplied["provenance"]
    if args.bundle:
        provenance = metadata["provenance"]
        provenance["source_mri_sha256"] = file_sha256(args.t1ce)
        provenance["source_contour_sha256"] = file_sha256(args.finding)
        if not provenance.get("finding_label"):
            provenance["finding_label"] = f"Label {args.label}"
    (args.output / "demo.json").write_text(
        json.dumps(metadata, indent=2, ensure_ascii=False) + "\n"
    )
    if args.bundle:
        with args.bundle.open("wb") as output:
            output.write(b"LFCASE\x01\0")
            for name in ("demo.json", "volume.gz", "brain.gz", "finding.gz"):
                blob = (args.output / name).read_bytes()
                output.write(struct.pack("<I", len(blob)))
                output.write(blob)
    print(f"Grid {brain.shape}, finding {source_volume / 1000:.3f} → {displayed_volume / 1000:.3f} mL.")
    context_name = "Lumbar context" if lumbar else "Brain"
    print(f"{context_name} surface {brain_mesh[0]:,} vertices and {brain_mesh[1]:,} faces.")
    print(f"Finding surface {finding_mesh[0]:,} vertices and {finding_mesh[1]:,} faces.")


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        raise SystemExit(str(error)) from None

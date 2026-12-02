"""Read a classic DICOM image series and its registered RTSTRUCT or binary SEG labels."""

import argparse
import gzip
import hashlib
from io import BytesIO
import json
from math import prod
from pathlib import Path
import struct
import sys
from zipfile import BadZipFile, ZipFile

import nibabel as nib
from nibabel.processing import resample_from_to, vox2out_vox
import numpy as np
import pydicom
from pydicom.uid import RTStructureSetStorage, SegmentationStorage
from skimage.draw import polygon


def read_objects(source, headers_only=False):
    if source.is_file():
        if source.suffix.lower() != ".zip":
            yield pydicom.dcmread(source, stop_before_pixels=headers_only)
            return
        with ZipFile(source) as archive:
            for name in archive.namelist():
                if name.lower().endswith((".dcm", ".ima")):
                    with archive.open(name) as member:
                        yield pydicom.dcmread(BytesIO(member.read()), stop_before_pixels=headers_only)
    else:
        for path in source.rglob("*"):
            if path.is_file():
                try:
                    yield pydicom.dcmread(path, defer_size="1 KB", stop_before_pixels=headers_only)
                except pydicom.errors.InvalidDicomError:
                    continue


def read_stack(source, reference):
    frames = []
    for dataset in read_objects(source):
        if getattr(dataset, "SeriesInstanceUID", "") == reference:
            if int(getattr(dataset, "NumberOfFrames", 1)) != 1:
                raise ValueError("Use dcm2niix to convert an Enhanced multi-frame series first.")
            if "PixelData" in dataset:
                frames.append(dataset)
    if len(frames) < 2:
        raise ValueError("The referenced image series is incomplete.")
    return frames


def series_grid(frames):
    iop = np.array(frames[0].ImageOrientationPatient, dtype=float)
    normal = np.cross(iop[:3], iop[3:])
    if not np.allclose([np.linalg.norm(iop[:3]), np.linalg.norm(iop[3:]), np.linalg.norm(normal)], 1, atol=1e-4):
        raise ValueError("The image series has an invalid orientation.")
    ordered = sorted(frames, key=lambda d: np.dot(d.ImagePositionPatient, normal))
    positions = np.stack([np.asarray(x.ImagePositionPatient, float) for x in ordered])
    step = (positions[-1] - positions[0]) / (len(positions) - 1)
    if np.any(np.diff(positions @ normal) <= 0) or not np.allclose(np.diff(positions, axis=0), step, atol=0.08):
        raise ValueError("The image series has irregular slice positions.")
    spacing = np.asarray(ordered[0].PixelSpacing, float)
    if not np.all(np.isfinite(spacing) & (spacing > 0)):
        raise ValueError("The image series has invalid pixel spacing.")
    for frame in ordered:
        if not (
            np.allclose(frame.ImageOrientationPatient, iop, atol=1e-4)
            and np.allclose(frame.PixelSpacing, spacing, atol=1e-4)
            and (frame.Rows, frame.Columns) == (ordered[0].Rows, ordered[0].Columns)
        ):
            raise ValueError("The image series has inconsistent geometry.")
    affine = np.eye(4)
    affine[:3, :3] = np.column_stack((iop[:3] * spacing[1], iop[3:] * spacing[0], step))
    affine[:3, 3] = positions[0]
    return ordered, affine


def stack_signal(ordered):
    return np.stack([
        frame.pixel_array.T.astype(np.float32) * float(getattr(frame, "RescaleSlope", 1))
        + float(getattr(frame, "RescaleIntercept", 0))
        for frame in ordered
    ], axis=2)


def source_fields(ordered):
    first = ordered[0]
    dates = {str(frame.get("StudyDate") or "").strip() for frame in ordered} - {""}
    if len(dates) > 1:
        raise ValueError("The MRI instances have different study dates.")
    day = next(iter(dates), "")
    issuers = {str(frame.get("IssuerOfPatientID") or "").strip() for frame in ordered}
    if len(issuers) != 1:
        raise ValueError("The MRI instances have inconsistent patient ID issuing authorities.")
    return {
        "case_label": str(first.get("PatientID") or "").strip(),
        "source_id_issuer": issuers.pop(),
        "mri_date": f"{day[:4]}-{day[4:6]}-{day[6:]}" if len(day) == 8 and day.isdigit() else "",
        "sequence": str(first.get("SeriesDescription") or "Imported MRI"),
        "series_uid": str(first.SeriesInstanceUID),
    }


def save_scan(ordered, lps, target):
    signal = stack_signal(ordered)
    nib.save(nib.Nifti1Image(signal, np.diag([-1, -1, 1, 1]) @ lps), target)


def check_preview_grid(shape, limits):
    if any(not 2 <= size <= limit for size, limit in zip(shape, limits)) or prod(shape) > 512 ** 3:
        raise ValueError("The MRI dimensions exceed the preview limit.")


def preview_mri(argv):
    parser = argparse.ArgumentParser(description="Prepare a temporary MRI display volume.")
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--source-metadata", type=Path)
    args = parser.parse_args(argv)
    series = {str(item.SeriesInstanceUID) for item in read_objects(args.source, headers_only=True)
              if item.get("Modality") == "MR" and item.get("SeriesInstanceUID")}
    if len(series) != 1:
        raise ValueError("Choose a DICOM folder or ZIP containing exactly one MRI series.")
    frames = read_stack(args.source, series.pop())
    first = frames[0]
    for key in ("StudyInstanceUID", "FrameOfReferenceUID", "PatientID"):
        if (key != "PatientID" and not first.get(key)) or any(frame.get(key) != first.get(key) for frame in frames):
            raise ValueError("The MRI slices must belong to one subject, study and frame of reference.")
    if len({frame.get("SOPInstanceUID") for frame in frames if frame.get("SOPInstanceUID")}) != len(frames):
        raise ValueError("The MRI has missing or duplicate DICOM instance identifiers.")
    photometric = first.get("PhotometricInterpretation")
    if (photometric not in ("MONOCHROME1", "MONOCHROME2")
            or any(frame.get("Modality") != "MR" or frame.get("PhotometricInterpretation") != photometric
                   or frame.get("SamplesPerPixel") != 1 for frame in frames)):
        raise ValueError("The preview requires a consistent single-channel MRI series.")
    ordered, lps = series_grid(frames)
    if args.source_metadata:
        source = source_fields(ordered)
        if not source["case_label"]:
            raise ValueError("The numbering series needs a DICOM PatientID.")
        source["study_uid"] = str(first.StudyInstanceUID)
    superior_limit = 1024 if args.source_metadata else 512
    check_preview_grid((first.Columns, first.Rows, len(ordered)), (superior_limit,) * 3)
    signal = stack_signal(ordered)
    sample = signal.ravel()[::max(1, signal.size // 1_000_000)]
    if not np.isfinite(signal).all():
        raise ValueError("The MRI contains invalid pixel intensities.")
    low, high = np.percentile(sample, [0.5, 99.7])
    if high <= low:
        low, high = float(signal.min()), float(signal.max())
    if high <= low:
        raise ValueError("The MRI has no usable intensity range.")
    image = nib.as_closest_canonical(nib.Nifti1Image(signal, np.diag([-1, -1, 1, 1]) @ lps))
    spacing = nib.affines.voxel_sizes(image.affine)
    reorient = not np.allclose(image.affine[:3, :3], np.diag(spacing), rtol=0, atol=1e-6)
    shape, affine = vox2out_vox(image, spacing) if reorient else (image.shape, image.affine)
    check_preview_grid(shape, (512, 512, superior_limit))
    if reorient:
        background = high if photometric == "MONOCHROME1" else low
        image = resample_from_to(image, (shape, affine), order=1, cval=float(background))
    display = np.clip((np.asarray(image.dataobj) - low) / (high - low), 0, 1)
    if photometric == "MONOCHROME1":
        display = 1 - display
    header = struct.pack("<8s3I6f", b"LFMRI\x01\0\0", *image.shape,
                         *spacing, *image.affine[:3, 3])
    with args.output.open("xb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", mtime=0, filename="") as output:
        output.write(header)
        output.write(np.rint(display * 255).astype(np.uint8).tobytes(order="F"))
    if args.source_metadata:
        with args.output.open("rb") as preview:
            source["preview_sha256"] = hashlib.file_digest(preview, "sha256").hexdigest()
        with args.source_metadata.open("x", encoding="utf-8") as output:
            json.dump(source, output, sort_keys=True)


def binary_seg(source, headers_only):
    segmentations = [item for item in read_objects(source, headers_only) if item.get("SOPClassUID") == SegmentationStorage]
    if len(segmentations) != 1:
        raise ValueError("Choose a file or ZIP containing one DICOM Segmentation instance.")
    document = segmentations[0]
    if document.get("SegmentationType") != "BINARY" or document.get("BitsAllocated") != 1:
        raise ValueError("This importer requires a binary DICOM SEG.")
    segments = {}
    for item in document.get("SegmentSequence", []):
        number = str(item.SegmentNumber)
        if number in segments:
            raise ValueError("The segmentation contains duplicate segment numbers.")
        segments[number] = str(item.SegmentLabel)
    if not segments:
        raise ValueError("The DICOM segmentation has no named segments.")
    return document, segments


def validate_patient_identity(document, images):
    patient_ids = {str(image.get("PatientID") or "").strip() for image in images}
    if len(patient_ids) != 1:
        raise ValueError("The MRI slices have different patient IDs.")
    if str(document.get("PatientID") or "").strip() not in patient_ids:
        raise ValueError("The MRI and contour have different patient IDs.")


def validate_seg_reference(document, ordered):
    first = ordered[0]
    if not first.get("StudyInstanceUID") or any(frame.get("StudyInstanceUID") != first.StudyInstanceUID for frame in ordered):
        raise ValueError("The image slices must belong to one DICOM study.")
    if document.get("StudyInstanceUID") != first.StudyInstanceUID:
        raise ValueError("The DICOM SEG and MRI belong to different studies.")
    if not first.get("FrameOfReferenceUID") or any(frame.get("FrameOfReferenceUID") != first.FrameOfReferenceUID for frame in ordered):
        raise ValueError("The MRI slices must share one DICOM Frame of Reference.")
    if document.get("FrameOfReferenceUID") != first.FrameOfReferenceUID:
        raise ValueError("The DICOM SEG and MRI use different Frames of Reference.")
    validate_patient_identity(document, ordered)
    sop = {str(frame.SOPInstanceUID) for frame in ordered}
    if len(sop) != len(ordered):
        raise ValueError("The image series has duplicate DICOM instances.")
    for series in document.get("ReferencedSeriesSequence", []):
        if series.get("SeriesInstanceUID") != first.SeriesInstanceUID:
            raise ValueError("The DICOM SEG explicitly references a different image series.")
        if any(str(item.ReferencedSOPInstanceUID) not in sop for item in series.get("ReferencedInstanceSequence", [])):
            raise ValueError("The image series is missing an instance referenced by the DICOM SEG.")
    for group in [*document.get("SharedFunctionalGroupsSequence", []),
                  *document.get("PerFrameFunctionalGroupsSequence", [])]:
        for derivation in group.get("DerivationImageSequence", []):
            if any(str(item.ReferencedSOPInstanceUID) not in sop for item in derivation.get("SourceImageSequence", [])):
                raise ValueError("The DICOM SEG frame references an image outside this MRI series.")


def seg_volume(document, number, mri_lps):
    shared = document.get("SharedFunctionalGroupsSequence", [])
    if len(shared) > 1:
        raise ValueError("The DICOM SEG has inconsistent shared frame groups.")
    per_frame = document.get("PerFrameFunctionalGroupsSequence", [])
    count = int(document.get("NumberOfFrames", 0))
    if not count or len(per_frame) != count:
        raise ValueError("The DICOM SEG does not specify all frame positions.")

    def group(frame, name):
        value = frame.get(name) if name in frame else shared[0].get(name) if shared else None
        if not value or len(value) != 1:
            raise ValueError("The DICOM SEG must declare patient-coordinate geometry for each frame.")
        return value[0]

    selected, positions = [], []
    for index, frame in enumerate(per_frame):
        if str(group(frame, "SegmentIdentificationSequence").ReferencedSegmentNumber) != number:
            continue
        orientation = np.asarray(group(frame, "PlaneOrientationSequence").ImageOrientationPatient, float)
        measures = group(frame, "PixelMeasuresSequence")
        spacing = np.asarray(measures.PixelSpacing, float)
        between = float(measures.get("SpacingBetweenSlices", 0))
        position = np.asarray(group(frame, "PlanePositionSequence").ImagePositionPatient, float)
        if (orientation.shape != (6,) or spacing.shape != (2,) or position.shape != (3,)
                or not np.all(np.isfinite(np.concatenate([orientation, spacing, position, [between]])))
                or np.any(spacing <= 0) or between < 0):
            raise ValueError("The DICOM SEG has invalid orientation, spacing, or origin.")
        if not selected:
            iop, pixel_spacing, reported_step = orientation, spacing, between
        elif (not np.allclose(iop, orientation, atol=1e-5)
              or not np.allclose(pixel_spacing, spacing, atol=1e-5)
              or abs(reported_step - between) > 1e-5):
            raise ValueError("The selected segment uses inconsistent frame geometry.")
        selected.append(index)
        positions.append(position)
    if not selected:
        raise ValueError("The selected segment has no frames.")
    normal = np.cross(iop[:3], iop[3:])
    if not np.allclose([np.linalg.norm(iop[:3]), np.linalg.norm(iop[3:]), np.linalg.norm(normal)], 1, atol=1e-4):
        raise ValueError("The DICOM SEG direction cosines are invalid.")
    positions = np.asarray(positions)
    origin = positions[int(np.argmin(positions @ normal))]
    distances = (positions - origin) @ normal
    if reported_step:
        step = reported_step
    elif len(selected) > 1:
        gaps = np.diff(np.sort(distances))
        step = float(np.mean(gaps))
        if not np.allclose(gaps, step, atol=0.004):
            raise ValueError("A sparse DICOM SEG must declare its slice spacing.")
    else:
        mri_normal = mri_lps[:3, 2]
        step = float(np.linalg.norm(mri_normal))
        if abs(abs(np.dot(normal, mri_normal / step)) - 1) > 1e-4:
            raise ValueError("A single-frame DICOM SEG on a different plane needs declared slice spacing.")
        index = np.dot(origin - mri_lps[:3, 3], mri_normal / step) / step
        if abs(index - round(index)) * step > 0.025:
            raise ValueError("The single-frame SEG is between MRI slices and needs declared slice spacing.")
    if step <= 0:
        raise ValueError("The DICOM SEG has duplicate or invalid slice positions.")
    positions_in_slices = distances / step
    if max(positions_in_slices) >= 2048:
        raise ValueError("The DICOM SEG spans too many slices.")
    levels = np.rint(positions_in_slices).astype(int)
    if (len(set(levels)) != len(levels)
            or not np.allclose(positions, origin + levels[:, None] * step * normal, atol=0.025, rtol=0)):
        raise ValueError("The selected segment does not form a regular, unambiguous volume.")
    shape = (int(document.Columns), int(document.Rows), int(max(levels)) + 1)
    if min(shape) < 1 or max(shape) > 2048 or np.prod(shape, dtype=np.int64) > 256_000_000:
        raise ValueError("The DICOM SEG volume exceeds supported dimensions.")
    if count * int(document.Rows) * int(document.Columns) > 256_000_000:
        raise ValueError("The DICOM SEG pixel data exceeds the import size limit.")
    pixels = np.asarray(document.pixel_array).reshape(count, int(document.Rows), int(document.Columns))
    volume = np.zeros(shape, np.uint8)
    for index, level in zip(selected, levels, strict=True):
        volume[:, :, level] = pixels[index].T
    if not volume.any():
        raise ValueError("The selected DICOM segment is empty.")
    lps = np.eye(4)
    lps[:3, :3] = np.column_stack((iop[:3] * pixel_spacing[1], iop[3:] * pixel_spacing[0], normal * step))
    lps[:3, 3] = origin
    return nib.Nifti1Image(volume, np.diag([-1, -1, 1, 1]) @ lps)


def segmentation_main(argv):
    parser = argparse.ArgumentParser(description="Import registered binary DICOM SEG labels.")
    parser.add_argument("series", type=Path)
    parser.add_argument("lesion", type=Path)
    parser.add_argument("brain", type=Path)
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--from-pacs", action="store_true")
    parser.add_argument("--select", nargs=2, metavar=("LESION_NUMBER", "BRAIN_NUMBER"))
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)
    if not args.list and not (args.select and args.output):
        parser.error("Choose both segment numbers and an output folder.")
    images = [d for d in read_objects(args.series, args.list) if d.get("Modality") == "MR"]
    if len(images) < 2 or len({d.get("SeriesInstanceUID") for d in images}) != 1:
        raise ValueError("Choose a folder or ZIP containing one complete MRI series.")
    if any(int(d.get("NumberOfFrames", 1)) != 1 for d in images):
        raise ValueError("Use a classic single-frame MRI series for DICOM SEG import.")
    lesion, lesion_names = binary_seg(args.lesion, args.list)
    brain, brain_names = binary_seg(args.brain, args.list)
    for document in (lesion, brain):
        validate_seg_reference(document, images)
    if args.list:
        def labels(items):
            return [{"number": number, "name": name} for number, name in items.items()]
        print(json.dumps({"lesion": labels(lesion_names), "brain": labels(brain_names)}))
        return
    if args.select[0] not in lesion_names or args.select[1] not in brain_names:
        raise ValueError("A selected segment number was not found.")
    if lesion.SOPInstanceUID == brain.SOPInstanceUID and args.select[0] == args.select[1]:
        raise ValueError("Choose different segments for the lesion and brain.")
    ordered, lps = series_grid(images)
    masks = [seg_volume(d, number, lps) for d, number in zip((lesion, brain), args.select, strict=True)]
    args.output.mkdir(parents=True, exist_ok=True)
    save_scan(ordered, lps, args.output / "scan.nii.gz")
    nib.save(masks[0], args.output / "label.nii.gz")
    nib.save(masks[1], args.output / "brain.nii.gz")
    names = [table[key] for table, key in zip((lesion_names, brain_names), args.select, strict=True)]
    metadata = {
        "overview": "MRI with supplied binary lesion and brain segmentations.",
        "provenance": {
            "collection": "PACS DICOMweb" if args.from_pacs else "Local DICOM series",
            "url": "",
            "licence": "",
            **source_fields(ordered),
            "finding_label": f"{names[0]} (segment {args.select[0]})",
            "segmentation": f'Source segments “{names[0]}” and “{names[1]}”',
            "preparation": f"Study {ordered[0].StudyInstanceUID}. "
                           f"MRI series {ordered[0].SeriesInstanceUID}. "
                           f"Lesion SEG {lesion.SOPInstanceUID}, segment {args.select[0]}. "
                           f"Brain SEG {brain.SOPInstanceUID}, segment {args.select[1]}. "
                           "Verified DICOM study and Frame of Reference. "
                           "Masks mapped to the MRI display grid by nearest neighbour.",
            "space": "Source RAS coordinates",
        },
    }
    (args.output / "source.json").write_text(json.dumps(metadata, ensure_ascii=False), encoding="utf-8")


def rasterize(contours, ordered, affine):
    inverse = np.linalg.inv(affine)
    mask = np.zeros((ordered[0].Columns, ordered[0].Rows, len(ordered)), np.uint8)
    for contour in contours:
        points = np.asarray(contour.ContourData, float).reshape(-1, 3)
        if len(points) < 3 or len(points) != int(contour.NumberOfContourPoints) or not np.all(np.isfinite(points)):
            raise ValueError("The ROI has an invalid contour point list.")
        indices = nib.affines.apply_affine(inverse, points)
        slice_number = round(float(indices[:, 2].mean()))
        if not 0 <= slice_number < len(ordered) or np.max(np.abs(indices[:, 2] - slice_number)) > 0.35:
            raise ValueError("A contour falls outside the matched slice plane.")
        if any(str(image.ReferencedSOPInstanceUID) != str(ordered[slice_number].SOPInstanceUID)
               for image in getattr(contour, "ContourImageSequence", [])):
            raise ValueError("A contour references a different source image than its matched slice.")
        if np.any(indices[:, :2] < -0.5) or np.any(indices[:, :2] > (np.array(mask.shape[:2]) - 0.5)):
            raise ValueError("A contour falls outside the matched image field.")
        u, v = polygon(indices[:, 0], indices[:, 1], shape=mask.shape[:2])
        if contour.ContourGeometricType == "CLOSEDPLANAR_XOR":
            mask[u, v, slice_number] ^= 1
        else:
            mask[u, v, slice_number] = 1
    if not mask.any():
        raise ValueError("The matched ROI is empty.")
    return mask


def matching_regions(rt, ordered, same_study):
    study = str(ordered[0].StudyInstanceUID)
    frame_uid = str(ordered[0].FrameOfReferenceUID)
    if (same_study and str(rt.StudyInstanceUID) != study
            or any(str(frame.StudyInstanceUID) != study for frame in ordered)):
        raise ValueError("The structure set and images belong to different DICOM studies.")
    if any(str(frame.FrameOfReferenceUID) != frame_uid for frame in ordered):
        raise ValueError("The image series contains more than one DICOM frame of reference.")
    validate_patient_identity(rt, ordered)
    regions = {}
    for roi in rt.StructureSetROISequence:
        if str(roi.ReferencedFrameOfReferenceUID) != frame_uid:
            continue
        sequences = [item.ContourSequence for item in getattr(rt, "ROIContourSequence", [])
                     if item.ReferencedROINumber == roi.ROINumber and hasattr(item, "ContourSequence")]
        if len(sequences) != 1 or not sequences[0]:
            continue
        types = {contour.ContourGeometricType for contour in sequences[0]}
        if types not in ({"CLOSED_PLANAR"}, {"CLOSEDPLANAR_XOR"}):
            continue
        number = str(roi.ROINumber)
        if number in regions:
            raise ValueError("The structure set has duplicate ROI numbers.")
        regions[number] = (str(roi.ROIName), sequences[0])
    return regions


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("series", type=Path, help="Folder or ZIP containing the DICOM series")
    parser.add_argument("rtstruct", type=Path)
    parser.add_argument("roi", nargs="?")
    parser.add_argument("output", nargs="?", type=Path)
    parser.add_argument("--list-rois", action="store_true")
    parser.add_argument("--roi-number", action="store_true")
    args = parser.parse_args()
    if not args.list_rois and (args.roi is None or args.output is None):
        parser.error("Choose a region and output folder.")
    rt = pydicom.dcmread(args.rtstruct)
    if getattr(rt, "SOPClassUID", None) != RTStructureSetStorage:
        raise ValueError("Choose a DICOM RT Structure Set file.")
    refs = {
        (str(f.FrameOfReferenceUID), str(x.SeriesInstanceUID))
        for f in getattr(rt, "ReferencedFrameOfReferenceSequence", [])
        for study in getattr(f, "RTReferencedStudySequence", [])
        for x in study.RTReferencedSeriesSequence
    }
    if len(refs) != 1:
        raise ValueError("This importer expects a structure set linked to one image series.")
    frame_uid, series_uid = refs.pop()
    ordered, lps = series_grid(read_stack(args.series, series_uid))
    if str(ordered[0].FrameOfReferenceUID) != frame_uid:
        raise ValueError("The structure set references a different DICOM frame of reference.")
    if len({str(frame.SOPInstanceUID) for frame in ordered}) != len(ordered):
        raise ValueError("The image series has duplicate DICOM instances.")
    regions = matching_regions(rt, ordered, same_study=args.list_rois or args.roi_number)
    if args.list_rois:
        if not regions:
            raise ValueError("There are no closed planar contours in the selected series frame.")
        print(json.dumps([{"number": key, "name": row[0]} for key, row in regions.items()]))
        return
    if args.roi_number:
        matches = [regions[args.roi]] if args.roi in regions else []
    else:
        matches = [row for row in regions.values() if row[0].casefold() == args.roi.casefold()]
    if len(matches) != 1:
        raise ValueError("The selected region is absent or ambiguous in this image series.")
    name, contours = matches[0]
    mask = rasterize(contours, ordered, lps)
    ras = np.diag([-1, -1, 1, 1]) @ lps
    args.output.mkdir(parents=True, exist_ok=True)
    save_scan(ordered, lps, args.output / "scan.nii.gz")
    nib.save(nib.Nifti1Image(mask, ras), args.output / "label.nii.gz")
    if args.roi_number:
        metadata = {
            "overview": "MRI with a supplied DICOM RT Structure Set contour.",
            "provenance": {
                "collection": "Local DICOM series",
                "url": "",
                "licence": "",
                **source_fields(ordered),
                "finding_label": f"{name} (ROI {args.roi})",
                "segmentation": name,
                "preparation": f"Rasterized RTSTRUCT ROI {args.roi} in the referenced image grid. "
                               f"Source series UID {series_uid}. Structure set UID {rt.SOPInstanceUID}.",
                "space": "Source RAS coordinates",
            },
        }
        (args.output / "source.json").write_text(json.dumps(metadata), encoding="utf-8")
    print(f"Aligned {len(ordered)} DICOM slices with {len(np.unique(np.where(mask)[2]))} annotated ROI slices.")


if __name__ == "__main__":
    try:
        if sys.argv[1:2] == ["seg"]:
            segmentation_main(sys.argv[2:])
        elif sys.argv[1:2] == ["preview-mri"]:
            preview_mri(sys.argv[2:])
        else:
            main()
    except (ValueError, OSError, BadZipFile, pydicom.errors.InvalidDicomError) as error:
        raise SystemExit(str(error)) from None

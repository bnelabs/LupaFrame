"""Read one classic single-frame DICOM series and a matching planar RT Structure Set."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

import nibabel as nib
import numpy as np
import pydicom
from skimage.draw import polygon


def read_stack(source, reference):
    frames = []

    def add(dataset):
        if getattr(dataset, "SeriesInstanceUID", "") == reference:
            if int(getattr(dataset, "NumberOfFrames", 1)) != 1:
                raise ValueError("Use dcm2niix to convert an Enhanced multi-frame series first.")
            if "PixelData" in dataset:
                frames.append(dataset)

    if source.is_file():
        with ZipFile(source) as archive:
            for name in archive.namelist():
                if name.lower().endswith(".dcm"):
                    add(pydicom.dcmread(BytesIO(archive.read(name))))
    else:
        for path in source.rglob("*"):
            if path.is_file():
                try:
                    dataset = pydicom.dcmread(path)
                except pydicom.errors.InvalidDicomError:
                    continue
                add(dataset)
    if len(frames) < 2:
        raise ValueError("The referenced image series is incomplete.")
    return frames


def series_grid(frames):
    iop = np.array(frames[0].ImageOrientationPatient, dtype=float)
    normal = np.cross(iop[:3], iop[3:])
    ordered = sorted(frames, key=lambda d: np.dot(d.ImagePositionPatient, normal))
    positions = np.stack([np.asarray(x.ImagePositionPatient, float) for x in ordered])
    step = (positions[-1] - positions[0]) / (len(positions) - 1)
    if not np.allclose(np.diff(positions, axis=0), step, atol=0.08):
        raise ValueError("The image series has irregular slice positions.")
    spacing = np.asarray(ordered[0].PixelSpacing, float)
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


def rasterize(rt, roi_name, ordered, affine):
    roi = next((roi for roi in rt.StructureSetROISequence if roi.ROIName.casefold() == roi_name.casefold()), None)
    if roi is None:
        raise ValueError("The requested ROI is absent.")
    if any(str(frame.FrameOfReferenceUID) != str(roi.ReferencedFrameOfReferenceUID) for frame in ordered):
        raise ValueError("The ROI and series use different DICOM frames of reference.")
    inverse = np.linalg.inv(affine)
    mask = np.zeros((ordered[0].Columns, ordered[0].Rows, len(ordered)), np.uint8)
    contours = next(item.ContourSequence for item in rt.ROIContourSequence if item.ReferencedROINumber == roi.ROINumber)
    for contour in contours:
        if contour.ContourGeometricType not in {"CLOSED_PLANAR", "CLOSEDPLANAR_XOR"}:
            raise ValueError("The ROI contains a contour other than a closed planar polygon.")
        points = np.asarray(contour.ContourData, float).reshape(-1, 3)
        indices = nib.affines.apply_affine(inverse, points)
        slice_number = round(float(indices[:, 2].mean()))
        if not 0 <= slice_number < len(ordered) or np.max(np.abs(indices[:, 2] - slice_number)) > 0.35:
            raise ValueError("A contour falls outside the matched slice plane.")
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("series", type=Path, help="Folder or ZIP containing the DICOM series")
    parser.add_argument("rtstruct", type=Path)
    parser.add_argument("roi")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    rt = pydicom.dcmread(args.rtstruct)
    refs = {
        x.SeriesInstanceUID
        for f in rt.ReferencedFrameOfReferenceSequence
        for study in f.RTReferencedStudySequence
        for x in study.RTReferencedSeriesSequence
    }
    if len(refs) != 1:
        raise ValueError("This importer expects a structure set linked to one image series.")
    ordered, lps = series_grid(read_stack(args.series, refs.pop()))
    mask = rasterize(rt, args.roi, ordered, lps)
    signal = np.stack([
        frame.pixel_array.T.astype(np.float32) * float(getattr(frame, "RescaleSlope", 1))
        + float(getattr(frame, "RescaleIntercept", 0))
        for frame in ordered
    ], axis=2)
    ras = np.diag([-1, -1, 1, 1]) @ lps
    args.output.mkdir(parents=True, exist_ok=True)
    nib.save(nib.Nifti1Image(signal, ras), args.output / "scan.nii.gz")
    nib.save(nib.Nifti1Image(mask, ras), args.output / "label.nii.gz")
    print(f"Aligned {len(ordered)} DICOM slices with {len(np.unique(np.where(mask)[2]))} annotated ROI slices.")


if __name__ == "__main__":
    main()

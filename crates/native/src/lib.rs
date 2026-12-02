use std::{ffi::CStr, fs, io::Read, os::raw::c_char, path::Path, ptr};

use flate2::read::GzDecoder;
use lupa_case::lumbar::{self, NumberingReference};
use lupa_case::mri::Preview as MriPreview;
use lupa_case::{Demo, Mesh, Plane, Slice, decode_mesh, section};

#[repr(C)]
pub struct LfBytes {
    data: *mut u8,
    len: usize,
}

impl LfBytes {
    fn owned(data: Vec<u8>) -> Self {
        if data.is_empty() {
            return Self {
                data: ptr::null_mut(),
                len: 0,
            };
        }
        let len = data.len();
        Self {
            data: Box::into_raw(data.into_boxed_slice()).cast(),
            len,
        }
    }
}

#[repr(C)]
pub struct LfText {
    data: *const u8,
    len: usize,
}

impl From<&str> for LfText {
    fn from(text: &str) -> Self {
        Self {
            data: text.as_ptr(),
            len: text.len(),
        }
    }
}

#[repr(C)]
pub struct LfVolume {
    dimensions: [u32; 3],
    spacing_mm: [f32; 3],
    ras_origin_mm: [f32; 3],
    finding_voxel: [u32; 3],
    finding_volume_ml: f32,
    signal: *const u8,
    brain: *const u8,
    finding: *const u8,
}

#[repr(C)]
pub struct LfCaseNotes {
    overview: LfText,
    collection: LfText,
    licence: LfText,
    source_url: LfText,
    sequence: LfText,
    segmentation: LfText,
    preparation: LfText,
    case_label: LfText,
    clinic_case_id: LfText,
    mri_date: LfText,
    series_uid: LfText,
    finding_label: LfText,
    source_mri_hash: LfText,
    source_contour_hash: LfText,
}

#[repr(C)]
pub struct LfScanImage {
    dimensions: [u32; 2],
    spacing_mm: [f32; 2],
    finding_pixel: [u32; 2],
    rgba: LfBytes,
}

#[repr(C)]
pub struct LfMriGeometry {
    dimensions: [u32; 3],
    spacing_mm: [f32; 3],
    ras_origin_mm: [f32; 3],
}

#[repr(C)]
pub struct LfNumberingSource {
    fingerprint: LfText,
    study_uid: LfText,
    series_uid: LfText,
    sequence: LfText,
    mri_date: LfText,
}

#[repr(C)]
pub struct LfMeshView {
    positions: *const [f32; 3],
    vertex_count: usize,
    indices: *const u32,
    index_count: usize,
}

impl From<&Mesh> for LfMeshView {
    fn from(mesh: &Mesh) -> Self {
        Self {
            positions: mesh.positions.as_ptr(),
            vertex_count: mesh.positions.len(),
            indices: mesh.indices.as_ptr(),
            index_count: mesh.indices.len(),
        }
    }
}

pub struct NativeCase {
    active: Demo,
    targets: Option<lupa_case::targets::TargetCases>,
    numbering: Option<NumberingReference>,
}

fn read_case(path: &Path) -> Result<NativeCase, String> {
    let read = |path| fs::read(path).map_err(|error| error.to_string());
    let active = if path.is_dir() {
        Demo::decode(
            &read(path.join("demo.json"))?,
            &read(path.join("volume.gz"))?,
            &read(path.join("brain.gz"))?,
            &read(path.join("finding.gz"))?,
        )?
    } else {
        let bytes = read(path.into())?;
        if bytes.starts_with(lupa_case::targets::MAGIC) {
            let (targets, active) = lupa_case::targets::TargetCases::decode(bytes)?;
            return Ok(NativeCase {
                active,
                targets: Some(targets),
                numbering: None,
            });
        }
        if bytes.starts_with(lumbar::MAGIC) {
            let (active, numbering) = lumbar::decode(&bytes)?;
            return Ok(NativeCase {
                active,
                targets: None,
                numbering,
            });
        }
        Demo::decode_bundle(&bytes)?
    };
    Ok(NativeCase {
        active,
        targets: None,
        numbering: None,
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_requires_lumbar_numbering(case: &NativeCase) -> bool {
    case.active.metadata.provenance.requires_lumbar_numbering
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_numbering_source(case: &NativeCase) -> LfNumberingSource {
    let Some(reference) = &case.numbering else {
        return LfNumberingSource {
            fingerprint: "".into(),
            study_uid: "".into(),
            series_uid: "".into(),
            sequence: "".into(),
            mri_date: "".into(),
        };
    };
    let source = &reference.source;
    LfNumberingSource {
        fingerprint: reference.fingerprint.as_str().into(),
        study_uid: source.study_uid.as_str().into(),
        series_uid: source.series_uid.as_str().into(),
        sequence: source.sequence.as_str().into(),
        mri_date: source.mri_date.as_str().into(),
    }
}

/// The caller owns the returned handle. Pixel storage is shared with the case.
#[unsafe(no_mangle)]
pub extern "C" fn lf_case_clone_numbering_image(case: &NativeCase) -> *mut MriPreview {
    case.numbering
        .as_ref()
        .map_or(ptr::null_mut(), |reference| {
            Box::into_raw(Box::new(reference.image.clone()))
        })
}

/// Embedded catalog. The returned UTF-8 bytes are valid for the process lifetime.
#[unsafe(no_mangle)]
pub extern "C" fn lf_procedure_catalog() -> LfText {
    lupa_case::catalog::JSON.into()
}

/// The caller passes a NUL-terminated UTF-8 path and, optionally, writable error storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_case_open(path: *const c_char, error: *mut LfBytes) -> *mut NativeCase {
    let result = unsafe { CStr::from_ptr(path) }
        .to_str()
        .map_err(|_| "The case path must be UTF-8.".to_owned())
        .and_then(|path| read_case(Path::new(path)));
    match result {
        Ok(case) => Box::into_raw(Box::new(case)),
        Err(message) => {
            if let Some(error) = unsafe { error.as_mut() } {
                *error = LfBytes::owned(message.into_bytes());
            }
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_case_drop(case: *mut NativeCase) {
    if !case.is_null() {
        drop(unsafe { Box::from_raw(case) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_target_count(case: &NativeCase) -> u32 {
    case.targets
        .as_ref()
        .map_or(1, |targets| targets.target_count() as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_target_id(case: &NativeCase, index: u32) -> LfText {
    case.targets
        .as_ref()
        .and_then(|targets| targets.id(index as usize))
        .unwrap_or("")
        .into()
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_target_roster(case: &NativeCase) -> LfText {
    case.targets
        .as_ref()
        .map_or("", |targets| targets.roster_json())
        .into()
}

/// Replaces the active target and invalidates views previously borrowed from it.
#[unsafe(no_mangle)]
pub extern "C" fn lf_case_select_target(case: &mut NativeCase, index: u32) -> bool {
    let Some(targets) = &case.targets else {
        return index == 0;
    };
    let Ok(target) = targets.target(index as usize) else {
        return false;
    };
    case.active = target;
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_volume(case: &NativeCase) -> LfVolume {
    let case = &case.active;
    let grid = case.metadata.grid;
    let [signal, brain, finding] = case.volume_channels();
    LfVolume {
        dimensions: grid.dimensions.map(|size| size as u32),
        spacing_mm: grid.spacing_mm,
        ras_origin_mm: grid.ras_origin_mm,
        finding_voxel: case.metadata.finding.map(|index| index as u32),
        finding_volume_ml: case.metadata.finding_volume_ml,
        signal: signal.as_ptr(),
        brain: brain.as_ptr(),
        finding: finding.as_ptr(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_notes(case: &NativeCase) -> LfCaseNotes {
    let case = &case.active;
    let source = &case.metadata.provenance;
    LfCaseNotes {
        overview: case.metadata.overview.as_str().into(),
        collection: source.collection.as_str().into(),
        licence: source.licence.as_str().into(),
        source_url: source.url.as_str().into(),
        sequence: source.sequence.as_str().into(),
        segmentation: source.segmentation.as_str().into(),
        preparation: source.preparation.as_str().into(),
        case_label: source.case_label.as_str().into(),
        clinic_case_id: source.clinic_case_id.as_str().into(),
        mri_date: source.mri_date.as_str().into(),
        series_uid: source.series_uid.as_str().into(),
        finding_label: source.finding_label.as_str().into(),
        source_mri_hash: source.source_mri_sha256.as_str().into(),
        source_contour_hash: source.source_contour_sha256.as_str().into(),
    }
}

/// A top-left raster on the same display axes as the Rust scan viewer.
/// The caller releases `rgba` with `lf_bytes_drop`.
#[unsafe(no_mangle)]
pub extern "C" fn lf_case_scan_image(
    case: &NativeCase,
    plane: u32,
    index: u32,
    outline: bool,
) -> LfScanImage {
    let case = &case.active;
    let Some(&plane) = Plane::ALL.get(plane as usize) else {
        return LfScanImage {
            dimensions: [0; 2],
            spacing_mm: [0.0; 2],
            finding_pixel: [0; 2],
            rgba: LfBytes::owned(Vec::new()),
        };
    };
    let slice = case.slice(plane, index as usize);
    scan_image(case, plane, &slice, outline)
}

fn scan_image(case: &Demo, plane: Plane, slice: &Slice, outline: bool) -> LfScanImage {
    let finding_pixel = case
        .metadata
        .grid
        .voxel_to_pixel(plane, case.metadata.finding);
    let pixels = scan_pixels(slice, outline);
    LfScanImage {
        dimensions: [slice.width as u32, slice.height as u32],
        spacing_mm: slice.spacing_mm,
        finding_pixel: finding_pixel.map(|coordinate| coordinate as u32),
        rgba: LfBytes::owned(pixels),
    }
}

fn scan_pixels(slice: &Slice, outline: bool) -> Vec<u8> {
    let width = slice.width;
    let mut pixels = Vec::with_capacity(slice.intensity.len() * 4);
    for (index, &signal) in slice.intensity.iter().enumerate() {
        let column = index % width;
        let row = index / width;
        let boundary = outline
            && slice.finding[index] != 0
            && (column == 0
                || slice.finding[index - 1] == 0
                || column + 1 == width
                || slice.finding[index + 1] == 0
                || row == 0
                || slice.finding[index - width] == 0
                || row + 1 == slice.height
                || slice.finding[index + width] == 0);
        let pixel = if boundary {
            [78, 220, 204, 255]
        } else {
            [signal, signal, signal, 255]
        };
        pixels.extend_from_slice(&pixel);
    }
    pixels
}

pub struct Followup {
    acquired: Vec<u8>,
    days: u32,
}

/// The path points to a temporary grayscale volume prepared from one DICOM series.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_mri_preview_open(path: *const c_char) -> *mut MriPreview {
    unsafe { CStr::from_ptr(path) }
        .to_str()
        .ok()
        .and_then(|path| MriPreview::read(fs::File::open(path).ok()?))
        .map_or(ptr::null_mut(), |scan| Box::into_raw(Box::new(scan)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_mri_preview_drop(scan: *mut MriPreview) {
    if !scan.is_null() {
        drop(unsafe { Box::from_raw(scan) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_mri_preview_geometry(scan: &MriPreview) -> LfMriGeometry {
    let grid = scan.grid;
    LfMriGeometry {
        dimensions: grid.dimensions.map(|size| size as u32),
        spacing_mm: grid.spacing_mm,
        ras_origin_mm: grid.ras_origin_mm,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_mri_preview_slice(scan: &MriPreview, plane: u32, index: u32) -> LfScanImage {
    let grid = scan.grid;
    let Some(&plane) = Plane::ALL.get(plane as usize) else {
        return LfScanImage {
            dimensions: [0; 2],
            spacing_mm: [0.0; 2],
            finding_pixel: [0; 2],
            rgba: LfBytes::owned(Vec::new()),
        };
    };
    let [width, height] = grid.plane_size(plane);
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        for column in 0..width {
            let voxel = grid.pixel_to_voxel(plane, index as usize, [column, row]);
            let signal = scan.signal[grid.offset(voxel)];
            pixels.extend_from_slice(&[signal, signal, signal, 255]);
        }
    }
    LfScanImage {
        dimensions: [width as u32, height as u32],
        spacing_mm: plane.screen_axes().map(|axis| grid.spacing_mm[axis]),
        finding_pixel: [0; 2],
        rgba: LfBytes::owned(pixels),
    }
}

fn read_followup(case: &Demo, path: &Path) -> Option<Followup> {
    let mut image = GzDecoder::new(fs::File::open(path).ok()?);
    let mut header = [0u8; 48];
    image.read_exact(&mut header).ok()?;
    if &header[..8] != b"LFMRI\x02\0\0" {
        return None;
    }
    let mut fields = header[8..]
        .chunks_exact(4)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().expect("four-byte MRI header field")));
    let grid = case.metadata.grid;
    let expected = grid
        .dimensions
        .map(|size| size as u32)
        .into_iter()
        .chain(grid.spacing_mm.map(f32::to_bits))
        .chain(grid.ras_origin_mm.map(f32::to_bits));
    if !fields.by_ref().take(9).eq(expected) {
        return None;
    }
    let days = fields.next().filter(|&days| days > 0)?;
    let count = grid.voxel_count() * 2;
    let mut acquired = Vec::with_capacity(count);
    image
        .take(count as u64 + 1)
        .read_to_end(&mut acquired)
        .ok()?;
    (acquired.len() == count).then_some(Followup { acquired, days })
}

/// The path points to the two acquired MRIs on the exact case display grid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_followup_open(case: &NativeCase, path: *const c_char) -> *mut Followup {
    unsafe { CStr::from_ptr(path) }
        .to_str()
        .ok()
        .and_then(|path| read_followup(&case.active, Path::new(path)))
        .map_or(ptr::null_mut(), |followup| {
            Box::into_raw(Box::new(followup))
        })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_followup_drop(followup: *mut Followup) {
    if !followup.is_null() {
        drop(unsafe { Box::from_raw(followup) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_followup_days(followup: &Followup) -> u32 {
    followup.days
}

/// Uses the same plane orientation and focus point as the preoperative MRI.
#[unsafe(no_mangle)]
pub extern "C" fn lf_followup_scan_image(
    case: &NativeCase,
    followup: &Followup,
    plane: u32,
    index: u32,
    preoperative: bool,
    outline: bool,
) -> LfScanImage {
    let case = &case.active;
    let grid = case.metadata.grid;
    let length = grid.voxel_count();
    let Some(&plane) = Plane::ALL
        .get(plane as usize)
        .filter(|_| followup.acquired.len() == length * 2)
    else {
        return LfScanImage {
            dimensions: [0; 2],
            spacing_mm: [0.0; 2],
            finding_pixel: [0; 2],
            rgba: LfBytes::owned(Vec::new()),
        };
    };
    let offset = if preoperative { 0 } else { length };
    let volume = &followup.acquired[offset..offset + length];
    let mut slice = case.slice(plane, index as usize);
    for (pixel, intensity) in slice.intensity.iter_mut().enumerate() {
        let xy = [pixel % slice.width, pixel / slice.width];
        *intensity = volume[grid.offset(grid.pixel_to_voxel(plane, index as usize, xy))];
    }
    scan_image(case, plane, &slice, preoperative && outline)
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_mesh(case: &NativeCase, finding: bool) -> LfMeshView {
    let case = &case.active;
    if finding { &case.finding } else { &case.brain }.into()
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_stl(case: &NativeCase, plane: u32, index: u32) -> LfBytes {
    let Some(&plane) = Plane::ALL.get(plane as usize) else {
        return LfBytes::owned(Vec::new());
    };
    let section = section::build(&case.active.slice(plane, index as usize));
    LfBytes::owned(section.stl().unwrap_or_default())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_bytes_drop(bytes: LfBytes) {
    if !bytes.data.is_null() {
        drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(bytes.data, bytes.len)) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_mesh_open(path: *const c_char) -> *mut Mesh {
    unsafe { CStr::from_ptr(path) }
        .to_str()
        .ok()
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| decode_mesh(&bytes).ok())
        .map_or(ptr::null_mut(), |mesh| Box::into_raw(Box::new(mesh)))
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_mesh_view(mesh: &Mesh) -> LfMeshView {
    mesh.into()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_mesh_drop(mesh: *mut Mesh) {
    if !mesh.is_null() {
        drop(unsafe { Box::from_raw(mesh) });
    }
}

pub struct LfPhotographs {
    dimensions: [u32; 3],
    spacing_mm: [f32; 3],
    inferior_number: u32,
    stride: u32,
    rgba: Vec<u8>,
}

#[repr(C)]
pub struct LfPhotoView {
    dimensions: [u32; 3],
    spacing_mm: [f32; 3],
    inferior_number: u32,
    stride: u32,
    rgba: *const u8,
    len: usize,
}

fn read_photographs(path: &Path) -> Result<LfPhotographs, Box<dyn std::error::Error>> {
    let mut input = GzDecoder::new(fs::File::open(path)?);
    let mut header = [0; 36];
    input.read_exact(&mut header)?;
    if &header[..4] != b"LFP1" {
        return Err("Invalid photograph bundle.".into());
    }
    let word = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    let dimensions = [word(4), word(8), word(12)];
    let (inferior_number, stride) = (word(16), word(20));
    let spacing_mm = [word(24), word(28), word(32)].map(f32::from_bits);
    if dimensions.iter().any(|&size| !(2..=512).contains(&size))
        || spacing_mm
            .iter()
            .any(|&step| !(0.01..=10.0).contains(&step))
        || !(1..=8).contains(&stride)
        || inferior_number < (dimensions[2] - 1) * stride
    {
        return Err("Invalid photograph grid.".into());
    }
    let length = dimensions
        .map(|size| size as usize)
        .into_iter()
        .product::<usize>()
        * 4;
    if length > 256 * 1024 * 1024 {
        return Err("Photograph grid is too large.".into());
    }
    let mut rgba = vec![0; length];
    input.read_exact(&mut rgba)?;
    if input.read(&mut [0])? != 0 {
        return Err("Unexpected photograph bundle data.".into());
    }
    Ok(LfPhotographs {
        dimensions,
        spacing_mm,
        inferior_number,
        stride,
        rgba,
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_photographs_open(path: *const c_char) -> *mut LfPhotographs {
    unsafe { CStr::from_ptr(path) }
        .to_str()
        .ok()
        .and_then(|path| read_photographs(Path::new(path)).ok())
        .map_or(ptr::null_mut(), |photos| Box::into_raw(Box::new(photos)))
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_photographs_view(photos: &LfPhotographs) -> LfPhotoView {
    LfPhotoView {
        dimensions: photos.dimensions,
        spacing_mm: photos.spacing_mm,
        inferior_number: photos.inferior_number,
        stride: photos.stride,
        rgba: photos.rgba.as_ptr(),
        len: photos.rgba.len(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_photographs_drop(photos: *mut LfPhotographs) {
    if !photos.is_null() {
        drop(unsafe { Box::from_raw(photos) });
    }
}

pub struct NativeProcedure {
    model: lupa_case::procedure::Procedure,
    mesh: Option<Mesh>,
}

#[repr(C)]
pub struct LfProcedureInfo {
    label: LfText,
    age_years: u32,
    source: LfText,
    source_url: LfText,
    series_uid: LfText,
    dimensions: [u32; 3],
    spacing_mm: [f32; 3],
    scene_origin_ras_mm: [f32; 3],
    tool_path_ras_mm: [[f32; 3]; 2],
}

#[repr(C)]
pub struct LfProcedureSlice {
    rgba: LfBytes,
    size: [u32; 2],
    spacing_mm: [f32; 2],
}

/// The caller passes a NUL-terminated UTF-8 path and, optionally, writable error storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_procedure_open(
    path: *const c_char,
    error: *mut LfBytes,
) -> *mut NativeProcedure {
    let result = unsafe { CStr::from_ptr(path) }
        .to_str()
        .map_err(|_| "The reference folder path must be UTF-8.".to_owned())
        .and_then(|path| lupa_case::procedure::Procedure::open(Path::new(path)));
    match result {
        Ok(model) => Box::into_raw(Box::new(NativeProcedure { model, mesh: None })),
        Err(message) => {
            if let Some(error) = unsafe { error.as_mut() } {
                *error = LfBytes::owned(message.into_bytes());
            }
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_procedure_drop(procedure: *mut NativeProcedure) {
    if !procedure.is_null() {
        drop(unsafe { Box::from_raw(procedure) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_procedure_info(procedure: &NativeProcedure) -> LfProcedureInfo {
    let reference = &procedure.model.reference;
    LfProcedureInfo {
        label: reference.label.as_str().into(),
        age_years: u32::from(reference.age_years),
        source: reference.source.as_str().into(),
        source_url: reference.source_url.as_str().into(),
        series_uid: reference.source_series_uid.as_str().into(),
        dimensions: reference.grid.dimensions.map(|size| size as u32),
        spacing_mm: reference.grid.spacing_mm,
        scene_origin_ras_mm: procedure.model.origin_ras_mm(),
        tool_path_ras_mm: reference.tool_path_ras_mm,
    }
}

#[repr(C)]
pub struct LfProcedureStep {
    tip_ras_mm: [f32; 3],
    bone_changed: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_procedure_seek(
    procedure: &mut NativeProcedure,
    progress: f32,
    diameter_mm: f32,
) -> LfProcedureStep {
    let bone_changed = procedure.model.seek(progress, diameter_mm);
    LfProcedureStep {
        tip_ras_mm: procedure.model.tip_ras_mm(),
        bone_changed,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_procedure_removed_mm3(procedure: &NativeProcedure) -> f32 {
    procedure.model.removed_mm3()
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_procedure_mesh(procedure: &mut NativeProcedure, original: bool) -> LfMeshView {
    LfMeshView::from(&*procedure.mesh.insert(procedure.model.mesh(original)))
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_procedure_slice(
    procedure: &NativeProcedure,
    plane: u32,
    index: u32,
    overlay: bool,
) -> LfProcedureSlice {
    let Some(&plane) = Plane::ALL.get(plane as usize) else {
        return LfProcedureSlice {
            rgba: LfBytes::owned(Vec::new()),
            size: [0; 2],
            spacing_mm: [0.0; 2],
        };
    };
    let section = procedure.model.section(plane, index as usize, overlay);
    LfProcedureSlice {
        rgba: LfBytes::owned(section.rgba),
        size: section.size.map(|size| size as u32),
        spacing_mm: section.spacing_mm,
    }
}

#[cfg(test)]
mod tests {
    use lupa_case::Grid;

    use super::{MriPreview, lf_bytes_drop, lf_mri_preview_slice, scan_pixels};

    #[test]
    fn grayscale_preview_keeps_voxel_orientation_in_each_plane() {
        let preview = MriPreview {
            grid: Grid {
                dimensions: [2, 3, 4],
                spacing_mm: [0.5, 1.0, 2.0],
                ras_origin_mm: [-5.0, -10.0, -15.0],
            },
            signal: (0..24).collect(),
        };
        for (plane, size, spacing, expected) in [
            (0, [2, 3], [0.5, 1.0], &[11, 10, 9, 8, 7, 6][..]),
            (1, [2, 4], [0.5, 2.0], &[21, 20, 15, 14, 9, 8, 3, 2]),
            (
                2,
                [3, 4],
                [1.0, 2.0],
                &[23, 21, 19, 17, 15, 13, 11, 9, 7, 5, 3, 1],
            ),
        ] {
            let image = lf_mri_preview_slice(&preview, plane, 1);
            let rgba = unsafe { std::slice::from_raw_parts(image.rgba.data, image.rgba.len) };
            let gray: Vec<_> = expected
                .iter()
                .flat_map(|&pixel| [pixel, pixel, pixel, 255])
                .collect();
            assert_eq!(image.dimensions, size);
            assert_eq!(image.spacing_mm, spacing);
            assert_eq!(rgba, gray);
            unsafe { lf_bytes_drop(image.rgba) };
        }
    }

    #[test]
    fn scan_outline_marks_only_the_label_boundary() {
        let mut finding = vec![0; 25];
        for row in 1..=3 {
            finding[row * 5 + 1..row * 5 + 4].fill(255);
        }
        let slice = lupa_case::Slice {
            width: 5,
            height: 5,
            spacing_mm: [1.0, 1.0],
            intensity: vec![140; 25],
            brain: vec![255; 25],
            finding,
        };

        let gray = [140, 140, 140, 255];
        assert_eq!(scan_pixels(&slice, false), gray.repeat(25));

        let expected = [6, 7, 8, 11, 13, 16, 17, 18];
        let pixels = scan_pixels(&slice, true);
        for (index, pixel) in pixels.chunks_exact(4).enumerate() {
            let color = if expected.contains(&index) {
                [78, 220, 204, 255]
            } else {
                gray
            };
            assert_eq!(pixel, color);
        }
    }
}

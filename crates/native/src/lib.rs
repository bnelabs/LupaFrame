use std::{ffi::CStr, fs, io::Read, os::raw::c_char, path::Path, ptr};

use flate2::read::GzDecoder;
use lupa_case::{Demo, Mesh, Plane, decode_mesh, section};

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

fn read_case(path: &Path) -> Result<Demo, String> {
    let read = |path| fs::read(path).map_err(|error| error.to_string());
    if path.is_dir() {
        Demo::decode(
            &read(path.join("demo.json"))?,
            &read(path.join("volume.gz"))?,
            &read(path.join("brain.gz"))?,
            &read(path.join("finding.gz"))?,
        )
    } else {
        Demo::decode_bundle(&read(path.into())?)
    }
}

/// The caller passes a NUL-terminated UTF-8 path and, optionally, writable error storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lf_case_open(path: *const c_char, error: *mut LfBytes) -> *mut Demo {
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
pub unsafe extern "C" fn lf_case_drop(case: *mut Demo) {
    if !case.is_null() {
        drop(unsafe { Box::from_raw(case) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_volume(case: &Demo) -> LfVolume {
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
pub extern "C" fn lf_case_notes(case: &Demo) -> LfCaseNotes {
    let source = &case.metadata.provenance;
    LfCaseNotes {
        overview: case.metadata.overview.as_str().into(),
        collection: source.collection.as_str().into(),
        licence: source.licence.as_str().into(),
        source_url: source.url.as_str().into(),
        sequence: source.sequence.as_str().into(),
        segmentation: source.segmentation.as_str().into(),
        preparation: source.preparation.as_str().into(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_mesh(case: &Demo, finding: bool) -> LfMeshView {
    if finding { &case.finding } else { &case.brain }.into()
}

#[unsafe(no_mangle)]
pub extern "C" fn lf_case_stl(case: &Demo, plane: u32, index: u32) -> LfBytes {
    let Some(&plane) = Plane::ALL.get(plane as usize) else {
        return LfBytes::owned(Vec::new());
    };
    LfBytes::owned(section::build(&case.slice(plane, index as usize)).stl())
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

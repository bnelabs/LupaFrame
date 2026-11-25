use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

use fast_surface_nets::{
    SurfaceNetsBuffer,
    ndshape::{RuntimeShape, Shape},
    surface_nets,
};
use flate2::{Compression, write::GzEncoder};
use glam::{DMat4, DVec3, DVec4};
use nifti::{InMemNiftiObject, IntoNdArray, NiftiHeader, NiftiObject, ReaderOptions, Unit};
use serde_json::json;
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const SOURCES: [(&str, &str); 3] = [
    (
        "sub-amu02_T2w.nii.gz",
        "62e89648fffcefa185ea9b88e5a2456023cb3b6154278c5e619d9401f4be6ceb",
    ),
    (
        "sub-amu02_T2w_label-SC_seg.nii.gz",
        "79b1a5e51fc42b153d85769b24136a7699956dc000b37e9e25d82cd6c2750b21",
    ),
    (
        "sub-amu02_T2w_desc-staple_label-rootlets_dseg.nii.gz",
        "09054cffdd545b4d10f3bfbeca5c8cbabe2574471246ad83a025b3c88ae8db88",
    ),
];

fn read_source(input: &Path, (name, sha256): (&str, &str)) -> Result<InMemNiftiObject> {
    let path = input.join(name);
    if format!("{:x}", Sha256::digest(fs::read(&path)?)) != sha256 {
        return Err(format!("{name} does not match Spine Generic release r20250310.").into());
    }
    Ok(ReaderOptions::new().read_file(path)?)
}

fn geometry(header: &NiftiHeader) -> Result<([u16; 3], DMat4)> {
    let dimensions: [u16; 3] = header.dim()?.try_into()?;
    if header.xyzt_to_space()? != Unit::Mm || header.sform_code == 0 {
        return Err(
            "The atlas needs a three-dimensional NIfTI image with a millimetre RAS sform.".into(),
        );
    }
    let row = |values: [f32; 4]| DVec4::from_array(values.map(f64::from));
    let affine = DMat4::from_cols(
        row(header.srow_x),
        row(header.srow_y),
        row(header.srow_z),
        DVec4::W,
    )
    .transpose();
    if !affine.is_finite() || affine.determinant().abs() < 1e-10 {
        return Err("The NIfTI image has an invalid RAS sform.".into());
    }
    Ok((dimensions, affine))
}

fn extract_surface(voxels: &[[u32; 3]], affine: DMat4) -> Result<SurfaceNetsBuffer> {
    let Some(&first) = voxels.first() else {
        return Err("A published segmentation label has no voxels.".into());
    };
    let mut min = first;
    let mut max = first;
    for voxel in voxels {
        for axis in 0..3 {
            min[axis] = min[axis].min(voxel[axis]);
            max[axis] = max[axis].max(voxel[axis]);
        }
    }
    // A one-voxel shell closes surfaces that meet the edge of the image.
    let dimensions: [u32; 3] = std::array::from_fn(|axis| max[axis] - min[axis] + 3);
    let shape = RuntimeShape::<u32, 3>::new(dimensions);
    let mut field = vec![1.0; shape.size() as usize];
    for voxel in voxels {
        let local = std::array::from_fn(|axis| voxel[axis] - min[axis] + 1);
        field[shape.linearize(local) as usize] = -1.0;
    }
    let mut surface = SurfaceNetsBuffer::default();
    surface_nets(
        &field,
        &shape,
        [0; 3],
        dimensions.map(|size| size - 1),
        &mut surface,
    );
    let origin = DVec3::from_array(min.map(|coordinate| f64::from(coordinate) - 1.0));
    for point in &mut surface.positions {
        let voxel = DVec3::from_array(point.map(f64::from)) + origin;
        *point = affine.transform_point3(voxel).as_vec3().to_array();
    }
    if affine.determinant().is_sign_negative() {
        for triangle in surface.indices.chunks_exact_mut(3) {
            triangle.swap(1, 2);
        }
    }
    Ok(surface)
}

fn write_surface(path: &Path, surface: &SurfaceNetsBuffer, center: [f32; 3]) -> Result<()> {
    let mut writer = GzEncoder::new(fs::File::create(path)?, Compression::default());
    writer.write_all(&u32::try_from(surface.positions.len())?.to_le_bytes())?;
    writer.write_all(&u32::try_from(surface.indices.len())?.to_le_bytes())?;
    for point in &surface.positions {
        for axis in 0..3 {
            writer.write_all(&(point[axis] - center[axis]).to_le_bytes())?;
        }
    }
    for index in &surface.indices {
        writer.write_all(&index.to_le_bytes())?;
    }
    writer.finish()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [input, output] = args.as_slice() else {
        return Err(
            "Usage: lupa-prepare-cervical-atlas <source-folder> <new-output-folder>".into(),
        );
    };
    let [scan, cord, rootlets] = SOURCES.map(|source| read_source(input, source));
    let (scan, cord, rootlets) = (scan?, cord?, rootlets?);
    let (dimensions, affine) = geometry(scan.header())?;
    for header in [cord.header(), rootlets.header()] {
        let (label_dimensions, label_affine) = geometry(header)?;
        if label_dimensions != dimensions || !label_affine.abs_diff_eq(affine, 0.0001) {
            return Err(
                "The T2 MRI, spinal cord and nerve labels must share the same voxel grid.".into(),
            );
        }
    }
    let mut voxels: [Vec<[u32; 3]>; 8] = std::array::from_fn(|_| Vec::new());
    for (index, &value) in cord.into_volume().into_ndarray::<u8>()?.indexed_iter() {
        if value == 1 {
            voxels[0].push([index[0] as u32, index[1] as u32, index[2] as u32]);
        }
    }
    for (index, &value) in rootlets.into_volume().into_ndarray::<u8>()?.indexed_iter() {
        if (2..=8).contains(&value) {
            voxels[usize::from(value - 1)].push([
                index[0] as u32,
                index[1] as u32,
                index[2] as u32,
            ]);
        }
    }
    let surfaces = voxels
        .iter()
        .map(|label| extract_surface(label, affine))
        .collect::<Result<Vec<_>>>()?;
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for point in surfaces.iter().flat_map(|surface| &surface.positions) {
        for axis in 0..3 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let center: [f32; 3] = std::array::from_fn(|axis| (min[axis] + max[axis]) * 0.5);
    fs::create_dir(output)?;
    let mut layers = Vec::new();
    for (index, surface) in surfaces.iter().enumerate() {
        let file = format!("layer-{index}.gz");
        write_surface(&output.join(&file), surface, center)?;
        let (name, color) = if index == 0 {
            ("Spinal cord".into(), [0.85, 0.69, 0.60])
        } else {
            (
                format!("Nerve rootlets (C{})", index + 1),
                [0.94, 0.68, 0.30],
            )
        };
        println!(
            "{name}: {} vertices, {} triangles",
            surface.positions.len(),
            surface.indices.len() / 3
        );
        layers.push(json!({ "name": name, "file": file, "color": color, "visible": true }));
    }
    let manifest = json!({
        "layers": layers,
        "half_height": (max[2] - min[2]) * 0.56,
        "center_ras_mm": center,
        "provenance": {
            "collection": "Spine Generic Public Database",
            "case": "sub-amu02",
            "release": "r20250310",
            "url": "https://github.com/spine-generic/data-multi-subject/tree/r20250310",
            "credit": "Cohen-Adad et al. and Valošek et al.",
            "license": "CC-BY-4.0",
            "license_url": "https://creativecommons.org/licenses/by/4.0/",
            "sources": SOURCES.map(|(file, sha256)| json!({ "file": file, "sha256": sha256 })),
            "changes": "Converted published spinal cord and C2–C8 dorsal rootlet labels to surfaces in the source MRI coordinates. Omitted label 9, outside the documented C2–C8 scope. Centered the mesh scene for display."
        }
    });
    fs::write(
        output.join("atlas.json"),
        serde_json::to_string_pretty(&manifest)? + "\n",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn surfaces_close_at_the_edge_of_the_working_grid() {
        let mask = [[0, 0, 0], [1, 0, 0], [0, 1, 0]];
        let affine = DMat4::from_scale(DVec3::new(-0.8, 0.8, 0.8));
        let surface = extract_surface(&mask, affine).unwrap();
        let mut counts = HashMap::new();
        let mut signed_volume = 0.0;
        for face in surface.indices.chunks_exact(3) {
            for (start, end) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
                *counts.entry([start.min(end), start.max(end)]).or_insert(0) += 1;
            }
            let point =
                |index: u32| DVec3::from_array(surface.positions[index as usize].map(f64::from));
            let [a, b, c] = [point(face[0]), point(face[1]), point(face[2])];
            signed_volume += a.dot(b.cross(c)) / 6.0;
        }
        assert!(!counts.is_empty());
        assert!(counts.values().all(|&count| count == 2));
        assert!(signed_volume > 0.0);
    }
}

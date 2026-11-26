use std::{
    env, fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

use fast_surface_nets::{SurfaceNetsBuffer, ndshape::RuntimeShape, surface_nets};
use flate2::{Compression, write::GzEncoder};
use lupa_case::procedure::retain_largest_component;
use nifti::{IntoNdArray, NiftiObject, ReaderOptions, Unit};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Volume {
    dimensions: [usize; 3],
    spacing: [f32; 3],
    origin: [f32; 3],
    samples: Vec<i16>,
}

impl Volume {
    fn read(path: &Path) -> Result<Self> {
        let object = ReaderOptions::new().read_file(path)?;
        let header = object.header();
        let dims: [u16; 3] = header.dim()?.try_into()?;
        let dimensions = dims.map(usize::from);
        let rows = [header.srow_x, header.srow_y, header.srow_z];
        let spacing = std::array::from_fn(|axis| rows[axis][axis]);
        let origin = rows.map(|row| row[3]);
        if header.sform_code == 0
            || header.xyzt_to_space()? != Unit::Mm
            || rows.iter().enumerate().any(|(axis, row)| {
                row.iter().any(|v| !v.is_finite())
                    || !(0.05..=5.0).contains(&row[axis])
                    || (0..3).any(|i| i != axis && row[i].abs() > 0.000001)
            })
            || dims.iter().any(|value| !(3..=512).contains(value))
            || dimensions.iter().product::<usize>() > 24_000_000
        {
            return Err("Use an axis-aligned scalar RAS volume with millimetre sform.".into());
        }
        let image = object.into_volume().into_ndarray::<i16>()?;
        let mut samples = Vec::with_capacity(image.len());
        for z in 0..dimensions[2] {
            for y in 0..dimensions[1] {
                for x in 0..dimensions[0] {
                    samples.push(image[[x, y, z]]);
                }
            }
        }
        Ok(Self {
            dimensions,
            spacing,
            origin,
            samples,
        })
    }

    fn center(&self) -> [f32; 3] {
        std::array::from_fn(|axis| {
            self.origin[axis] + (self.dimensions[axis] - 1) as f32 * self.spacing[axis] * 0.5
        })
    }
}

fn fill_axial_holes(mask: &mut [bool], width: usize, height: usize) {
    let stride = width * height;
    let mut exterior = vec![false; stride];
    let mut queue = Vec::with_capacity(stride);
    for plane in mask.chunks_exact_mut(stride) {
        exterior.fill(false);
        queue.clear();
        for y in 0..height {
            for x in 0..width {
                if x == 0 || x + 1 == width || y == 0 || y + 1 == height {
                    let at = x + width * y;
                    if !plane[at] {
                        exterior[at] = true;
                        queue.push(at);
                    }
                }
            }
        }
        let mut next = 0;
        while next < queue.len() {
            let at = queue[next];
            let x = at % width;
            let y = at / width;
            let mut visit = |position: usize| {
                if !plane[position] && !std::mem::replace(&mut exterior[position], true) {
                    queue.push(position);
                }
            };
            if x > 0 {
                visit(at - 1);
            }
            if x + 1 < width {
                visit(at + 1);
            }
            if y > 0 {
                visit(at - width);
            }
            if y + 1 < height {
                visit(at + width);
            }
            next += 1;
        }
        for (interior, air) in plane.iter_mut().zip(&exterior) {
            *interior = !air;
        }
    }
}

fn soften(field: &mut Vec<f32>, dimensions: [usize; 3]) {
    let [width, height, depth] = dimensions;
    let mut filtered = vec![1.0; field.len()];
    let offsets = [1, width, width * height];
    let kernel = [0.06136f32, 0.24477, 0.38774, 0.24477, 0.06136];
    for axis in 0..3 {
        for z in 2..depth - 2 {
            for y in 2..height - 2 {
                for x in 2..width - 2 {
                    let start = x + width * (y + height * z) - 2 * offsets[axis];
                    let at = start + 2 * offsets[axis];
                    filtered[at] = kernel
                        .iter()
                        .enumerate()
                        .map(|(i, weight)| field[start + i * offsets[axis]] * weight)
                        .sum();
                }
            }
        }
        std::mem::swap(field, &mut filtered);
    }
}

fn exterior(volume: &Volume, center: [f32; 3]) -> SurfaceNetsBuffer {
    let [width, height, _] = volume.dimensions;
    let mut mask = volume
        .samples
        .iter()
        .map(|&hu| hu > -370)
        .collect::<Vec<_>>();
    retain_largest_component(&mut mask, volume.dimensions);
    fill_axial_holes(&mut mask, width, height);

    // Padding closes the crop. The exterior alone receives a display filter.
    // The simulation and linked CT retain the original reference sample values.
    const PADDING: usize = 3;
    let padded = volume.dimensions.map(|size| size + 2 * PADDING);
    let [padded_width, padded_height, _] = padded;
    let mut field = vec![1.0; padded.iter().product()];
    for (index, _) in mask.iter().enumerate().filter(|(_, inside)| **inside) {
        let x = index % width + PADDING;
        let y = index / width % height + PADDING;
        let z = index / (width * height) + PADDING;
        field[x + padded_width * (y + padded_height * z)] = -1.0;
    }
    soften(&mut field, padded);
    let padded = padded.map(|size| size as u32);
    let mut mesh = SurfaceNetsBuffer::default();
    surface_nets(
        &field,
        &RuntimeShape::<u32, 3>::new(padded),
        [0; 3],
        padded.map(|size| size - 1),
        &mut mesh,
    );
    for point in &mut mesh.positions {
        for axis in 0..3 {
            point[axis] = volume.origin[axis]
                + (point[axis] - PADDING as f32) * volume.spacing[axis]
                - center[axis];
        }
    }
    mesh
}

fn write_outline(path: &Path, mesh: &SurfaceNetsBuffer) -> Result<()> {
    if mesh.indices.is_empty() {
        return Err("No exterior surface could be extracted.".into());
    }
    let mut output = GzEncoder::new(
        BufWriter::new(fs::File::create(path)?),
        Compression::default(),
    );
    output.write_all(&u32::try_from(mesh.positions.len())?.to_le_bytes())?;
    output.write_all(&u32::try_from(mesh.indices.len())?.to_le_bytes())?;
    for value in mesh.positions.iter().flatten() {
        output.write_all(&value.to_le_bytes())?;
    }
    for index in &mesh.indices {
        output.write_all(&index.to_le_bytes())?;
    }
    output.finish()?;
    Ok(())
}

fn main() -> Result<()> {
    let arguments = env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let [head, context, manifest, output] = arguments.as_slice() else {
        return Err("Usage: lupa-prepare-procedure HEAD_RAS.nii.gz CONTEXT_RAS.nii.gz MANIFEST.json NEW_OUTPUT_DIRECTORY".into());
    };
    let head = Volume::read(head)?;
    let context = Volume::read(context)?;
    let mut metadata: Value = serde_json::from_slice(&fs::read(manifest)?)?;
    if !metadata.is_object() {
        return Err("Use a reference metadata object.".into());
    }
    metadata["dimensions"] = json!(head.dimensions);
    metadata["spacing_mm"] = json!(head.spacing);
    metadata["ras_origin_mm"] = json!(head.origin);
    let outline = exterior(&context, head.center());
    fs::create_dir(output)?;
    let mut voxels = GzEncoder::new(
        BufWriter::new(fs::File::create(output.join("ct.gz"))?),
        Compression::default(),
    );
    for sample in head.samples {
        voxels.write_all(&sample.to_le_bytes())?;
    }
    voxels.finish()?;
    write_outline(&output.join("outline.gz"), &outline)?;
    let mut data = serde_json::to_vec_pretty(&metadata)?;
    data.push(b'\n');
    fs::write(output.join("reference.json"), data)?;
    println!(
        "Prepared {:?}, {} exterior triangles",
        head.dimensions,
        outline.indices.len() / 3
    );
    Ok(())
}

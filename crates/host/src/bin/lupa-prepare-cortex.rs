use std::{env, fs, io::Write, path::Path};

use flate2::{Compression, write::GzEncoder};
use glam::Vec3;
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const INPUTS: [(&str, &str); 2] = [
    (
        "lh",
        "5612fd672c43df2ad0df7b1ac7d5ad47007256db3973926a8d73195ef4aa9343",
    ),
    (
        "rh",
        "a0b7ae13773690365d169ed56adaef152eaf3344e1cc2542ac92459876ebf400",
    ),
];

struct Surface {
    points: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
}

fn pial(path: &Path, checksum: &str) -> Result<Surface> {
    let bytes = fs::read(path)?;
    if format!("{:x}", Sha256::digest(&bytes)) != checksum {
        return Err(format!("{} does not match the published surface.", path.display()).into());
    }
    let mut body = bytes
        .strip_prefix(&[255, 255, 254])
        .ok_or("Expected a FreeSurfer triangle surface.")?;
    let newline = body
        .iter()
        .position(|&byte| byte == b'\n')
        .ok_or("Invalid surface header.")?;
    body = &body[newline + 1..];
    // FreeSurfer writers differ on whether a blank line follows the stamp.
    body = body.strip_prefix(b"\n").unwrap_or(body);
    let integer = |slice: &[u8]| u32::from_be_bytes(slice.try_into().unwrap());
    if body.len() < 8 {
        return Err("Missing surface dimensions.".into());
    }
    let vertices = integer(&body[..4]) as usize;
    let faces = integer(&body[4..8]) as usize;
    let stop = 8 + 12 * vertices;
    if vertices == 0 || faces == 0 || body.len() < stop + 12 * faces {
        return Err("The surface data are incomplete.".into());
    }
    let points: Vec<_> = body[8..stop]
        .chunks_exact(12)
        .map(|point| {
            Vec3::from_array(std::array::from_fn(|axis| {
                f32::from_bits(integer(&point[axis * 4..axis * 4 + 4]))
            }))
        })
        .collect();
    let mut triangles: Vec<_> = body[stop..stop + 12 * faces]
        .chunks_exact(12)
        .map(|face| std::array::from_fn(|axis| integer(&face[axis * 4..axis * 4 + 4])))
        .collect();
    if points.iter().any(|position| !position.is_finite())
        || triangles
            .iter()
            .flatten()
            .any(|&index| index as usize >= vertices)
    {
        return Err("The surface has invalid points or indices.".into());
    }
    let signed_volume: f64 = triangles
        .iter()
        .map(|face| {
            let [a, b, c] = face.map(|index| points[index as usize].as_dvec3());
            a.dot(b.cross(c))
        })
        .sum();
    if signed_volume < 0.0 {
        for face in &mut triangles {
            face.swap(1, 2);
        }
    }
    Ok(Surface { points, triangles })
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [source, output] = args.as_slice() else {
        return Err("Usage: lupa-prepare-cortex <source-folder> <output-folder>".into());
    };
    let source = Path::new(source);
    let output = Path::new(output);
    let surfaces =
        INPUTS.map(|(side, checksum)| pial(&source.join(format!("{side}.pial")), checksum));
    let [left, right] = surfaces;
    let surfaces = [left?, right?];
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for &point in surfaces.iter().flat_map(|surface| &surface.points) {
        min = min.min(point);
        max = max.max(point);
    }
    let center = (min + max) * 0.5;
    fs::create_dir_all(output)?;
    for (surface, (side, _)) in surfaces.iter().zip(INPUTS) {
        let mut stream = GzEncoder::new(
            fs::File::create(output.join(format!("{side}.gz")))?,
            Compression::default(),
        );
        stream.write_all(&(surface.points.len() as u32).to_le_bytes())?;
        stream.write_all(&((surface.triangles.len() * 3) as u32).to_le_bytes())?;
        for &point in &surface.points {
            for coordinate in (point - center).to_array() {
                stream.write_all(&coordinate.to_le_bytes())?;
            }
        }
        for index in surface.triangles.iter().flatten() {
            stream.write_all(&index.to_le_bytes())?;
        }
        stream.finish()?;
        println!(
            "{side} cortex: {} vertices, {} triangles",
            surface.points.len(),
            surface.triangles.len()
        );
    }
    Ok(())
}

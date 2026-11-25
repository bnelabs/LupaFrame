use std::{
    env, fs,
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};

use fast_surface_nets::{
    SurfaceNetsBuffer,
    ndshape::{RuntimeShape, Shape},
    surface_nets,
};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use tiff::decoder::{Decoder, DecodingResult};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PHOTO_SIZE: [usize; 2] = [256, 152];
const PORTRAIT_STRIDE: u32 = 8;
const PORTRAIT_FLOOR: u32 = 2873;
const PORTRAIT_DEPTH: usize = 235;
const BODY_SAMPLE_MM: f32 = 2.64;
const SIZE: [usize; 2] = [573, 330];
const FIRST: u32 = 1256;
const LAST: u32 = 2029;
const LAYERS: [&str; 5] = ["skeleton", "lungs", "heart", "liver", "spinal-cord"];

fn tiff(path: &Path) -> Result<DecodingResult> {
    let mut reader = Decoder::new(BufReader::new(File::open(path)?))?;
    if reader.dimensions()? != (SIZE[0] as u32, SIZE[1] as u32) {
        return Err("Unexpected SIO TIFF dimensions.".into());
    }
    Ok(reader.read_image()?)
}

fn photograph(path: &Path) -> Result<Vec<u8>> {
    let mut input = GzDecoder::new(File::open(path)?);
    let mut header = [0; 36];
    input.read_exact(&mut header)?;
    let word = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
    if &header[..4] != b"LFP1"
        || [word(4), word(8), word(12), word(16), word(20)]
            != [
                PHOTO_SIZE[0] as u32,
                PHOTO_SIZE[1] as u32,
                PORTRAIT_DEPTH as u32,
                PORTRAIT_FLOOR,
                PORTRAIT_STRIDE,
            ]
    {
        return Err("Expected the source-derived Visible Human portrait grid.".into());
    }
    let mut pixels = vec![0; PHOTO_SIZE[0] * PHOTO_SIZE[1] * PORTRAIT_DEPTH * 4];
    input.read_exact(&mut pixels)?;
    Ok(pixels)
}

fn intensity(rgb: &[u8]) -> f32 {
    0.35 * f32::from(rgb[0]) + 0.52 * f32::from(rgb[1]) + 0.13 * f32::from(rgb[2])
}

#[derive(Clone, Copy, Debug)]
struct Alignment {
    signs: [f32; 2],
    translation: [f32; 2],
    correlation: f32,
}

fn correlation(samples: &[[f32; 3]], photo: &[f32], alignment: Alignment) -> f32 {
    let mut sum = [0.0f64; 5];
    for &[x, y, value] in samples {
        let image_x = (alignment.signs[0] * x + alignment.translation[0]) / BODY_SAMPLE_MM + 127.5;
        let image_y = (alignment.signs[1] * y + alignment.translation[1]) / BODY_SAMPLE_MM + 75.5;
        let mut sample = 0.0;
        if image_x >= 0.0 && image_x < 255.0 && image_y >= 0.0 && image_y < 151.0 {
            let x = image_x as usize;
            let y = image_y as usize;
            let dx = image_x - x as f32;
            let dy = image_y - y as f32;
            let i = y * PHOTO_SIZE[0] + x;
            let a = photo[i] * (1.0 - dx) + photo[i + 1] * dx;
            let b = photo[i + PHOTO_SIZE[0]] * (1.0 - dx) + photo[i + PHOTO_SIZE[0] + 1] * dx;
            sample = a * (1.0 - dy) + b * dy;
        }
        let (a, b) = (f64::from(value), f64::from(sample));
        for (moment, value) in sum.iter_mut().zip([a, b, a * a, b * b, a * b]) {
            *moment += value;
        }
    }
    let size = samples.len() as f64;
    let [a, b, aa, bb, ab] = sum;
    ((ab - a * b / size) / ((aa - a * a / size) * (bb - b * b / size)).sqrt()) as f32
}

fn locate(rgb: &[u8], photo: &[u8]) -> Alignment {
    let photo: Vec<_> = photo
        .chunks_exact(4)
        .map(|pixel| if pixel[3] > 0 { intensity(pixel) } else { 0.0 })
        .collect();
    let mut samples = Vec::new();
    for y in (3..SIZE[1] - 3).step_by(8) {
        for x in (3..SIZE[0] - 3).step_by(8) {
            let i = (y * SIZE[0] + x) * 3;
            let pixel = &rgb[i..i + 3];
            if pixel[0] > 35 && pixel[0].saturating_sub(pixel[2]) > 10 {
                samples.push([x as f32 - 286.0, y as f32 - 164.5, intensity(pixel)]);
            }
        }
    }
    let mut best = Alignment {
        signs: [-1.0, 1.0],
        translation: [0.0; 2],
        correlation: -1.0,
    };
    for signs in [[-1.0, 1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]] {
        for y in (-84..=84).step_by(4) {
            for x in (-84..=84).step_by(4) {
                let mut candidate = Alignment {
                    signs,
                    translation: [x as f32, y as f32],
                    correlation: 0.0,
                };
                candidate.correlation = correlation(&samples, &photo, candidate);
                if candidate.correlation > best.correlation {
                    best = candidate;
                }
            }
        }
    }
    let coarse = best;
    for y in -4..=4 {
        for x in -4..=4 {
            let mut candidate = coarse;
            candidate.translation[0] += x as f32;
            candidate.translation[1] += y as f32;
            candidate.correlation = correlation(&samples, &photo, candidate);
            if candidate.correlation > best.correlation {
                best = candidate;
            }
        }
    }
    best
}

fn register(sio: &Path, photo: &[u8], report: &mut impl Write) -> Result<[f32; 2]> {
    let frame = PHOTO_SIZE[0] * PHOTO_SIZE[1] * 4;
    let mut matches = Vec::new();
    for number in [1281, 1345, 1417, 1497, 1577, 1689, 1793, 1881, 1969] {
        let DecodingResult::U8(rgb) = tiff(&sio.join(format!("rgb/rgb{number}.tif")))? else {
            return Err("Expected SIO photograph RGB bytes.".into());
        };
        let index = ((PORTRAIT_FLOOR - number) / PORTRAIT_STRIDE) as usize;
        let result = locate(&rgb, &photo[index * frame..(index + 1) * frame]);
        if result.signs != [-1.0, 1.0] || result.correlation < 0.80 {
            return Err(format!("SIO slice {number} did not match the photographic body.").into());
        }
        writeln!(report, "{number}: {result:?}")?;
        matches.push(result.translation);
    }
    let translation = std::array::from_fn(|axis| {
        let mut offsets: Vec<_> = matches.iter().map(|t| t[axis]).collect();
        offsets.sort_unstable_by(f32::total_cmp);
        offsets[offsets.len() / 2]
    });
    let max_shift = matches
        .iter()
        .map(|t| f32::hypot(t[0] - translation[0], t[1] - translation[1]))
        .fold(0.0f32, f32::max);
    if max_shift > 6.0 {
        return Err(
            format!("A single reference translation leaves a {max_shift:.1} mm offset.").into(),
        );
    }
    writeln!(
        report,
        "Applied the median x/y translation {translation:?} mm. Largest difference from a section fit: {max_shift:.1} mm."
    )?;
    Ok(translation)
}

fn layer(label: u16) -> Option<usize> {
    match label {
        6501..=6504 | 6511..=6571 => Some(0),
        2006 | 2009 | 2011..=2014 | 2022 => Some(1),
        11007 | 11012 | 11014 | 11016 | 11017 => Some(2),
        3001..=3003 | 3005..=3013 => Some(3),
        4598 | 7011 => Some(4),
        _ => None,
    }
}

fn organ_coverage(sio: &Path, shape: &RuntimeShape<u32, 3>) -> Result<Vec<[u8; LAYERS.len()]>> {
    let mut coverage = vec![[0u8; LAYERS.len()]; shape.size() as usize];
    for (z, number) in (FIRST..=LAST).rev().enumerate() {
        let DecodingResult::U16(labels) = tiff(&sio.join(format!("labels/labels{number}.tif")))?
        else {
            return Err("Expected 16-bit SIO labels.".into());
        };
        for (i, value) in labels.into_iter().enumerate() {
            if let Some(layer) = layer(value) {
                let p = [(i % SIZE[0]) / 2 + 1, (i / SIZE[0]) / 2 + 1, z / 2 + 1];
                coverage[shape.linearize(p.map(|p| p as u32)) as usize][layer] += 1;
            }
        }
    }
    Ok(coverage)
}

fn write_surface(path: &Path, surface: &SurfaceNetsBuffer, translation: [f32; 2]) -> Result<()> {
    let mut archive = GzEncoder::new(File::create(path)?, Compression::default());
    archive.write_all(&u32::try_from(surface.positions.len())?.to_le_bytes())?;
    archive.write_all(&u32::try_from(surface.indices.len())?.to_le_bytes())?;
    let center =
        PORTRAIT_FLOOR as f32 - ((PORTRAIT_DEPTH - 1) as f32 * PORTRAIT_STRIDE as f32) * 0.5;
    for &[x, y, z] in &surface.positions {
        let mm = [
            286.0 - ((x - 1.0) * 2.0 + 0.5) + translation[0],
            (y - 1.0) * 2.0 + 0.5 - 164.5 + translation[1],
            center - LAST as f32 + (z - 1.0) * 2.0 + 0.5,
        ];
        for coordinate in mm {
            archive.write_all(&coordinate.to_le_bytes())?;
        }
    }
    // Reflecting the source column direction also reverses its triangle winding.
    for triangle in surface.indices.chunks_exact(3) {
        for index in [triangle[0], triangle[2], triangle[1]] {
            archive.write_all(&index.to_le_bytes())?;
        }
    }
    archive.finish()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [sio, portrait, output] = args.as_slice() else {
        return Err(
            "Usage: lupa-prepare-sio <extracted SIO directory> <body.rgba.gz> <output folder>"
                .into(),
        );
    };
    let (sio, output) = (Path::new(sio), Path::new(output));
    fs::create_dir_all(output)?;
    let photo = photograph(Path::new(portrait))?;
    let mut report = BufWriter::new(File::create(output.join("sio-registration.txt"))?);
    let translation = register(sio, &photo, &mut report)?;
    report.flush()?;
    let dimensions = [
        SIZE[0].div_ceil(2) as u32 + 2,
        SIZE[1].div_ceil(2) as u32 + 2,
        (LAST - FIRST + 1).div_ceil(2) + 2,
    ];
    let shape = RuntimeShape::<u32, 3>::new(dimensions);
    let coverage = organ_coverage(sio, &shape)?;
    let mut surface = SurfaceNetsBuffer::default();
    let mut field = vec![0.5; coverage.len()];
    for (layer, name) in LAYERS.into_iter().enumerate() {
        for (value, channels) in field.iter_mut().zip(&coverage) {
            *value = 0.44 - f32::from(channels[layer]) / 8.0;
        }
        surface_nets(
            &field,
            &shape,
            [0; 3],
            dimensions.map(|value| value - 1),
            &mut surface,
        );
        if surface.indices.is_empty() {
            return Err(format!("The SIO dataset yielded no surface for {name}.").into());
        }
        write_surface(&output.join(format!("{name}.gz")), &surface, translation)?;
        println!("{name}: {} triangles", surface.indices.len() / 3);
    }
    Ok(())
}

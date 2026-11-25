use std::{
    env, fs,
    io::{BufWriter, Cursor, Write},
    path::Path,
};

use fast_surface_nets::{
    SurfaceNetsBuffer,
    ndshape::{RuntimeShape, Shape},
    surface_nets,
};
use flate2::{Compression, write::GzEncoder};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy)]
struct Layout {
    size: [usize; 2],
    crop: [usize; 2],
    bin: usize,
    top: u32,
    bottom: u32,
    stride: u32,
    shell_bin: usize,
}

const HEAD: Layout = Layout {
    size: [496, 404],
    crop: [520, 188],
    bin: 2,
    top: 1001,
    bottom: 1231,
    stride: 2,
    shell_bin: 2,
};
const BODY: Layout = Layout {
    size: [256, 152],
    crop: [0, 0],
    bin: 8,
    top: 1001,
    bottom: 2873,
    stride: 8,
    shell_bin: 1,
};

impl Layout {
    fn spacing(self) -> [f32; 3] {
        [
            self.bin as f32 * 0.33,
            self.bin as f32 * 0.33,
            self.stride as f32,
        ]
    }
}

fn neighbors(index: usize, size: [usize; 2]) -> [Option<usize>; 4] {
    let [width, height] = size;
    let x = index % width;
    let y = index / width;
    [
        (x > 0).then(|| index - 1),
        (x + 1 < width).then_some(index + 1),
        (y > 0).then(|| index - width),
        (y + 1 < height).then_some(index + width),
    ]
}

fn specimen_mask(rgb: &[[u8; 3]], size: [usize; 2], keep_limbs: bool) -> Vec<u8> {
    let [width, height] = size;
    let mut warm: Vec<bool> = rgb
        .iter()
        .map(|&[r, g, b]| r.saturating_sub(b) > 7 && g.saturating_sub(b) > 1 && r > 32)
        .collect();
    let mut components = Vec::new();
    let mut component = Vec::new();
    for seed in 0..warm.len() {
        if !warm[seed] {
            continue;
        }
        component.clear();
        warm[seed] = false;
        component.push(seed);
        let mut cursor = 0;
        while cursor < component.len() {
            for next in neighbors(component[cursor], size).into_iter().flatten() {
                if warm[next] {
                    warm[next] = false;
                    component.push(next);
                }
            }
            cursor += 1;
        }
        // The archive photographs include a ruler and numbered card below the specimen.
        let reaches_specimen = !keep_limbs
            || component
                .iter()
                .any(|&point| point / width < height * 72 / 100);
        if component.len() >= 6 && reaches_specimen {
            components.push(std::mem::take(&mut component));
        }
    }

    components.sort_unstable_by_key(|points| std::cmp::Reverse(points.len()));
    let Some(largest) = components.first() else {
        return vec![0; rgb.len()];
    };
    let minimum = if keep_limbs {
        (largest.len() / 55).max(12)
    } else {
        largest.len()
    };
    // Retain the original colors inside the silhouette, including the material in air spaces.
    let mut mask = vec![255; rgb.len()];
    let selected: Vec<_> = components
        .iter()
        .take_while(|points| points.len() >= minimum)
        .take(if keep_limbs { 3 } else { 1 })
        .flatten()
        .copied()
        .collect();
    for &point in &selected {
        mask[point] = 1;
    }
    let mut exterior = Vec::new();
    for point in 0..mask.len() {
        let x = point % width;
        let y = point / width;
        if (x == 0 || y == 0 || x + 1 == width || y + 1 == height) && mask[point] == 255 {
            mask[point] = 0;
            exterior.push(point);
        }
    }
    let mut cursor = 0;
    while cursor < exterior.len() {
        for next in neighbors(exterior[cursor], size).into_iter().flatten() {
            if mask[next] == 255 {
                mask[next] = 0;
                exterior.push(next);
            }
        }
        cursor += 1;
    }
    for point in selected {
        mask[point] = 255;
    }
    mask
}

fn section(bytes: &[u8], layout: Layout) -> Result<Vec<[u8; 3]>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut decoded = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("Invalid photograph dimensions.")?
    ];
    let info = reader.next_frame(&mut decoded)?;
    if info.width != 2048 || info.height != 1216 || info.color_type != png::ColorType::Rgb {
        return Err("Expected an original 2048 × 1216 RGB Visible Human section.".into());
    }
    let [width, height] = layout.size;
    let [left, top] = layout.crop;
    let bin = layout.bin;
    let mut rgb = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let y = top + y * bin;
            // Published row and column directions are LPS +X and -Y. Convert to RAS.
            let x = left + (width - 1 - x) * bin;
            let mut sum = [0u32; 3];
            for row in y..y + bin {
                let at = row * info.line_size + x * 3;
                for pixel in decoded[at..at + bin * 3].chunks_exact(3) {
                    for channel in 0..3 {
                        sum[channel] += u32::from(pixel[channel]);
                    }
                }
            }
            let count = (bin * bin) as u32;
            rgb.push(sum.map(|value| ((value + count / 2) / count) as u8));
        }
    }
    Ok(rgb)
}

fn extract_shell(masks: &[Vec<u8>], layout: Layout) -> SurfaceNetsBuffer {
    let [width, height] = layout.size;
    let depth = masks.len();
    let bin = layout.shell_bin;
    let spacing = layout.spacing();
    let dimensions = [
        (width / bin + 2) as u32,
        (height / bin + 2) as u32,
        (depth + 2) as u32,
    ];
    let shape = RuntimeShape::<u32, 3>::new(dimensions);
    let mut coverage = vec![0.0; shape.size() as usize];
    for (z, mask) in masks.iter().enumerate() {
        for y in 0..height / bin {
            for x in 0..width / bin {
                let inside: usize = (y * bin..(y + 1) * bin)
                    .map(|row| {
                        let at = row * width + x * bin;
                        mask[at..at + bin]
                            .iter()
                            .map(|&alpha| usize::from(alpha))
                            .sum::<usize>()
                    })
                    .sum();
                let at = shape.linearize([x as u32 + 1, y as u32 + 1, z as u32 + 1]) as usize;
                coverage[at] = inside as f32 / (255 * bin * bin) as f32;
            }
        }
    }
    let mut field = vec![0.5; coverage.len()];
    for z in 1..dimensions[2] - 1 {
        for y in 1..dimensions[1] - 1 {
            for x in 1..dimensions[0] - 1 {
                let at = shape.linearize([x, y, z]) as usize;
                let adjacent = [
                    [x - 1, y, z],
                    [x + 1, y, z],
                    [x, y - 1, z],
                    [x, y + 1, z],
                    [x, y, z - 1],
                    [x, y, z + 1],
                ];
                let surroundings: f32 = adjacent
                    .into_iter()
                    .map(|point| coverage[shape.linearize(point) as usize])
                    .sum();
                field[at] = 0.5 - (4.0 * coverage[at] + surroundings) * 0.1;
            }
        }
    }
    let mut surface = SurfaceNetsBuffer::default();
    surface_nets(
        &field,
        &shape,
        [0; 3],
        dimensions.map(|axis| axis - 1),
        &mut surface,
    );
    for point in &mut surface.positions {
        // Each shell-grid point is at the center of the source pixels it represents.
        for (axis, size) in [width, height].into_iter().enumerate() {
            point[axis] = ((point[axis] - 1.0) * bin as f32 + (bin - 1) as f32 * 0.5
                - (size - 1) as f32 * 0.5)
                * spacing[axis];
        }
        point[2] = (point[2] - 1.0 - (depth - 1) as f32 * 0.5) * spacing[2];
    }
    surface
}

fn smooth_outline(surface: &mut SurfaceNetsBuffer) {
    let mut directions = vec![[0.0f32; 3]; surface.positions.len()];
    let mut degree = vec![0u32; surface.positions.len()];
    for face in surface.indices.chunks_exact(3) {
        for &point in face {
            degree[point as usize] += 2;
        }
    }
    // A positive and then a negative pass reduce the axial terraces without drawing the model inward.
    for weight in [0.52, -0.54, 0.52, -0.54] {
        directions.fill([0.0; 3]);
        for face in surface.indices.chunks_exact(3) {
            for i in 0..3 {
                let a = face[i] as usize;
                let b = face[(i + 1) % 3] as usize;
                let c = face[(i + 2) % 3] as usize;
                for axis in 0..3 {
                    directions[a][axis] += surface.positions[b][axis] + surface.positions[c][axis];
                }
            }
        }
        for ((point, total), count) in surface.positions.iter_mut().zip(&directions).zip(&degree) {
            if *count > 0 {
                for axis in 0..3 {
                    point[axis] += weight * (total[axis] / *count as f32 - point[axis]);
                }
            }
        }
    }
}

fn component_root(links: &mut [usize], mut vertex: usize) -> usize {
    while links[vertex] != vertex {
        links[vertex] = links[links[vertex]];
        vertex = links[vertex];
    }
    vertex
}

fn keep_connected_outline(surface: &mut SurfaceNetsBuffer) {
    let mut links: Vec<_> = (0..surface.positions.len()).collect();
    let mut counts = vec![1usize; links.len()];
    for face in surface.indices.chunks_exact(3) {
        let mut root = component_root(&mut links, face[0] as usize);
        for &vertex in &face[1..] {
            let other = component_root(&mut links, vertex as usize);
            if root != other {
                if counts[root] < counts[other] {
                    links[root] = other;
                    counts[other] += counts[root];
                    root = other;
                } else {
                    links[other] = root;
                    counts[root] += counts[other];
                }
            }
        }
    }
    let main = counts
        .iter()
        .enumerate()
        .max_by_key(|(_, count)| **count)
        .map(|(index, _)| index);
    surface.indices = surface
        .indices
        .chunks_exact(3)
        .filter(|face| Some(component_root(&mut links, face[0] as usize)) == main)
        .flatten()
        .copied()
        .collect();
}

fn mix_pixel(a: &[u8], b: &[u8], weight: f32) -> [u8; 4] {
    let before = f32::from(a[3]) * (1.0 - weight);
    let after = f32::from(b[3]) * weight;
    let alpha = before + after;
    if alpha == 0.0 {
        return [0; 4];
    }
    let channel =
        |i: usize| ((f32::from(a[i]) * before + f32::from(b[i]) * after) / alpha).round() as u8;
    [channel(0), channel(1), channel(2), alpha.round() as u8]
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (source, output, body) =
        match args.as_slice() {
            [source, output] => (source, output, false),
            [source, output, flag] if flag == "--body" => (source, output, true),
            _ => return Err(
                "Usage: lupa-prepare-photographs <original PNG folder> <output folder> [--body]"
                    .into(),
            ),
        };
    let (source, output) = (Path::new(source), Path::new(output));
    let layout = if body { BODY } else { HEAD };
    let [width, height] = layout.size;
    let depth = ((layout.bottom - layout.top) / layout.stride + 1) as usize;
    fs::create_dir_all(output)?;
    let mut checks = BufWriter::new(fs::File::create(output.join("source-sha256.txt"))?);
    let mut volume = GzEncoder::new(
        fs::File::create(output.join(if body {
            "body.rgba.gz"
        } else {
            "head-neck.rgba.gz"
        }))?,
        Compression::fast(),
    );
    volume.write_all(b"LFP1")?;
    for number in [
        width as u32,
        height as u32,
        depth as u32,
        layout.bottom,
        layout.stride,
    ] {
        volume.write_all(&number.to_le_bytes())?;
    }
    for spacing in layout.spacing() {
        volume.write_all(&spacing.to_le_bytes())?;
    }
    let mut sections = Vec::with_capacity(depth);
    let mut blank = Vec::new();
    for z in 0..depth {
        let number = layout.bottom - z as u32 * layout.stride;
        let name = format!("a_vm{number}.png");
        let bytes = fs::read(source.join(&name))?;
        writeln!(checks, "{:x}  {name}", Sha256::digest(&bytes))?;
        // Two originals are blank, and two show exposed blue at the ends of the frozen blocks.
        if body && [1505, 2017, 2425, 2433].contains(&number) {
            sections.push(Vec::new());
            blank.push(z);
            continue;
        }
        let rgb = section(&bytes, layout)?;
        let mask = specimen_mask(&rgb, layout.size, body);
        let area = mask.iter().filter(|&&alpha| alpha != 0).count();
        if area == 0 || area > width * height * 3 / 4 {
            return Err(format!("Unexpected specimen outline in {name} ({area} pixels).").into());
        }
        let mut rgba = Vec::with_capacity(width * height * 4);
        for (&[r, g, b], &alpha) in rgb.iter().zip(&mask) {
            rgba.extend(if alpha == 0 {
                [0, 0, 0, 0]
            } else {
                [r, g, b, 255]
            });
        }
        sections.push(rgba);
    }
    for index in blank.iter().copied() {
        let before = (0..index)
            .rev()
            .find(|i| !blank.contains(i))
            .ok_or("Missing preceding section.")?;
        let after = (index + 1..sections.len())
            .find(|i| !blank.contains(i))
            .ok_or("Missing following section.")?;
        let weight = (index - before) as f32 / (after - before) as f32;
        sections[index] = sections[before]
            .chunks_exact(4)
            .zip(sections[after].chunks_exact(4))
            .flat_map(|(a, b)| mix_pixel(a, b, weight))
            .collect();
    }
    let mut masks = Vec::with_capacity(depth);
    for rgba in sections {
        volume.write_all(&rgba)?;
        masks.push(rgba.into_iter().skip(3).step_by(4).collect());
    }
    volume.finish()?;
    checks.flush()?;
    let mut shell = extract_shell(&masks, layout);
    if body {
        keep_connected_outline(&mut shell);
        smooth_outline(&mut shell);
    }
    if shell.indices.is_empty() {
        return Err("The photographic shell is empty.".into());
    }
    let mut mesh = GzEncoder::new(
        fs::File::create(output.join("shell.gz"))?,
        Compression::default(),
    );
    mesh.write_all(&u32::try_from(shell.positions.len())?.to_le_bytes())?;
    mesh.write_all(&u32::try_from(shell.indices.len())?.to_le_bytes())?;
    for point in &shell.positions {
        for coordinate in point {
            mesh.write_all(&coordinate.to_le_bytes())?;
        }
    }
    for index in &shell.indices {
        mesh.write_all(&index.to_le_bytes())?;
    }
    mesh.finish()?;
    println!(
        "{width} × {height} × {depth} RGB sections, {} shell triangles",
        shell.indices.len() / 3
    );
    Ok(())
}

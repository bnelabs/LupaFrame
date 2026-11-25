use std::{collections::HashMap, env, fs, io::Write, path::Path};

use flate2::{Compression, write::GzEncoder};
use glam::Vec3;
use serde::Deserialize;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Region {
    group_name: Option<String>,
    region_path: Option<String>,
    #[serde(flatten)]
    geometry: Geometry,
    #[serde(rename = "LOD")]
    lod: Option<Lod>,
}

#[derive(Deserialize)]
struct Geometry {
    #[serde(rename = "URL")]
    url: Option<serde_json::Value>,
    #[serde(rename = "Index")]
    index: Option<usize>,
}

#[derive(Deserialize)]
struct Lod {
    #[serde(rename = "Levels")]
    levels: HashMap<String, Geometry>,
}

#[derive(Deserialize)]
struct ZincMesh {
    vertices: Vec<f32>,
    faces: Vec<u32>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum MeshFile {
    Single(ZincMesh),
    Collection(Vec<ZincMesh>),
}

impl MeshFile {
    fn component(&self, index: Option<usize>) -> Option<&ZincMesh> {
        match (self, index) {
            (MeshFile::Single(mesh), None) => Some(mesh),
            (MeshFile::Collection(meshes), Some(index)) => meshes.get(index),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Mesh {
    points: Vec<Vec3>,
    indices: Vec<u32>,
}

impl Mesh {
    fn append(&mut self, part: Mesh) {
        let first = self.points.len() as u32;
        self.points.extend(part.points);
        self.indices
            .extend(part.indices.into_iter().map(|index| first + index));
    }

    fn write(&self, path: &Path, origin: Vec3) -> Result<()> {
        if self.points.is_empty() || self.indices.is_empty() {
            return Err(format!("Empty body layer: {}", path.display()).into());
        }
        let mut stream = GzEncoder::new(fs::File::create(path)?, Compression::default());
        stream.write_all(&u32::try_from(self.points.len())?.to_le_bytes())?;
        stream.write_all(&u32::try_from(self.indices.len())?.to_le_bytes())?;
        for &point in &self.points {
            for coordinate in (point - origin).to_array() {
                stream.write_all(&coordinate.to_le_bytes())?;
            }
        }
        for index in &self.indices {
            stream.write_all(&index.to_le_bytes())?;
        }
        stream.finish()?;
        Ok(())
    }
}

fn bounds(points: impl IntoIterator<Item = Vec3>) -> Option<(Vec3, Vec3)> {
    let mut points = points.into_iter();
    let first = points.next()?;
    Some(points.fold((first, first), |(lo, hi), point| {
        (lo.min(point), hi.max(point))
    }))
}

fn points(data: &ZincMesh) -> Result<Vec<Vec3>> {
    if data.vertices.is_empty() || !data.vertices.len().is_multiple_of(3) {
        return Err("Invalid SPARC vertex array.".into());
    }
    data.vertices
        .chunks_exact(3)
        .map(|p| {
            // SPARC's positive X points left and its negative Y points toward the front.
            let point = Vec3::new(-p[0], -p[1], p[2]);
            point
                .is_finite()
                .then_some(point)
                .ok_or_else(|| "Invalid SPARC point.".into())
        })
        .collect()
}

fn triangles(data: &ZincMesh, positions: Vec<Vec3>) -> Result<Mesh> {
    let mut mesh = Mesh::default();
    let mut welded = HashMap::new();
    let remap: Vec<u32> = positions
        .into_iter()
        .map(|point| {
            let key = (point * 50.0).round().as_ivec3();
            *welded.entry(key).or_insert_with(|| {
                mesh.points.push(point);
                (mesh.points.len() - 1) as u32
            })
        })
        .collect();
    let mut faces = data.faces.as_slice();
    while let Some((&flags, rest)) = faces.split_first() {
        // LibZinc writes Three.js v3 triangles, with optional per-vertex normal indices.
        let size = match flags {
            0 => 3,
            32 => 6,
            _ => return Err(format!("Unsupported SPARC surface face format {flags}.").into()),
        };
        let face = rest.get(..size).ok_or("Truncated SPARC triangle.")?;
        let [a, b, c] = [face[0], face[1], face[2]].map(|id| remap.get(id as usize).copied());
        let (Some(a), Some(b), Some(c)) = (a, b, c) else {
            return Err("Invalid SPARC surface index.".into());
        };
        if a != b && b != c && a != c {
            mesh.indices.extend_from_slice(&[a, b, c]);
        }
        faces = &rest[size..];
    }
    let origin = mesh.points[0].as_dvec3();
    let signed_volume: f64 = mesh
        .indices
        .chunks_exact(3)
        .map(|face| {
            let [a, b, c] =
                [face[0], face[1], face[2]].map(|id| mesh.points[id as usize].as_dvec3() - origin);
            a.dot(b.cross(c))
        })
        .sum();
    if signed_volume < 0.0 {
        for face in mesh.indices.chunks_exact_mut(3) {
            face.swap(1, 2)
        }
    }
    Ok(mesh)
}

fn nerve_tubes(segments: &[Vec3], radius: f32) -> Result<Mesh> {
    const SIDES: u32 = 8;
    if !segments.len().is_multiple_of(2) {
        return Err("Truncated SPARC nerve line segment.".into());
    }
    // Zinc line geometry stores explicit pairs. Its legacy faces field belongs to the surface writer.
    let mut positions = Vec::new();
    let mut shared = HashMap::new();
    let indices: Vec<u32> = segments
        .iter()
        .map(|&point| {
            *shared
                .entry((point * 1000.0).round().as_ivec3())
                .or_insert_with(|| {
                    positions.push(point);
                    (positions.len() - 1) as u32
                })
        })
        .collect();
    let mut tangents = vec![Vec3::ZERO; positions.len()];
    let mut edges = Vec::new();
    for pair in indices.chunks_exact(2) {
        let (start, end) = (pair[0], pair[1]);
        let tangent = (positions[end as usize] - positions[start as usize]).normalize_or_zero();
        if tangent == Vec3::ZERO {
            continue;
        }
        tangents[start as usize] += tangent;
        tangents[end as usize] += tangent;
        edges.push((start, end));
    }

    let mut mesh = Mesh::default();
    for (&point, &tangent) in positions.iter().zip(&tangents) {
        let direction = tangent.try_normalize().unwrap_or(Vec3::Z);
        let normal = direction
            .cross(if direction.z.abs() < 0.86 {
                Vec3::Z
            } else {
                Vec3::Y
            })
            .normalize();
        let cross = direction.cross(normal);
        for side in 0..SIDES {
            let angle = std::f32::consts::TAU * side as f32 / SIDES as f32;
            let (sine, cosine) = angle.sin_cos();
            mesh.points
                .push(point + radius * (cosine * normal + sine * cross));
        }
    }
    for (a, b) in edges {
        let (a, b) = (a * SIDES, b * SIDES);
        for side in 0..SIDES {
            let next = (side + 1) % SIDES;
            mesh.indices.extend_from_slice(&[
                a + side,
                a + next,
                b + side,
                a + next,
                b + next,
                b + side,
            ]);
        }
    }
    Ok(mesh)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [source, output] = args.as_slice() else {
        return Err("Usage: lupa-prepare-body <SPARC source folder> <output folder>".into());
    };
    let (source, output) = (Path::new(source), Path::new(output));
    let regions: Vec<Region> =
        serde_json::from_slice(&fs::read(source.join("human_body_metadata.json"))?)?;
    let mut files = HashMap::<String, MeshFile>::new();
    let mut layers = HashMap::<&str, Mesh>::new();
    let mut anchors = HashMap::new();
    let mut nerve_names = Vec::new();
    let mut spinal_levels = 0;
    for region in &regions {
        let (Some(name), Some(region_path)) = (&region.group_name, &region.region_path) else {
            continue;
        };
        let layer = match region_path.as_str() {
            "Skin" => "skin",
            "Nerves" => "nerves",
            "Brainstem" => "brainstem",
            "Bones" => "bones",
            "Heart" => "heart",
            "Lungs" => "lungs",
            "Gastrointestinal Tract" | "Bladder" => "abdomen",
            path if path.starts_with("Spinal nerves")
                && name != "dorsal root ganglion"
                && name != "dorsal root of spinal cord"
                && name != "ventral root of spinal cord"
                && name != "spinal nerve" =>
            {
                "roots"
            }
            _ => continue,
        };
        let level = if layer == "skin" || layer == "nerves" {
            "close"
        } else {
            "medium"
        };
        let geometry = region
            .lod
            .as_ref()
            .and_then(|lod| lod.levels.get(level))
            .unwrap_or(&region.geometry);
        let url = geometry
            .url
            .as_ref()
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.contains('/') && name.ends_with(".json"))
            .ok_or("SPARC mesh filename is missing or invalid.")?;
        if !files.contains_key(url) {
            let file = fs::File::open(source.join("derivatives").join(url))?;
            files.insert(
                url.to_string(),
                serde_json::from_reader(std::io::BufReader::new(file))?,
            );
        }
        let data = files[url]
            .component(geometry.index)
            .ok_or_else(|| format!("Invalid component in {url} for {name}."))?;
        let positions = points(data)?;
        if matches!(
            name.as_str(),
            "C4 spinal nerve" | "brainstem" | "Left vestibular nerve" | "Right vestibular nerve"
        ) {
            let (lo, hi) =
                bounds(positions.iter().copied()).ok_or("An atlas landmark is empty.")?;
            anchors.insert(name.as_str(), (lo + hi) * 0.5);
        }
        let part = if layer == "nerves" {
            let radius = if name.ends_with("spinal nerve") || name.contains("vestibular nerve") {
                1.1
            } else {
                0.80
            };
            let part = nerve_tubes(&positions, radius)?;
            if !part.indices.is_empty() {
                nerve_names.push(name);
            } else {
                eprintln!("No nonzero line segments for {name}.");
            }
            part
        } else {
            if layer == "roots" {
                spinal_levels += 1;
            }
            triangles(data, positions)?
        };
        let layer = match name.as_str() {
            "Left vestibular nerve" => "vestibular-left",
            "Right vestibular nerve" => "vestibular-right",
            _ => layer,
        };
        layers.entry(layer).or_default().append(part);
    }
    if spinal_levels != 31 || nerve_names.len() != 962 {
        return Err(format!(
            "Expected 31 spinal levels and 962 drawable nerve groups. Found {spinal_levels} and {}.",
            nerve_names.len()
        )
        .into());
    }
    let (lo, hi) =
        bounds(layers["skin"].points.iter().copied()).ok_or("The SPARC skin layer is empty.")?;
    if !(1400.0..2000.0).contains(&(hi.z - lo.z)) {
        return Err("Unexpected atlas scale.".into());
    }
    let origin = (lo + hi) * 0.5;
    let brainstem = anchors["brainstem"];
    let (head_lo, head_hi) = bounds(
        layers["skin"]
            .points
            .iter()
            .copied()
            .filter(|p| p.z >= brainstem.z),
    )
    .ok_or("The atlas head is empty.")?;
    let head = (head_lo + head_hi) * 0.5;

    fs::create_dir_all(output)?;
    for name in [
        "skin",
        "nerves",
        "roots",
        "brainstem",
        "bones",
        "heart",
        "lungs",
        "abdomen",
        "vestibular-left",
        "vestibular-right",
    ] {
        let mesh = &layers[name];
        mesh.write(&output.join(format!("{name}.gz")), origin)?;
        println!("{name}: {} triangles", mesh.indices.len() / 3);
    }
    let mut target_file = fs::File::create(output.join("camera-anchors.txt"))?;
    writeln!(target_file, "height {:.4}", hi.z - lo.z)?;
    for (name, point) in [
        ("head", head),
        ("neck", anchors["C4 spinal nerve"]),
        ("left-ear", anchors["Left vestibular nerve"]),
        ("right-ear", anchors["Right vestibular nerve"]),
        (
            "heart",
            bounds(layers["heart"].points.iter().copied())
                .map(|(lo, hi)| (lo + hi) * 0.5)
                .ok_or("The atlas heart is empty.")?,
        ),
    ] {
        let point = point - origin;
        writeln!(
            target_file,
            "{name} {:.4} {:.4} {:.4}",
            point.x, point.y, point.z
        )?;
    }
    let mut catalog = fs::File::create(output.join("nerve-names.txt"))?;
    for nerve in &nerve_names {
        writeln!(catalog, "{nerve}")?;
    }
    Ok(())
}

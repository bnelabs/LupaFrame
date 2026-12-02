use craft_mesh::{Corner, Error, Limits, Mesh, Part, Scene, stl};

use crate::Slice;

pub const BASE_MM: f32 = 3.0;
pub const RELIEF_MM: f32 = 1.4;

pub struct Section {
    pub positions: Vec<[f32; 3]>,
    pub accent: Vec<bool>,
}

#[derive(Clone, Copy, Default)]
struct Point {
    x: f32,
    y: f32,
    top: f32,
    inside: bool,
    finding: bool,
    boundary: bool,
}

impl Point {
    fn midpoint(self, other: Self) -> Self {
        Self {
            x: (self.x + other.x) * 0.5,
            y: (self.y + other.y) * 0.5,
            top: (self.top + other.top) * 0.5,
            finding: self.finding || other.finding,
            boundary: true,
            inside: false,
        }
    }
}

pub fn build(slice: &Slice) -> Section {
    let mut output = Section {
        positions: Vec::new(),
        accent: Vec::new(),
    };
    let [dx, dy] = slice.spacing_mm;
    let width = slice.width as isize;
    let height = slice.height as isize;
    let stride = slice.width + 2;
    let mut points = Vec::with_capacity(stride * (slice.height + 2));
    for v in -1..=height {
        for u in -1..=width {
            let sampled = u >= 0 && v >= 0 && u < width && v < height;
            let offset = (v * width + u) as usize;
            let finding = sampled && slice.finding[offset] != 0;
            points.push(Point {
                x: (u as f32 - (width - 1) as f32 * 0.5) * dx,
                y: ((height - 1) as f32 * 0.5 - v as f32) * dy,
                top: BASE_MM + if finding { RELIEF_MM } else { 0.0 },
                inside: finding || (sampled && slice.brain[offset] != 0),
                finding,
                boundary: false,
            });
        }
    }
    // Each square uses a shared diagonal. The clipped top and bottom use
    // the same edge midpoints, so the walls close the exact surface.
    for v in 0..=slice.height {
        for u in 0..=slice.width {
            let i = v * stride + u;
            let [a, b, c, d] = [
                points[i],
                points[i + stride],
                points[i + stride + 1],
                points[i + 1],
            ];
            if a.inside || b.inside || c.inside || d.inside {
                output.clip([a, b, c]);
                output.clip([a, c, d]);
            }
        }
    }
    output
}

impl Section {
    fn face(&mut self, points: [(Point, bool); 3]) {
        for (point, top) in points {
            self.positions
                .push([point.x, point.y, if top { point.top } else { 0.0 }]);
            self.accent.push(top && point.finding);
        }
    }

    fn clip(&mut self, triangle: [Point; 3]) {
        let mut polygon = [Point::default(); 4];
        let mut count = 0;
        for i in 0..3 {
            let [a, b] = [triangle[i], triangle[(i + 1) % 3]];
            if a.inside {
                polygon[count] = a;
                count += 1;
            }
            if a.inside != b.inside {
                polygon[count] = a.midpoint(b);
                count += 1;
            }
        }
        for i in 1..count.saturating_sub(1) {
            let [a, b, c] = [polygon[0], polygon[i], polygon[i + 1]];
            self.face([(a, true), (b, true), (c, true)]);
            self.face([(a, false), (c, false), (b, false)]);
        }
        for i in 0..count {
            let [a, b] = [polygon[i], polygon[(i + 1) % count]];
            if a.boundary && b.boundary {
                self.face([(a, true), (a, false), (b, false)]);
                self.face([(a, true), (b, false), (b, true)]);
            }
        }
    }

    pub fn stl(&self) -> craft_mesh::Result<Vec<u8>> {
        const HEADER_BYTES: usize = 84;
        const FACET_BYTES: usize = 50;
        const BATCH_VERTICES: usize = 4096 * 3;

        let triangles = self.positions.len() / 3;
        let too_large = || Error::TooLarge("The STL section is too large to export.".into());
        let count = u32::try_from(triangles).map_err(|_| too_large())?;
        let size = triangles
            .checked_mul(FACET_BYTES)
            .and_then(|size| size.checked_add(HEADER_BYTES))
            .ok_or_else(too_large)?;
        let mut output = Vec::new();
        output.try_reserve_exact(size).map_err(|_| too_large())?;
        output.resize(80, 0);
        let name = "LupaFrame cross-section (millimetres)";
        output[..name.len()].copy_from_slice(name.as_bytes());
        output.extend_from_slice(&count.to_le_bytes());

        // STL is a fixed header followed by independent facets. Bound the temporary
        // scene memory while encoding high-resolution slices in the browser.
        let limits = Limits::default();
        for vertices in self.positions[..triangles * 3].chunks(BATCH_VERTICES) {
            let part = Part {
                corners: (0..vertices.len() as u32).map(Corner::at).collect(),
                ..Part::default()
            };
            let mesh = Mesh {
                positions: vertices.iter().map(|vertex| vertex.map(f64::from)).collect(),
                parts: vec![part],
                ..Mesh::default()
            };
            let scene = Scene::from_meshes(vec![mesh], Vec::new());
            let encoded = stl::write_binary(&scene, name, &limits)?;
            output.extend_from_slice(&encoded[HEADER_BYTES..]);
        }
        Ok(output)
    }
}

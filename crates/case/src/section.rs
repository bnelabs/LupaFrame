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

    pub fn stl(&self) -> Vec<u8> {
        let triangles = self.positions.len() / 3;
        let mut output = vec![0; 80];
        let header = b"LupaFrame cross-section (millimetres)";
        output[..header.len()].copy_from_slice(header);
        output.reserve(4 + triangles * 50);
        output.extend_from_slice(&(triangles as u32).to_le_bytes());
        for triangle in self.positions.chunks_exact(3) {
            let [a, b, c] = [triangle[0], triangle[1], triangle[2]];
            let u = std::array::from_fn::<_, 3, _>(|i| b[i] - a[i]);
            let v = std::array::from_fn::<_, 3, _>(|i| c[i] - a[i]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let length = n.iter().map(|value| value * value).sum::<f32>().sqrt();
            for value in n {
                output.extend_from_slice(&(value / length).to_le_bytes());
            }
            for value in triangle.iter().flatten() {
                output.extend_from_slice(&value.to_le_bytes());
            }
            output.extend_from_slice(&0u16.to_le_bytes());
        }
        output
    }
}

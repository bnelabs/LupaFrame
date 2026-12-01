//! A geometric illustration of internal tumor debulking on the prepared meningioma scan.

use fast_surface_nets::{SurfaceNetsBuffer, ndshape::RuntimeShape, surface_nets};
use glam::Vec3;

use crate::{Demo, Grid, Mesh};

const SUBDIVISIONS: usize = 2;
const APERTURE_AXIS: Vec3 = Vec3::new(0.24, 0.89, 0.38);

pub struct Resection {
    original: Vec<f32>,
    field: Vec<f32>,
    sample_positions: Vec<Vec3>,
    labeled_voxels: Vec<Vec3>,
    grid: Grid,
    voxel_mm3: f32,
    outward: Vec3,
    passes: Vec<Pass>,
    travel_mm: f32,
    surface: SurfaceNetsBuffer,
}

pub struct ResectionFrame {
    pub tumor: Mesh,
    pub cut_surface: Vec<f32>,
    pub tip_mm: [f32; 3],
    pub removed_voxels: usize,
    pub removed_ml: f32,
}

#[derive(Clone, Copy)]
struct Pass {
    start: Vec3,
    end: Vec3,
    radius_mm: f32,
    length_mm: f32,
}

impl Pass {
    fn new(start: Vec3, end: Vec3, radius_mm: f32) -> Self {
        Self {
            start,
            end,
            radius_mm,
            length_mm: start.distance(end),
        }
    }

    fn removal_field(self, point: Vec3) -> f32 {
        let direction = self.end - self.start;
        let fraction = ((point - self.start).dot(direction)
            / direction.length_squared().max(f32::EPSILON))
        .clamp(0.0, 1.0);
        self.radius_mm - point.distance(self.start + direction * fraction)
    }
}

fn grid_indices(dimensions: [usize; 3]) -> impl Iterator<Item = [usize; 3]> {
    let [width, height, depth] = dimensions;
    (0..depth).flat_map(move |z| (0..height).flat_map(move |y| (0..width).map(move |x| [x, y, z])))
}

pub fn center_mm(demo: &Demo) -> Vec3 {
    Vec3::from_array(demo.metadata.grid.voxel_to_world(demo.metadata.finding))
}

impl Resection {
    pub fn new(demo: &Demo) -> Result<Self, String> {
        let source = demo.metadata.grid;
        let [_, _, mask] = demo.volume_channels();
        let mut low = source.dimensions;
        let mut high = [0; 3];
        let mut labeled_voxels = Vec::new();
        for voxel in
            grid_indices(source.dimensions).filter(|&voxel| mask[source.offset(voxel)] != 0)
        {
            for axis in 0..3 {
                low[axis] = low[axis].min(voxel[axis]);
                high[axis] = high[axis].max(voxel[axis]);
            }
            labeled_voxels.push(Vec3::from_array(source.voxel_to_world(voxel)));
        }
        if labeled_voxels.is_empty() {
            return Err("The source tumor label is empty.".into());
        }
        if (0..3).any(|j| low[j] < 2 || high[j] + 2 >= source.dimensions[j]) {
            return Err("The tumor requires space around its label for surface extraction.".into());
        }
        low = low.map(|coordinate| coordinate - 2);
        high = high.map(|coordinate| coordinate + 2);
        let grid = Grid {
            dimensions: std::array::from_fn(|j| (high[j] - low[j]) * SUBDIVISIONS + 1),
            spacing_mm: source
                .spacing_mm
                .map(|spacing| spacing / SUBDIVISIONS as f32),
            // These coordinates use the same centered millimetre frame as both case surfaces.
            ras_origin_mm: source.voxel_to_world(low),
        };

        let mut occupancy = Vec::with_capacity(grid.voxel_count());
        let mut sample_positions = Vec::with_capacity(grid.voxel_count());
        for voxel in grid_indices(grid.dimensions) {
            let base: [usize; 3] = std::array::from_fn(|j| low[j] + voxel[j] / SUBDIVISIONS);
            let amount = voxel.map(|i| (i % SUBDIVISIONS) as f32 / SUBDIVISIONS as f32);
            let mut weighted = 0.0;
            for bits in 0..8 {
                let mut corner = base;
                let mut weight = 1.0;
                for j in 0..3 {
                    if bits & (1 << j) == 0 {
                        weight *= 1.0 - amount[j];
                    } else {
                        corner[j] = (corner[j] + 1).min(source.dimensions[j] - 1);
                        weight *= amount[j];
                    }
                }
                weighted += weight * f32::from(mask[source.offset(corner)] != 0);
            }
            occupancy.push(weighted);
            sample_positions.push(Vec3::from_array(grid.voxel_to_ras(voxel)));
        }

        // Blend only within one subvoxel in each direction. Counting always uses
        // the original published samples, independently of this display surface.
        let dims = grid.dimensions;
        let strides = [1, dims[0], dims[0] * dims[1]];
        let mut filtered = occupancy.clone();
        for (axis, stride) in strides.into_iter().enumerate() {
            for voxel in grid_indices(dims) {
                let at = grid.offset(voxel);
                let previous = at - stride * usize::from(voxel[axis] > 0);
                let next = at + stride * usize::from(voxel[axis] + 1 < dims[axis]);
                filtered[at] = (occupancy[previous] + 2.0 * occupancy[at] + occupancy[next]) * 0.25;
            }
            std::mem::swap(&mut occupancy, &mut filtered);
        }
        let original: Vec<f32> = occupancy
            .iter()
            .map(|&value| (0.501 - value) * 2.0)
            .collect();

        let center = center_mm(demo);
        let outward = APERTURE_AXIS.normalize();
        let lateral = outward.cross(Vec3::Z).normalize();
        let superior = lateral.cross(outward);
        let point = |depth: f32, right: f32, above: f32| {
            center + outward * depth + lateral * right + superior * above
        };
        let outside = labeled_voxels
            .iter()
            .map(|voxel| (*voxel - center).dot(outward))
            .fold(f32::NEG_INFINITY, f32::max)
            + 6.0;
        let positions = [
            point(outside, -1.6, 2.9),
            point(8.0, -2.5, 3.5),
            point(1.0, -3.7, 3.5),
            point(0.5, 4.4, 4.1),
            point(4.0, 4.6, -3.9),
            point(0.7, -4.4, -4.3),
            point(6.2, -4.4, -2.8),
        ];
        // Effective sweep of several overlapping passes over the same region.
        // It is a display geometry model, with no tissue response parameters.
        let radii = [4.5, 5.0, 5.3, 5.5, 5.6, 5.0];
        let passes: Vec<_> = positions
            .windows(2)
            .zip(radii)
            .map(|(pair, radius)| Pass::new(pair[0], pair[1], radius))
            .collect();
        let travel_mm = passes.iter().map(|pass| pass.length_mm).sum();
        Ok(Self {
            field: original.clone(),
            original,
            sample_positions,
            labeled_voxels,
            grid,
            voxel_mm3: source.spacing_mm.iter().product(),
            outward,
            passes,
            travel_mm,
            surface: SurfaceNetsBuffer::default(),
        })
    }

    pub fn outward(&self) -> [f32; 3] {
        self.outward.to_array()
    }

    pub fn source_volume_ml(&self) -> f32 {
        self.labeled_voxels.len() as f32 * self.voxel_mm3 / 1000.0
    }

    pub fn sample(&mut self, progress: f32) -> ResectionFrame {
        let mut travel = progress.clamp(0.0, 1.0) * self.travel_mm;
        let mut tip = self.passes[0].start;
        let mut sweeps = Vec::with_capacity(self.passes.len());
        for pass in &self.passes {
            if travel <= 0.0 {
                break;
            }
            tip = pass
                .start
                .lerp(pass.end, (travel / pass.length_mm).min(1.0));
            sweeps.push(Pass::new(pass.start, tip, pass.radius_mm));
            travel -= pass.length_mm;
        }
        let removal_at = |point: Vec3| {
            sweeps
                .iter()
                .map(|pass| pass.removal_field(point))
                .fold(f32::NEG_INFINITY, f32::max)
        };
        for ((sample, &original), &point) in self
            .field
            .iter_mut()
            .zip(&self.original)
            .zip(&self.sample_positions)
        {
            *sample = original.max(removal_at(point));
        }
        let removed_voxels = self
            .labeled_voxels
            .iter()
            .filter(|&&point| removal_at(point) > 0.0)
            .count();

        let dims = self.grid.dimensions.map(|x| x as u32);
        surface_nets(
            &self.field,
            &RuntimeShape::<u32, 3>::new(dims),
            [0; 3],
            dims.map(|x| x - 1),
            &mut self.surface,
        );
        let origin = Vec3::from_array(self.grid.ras_origin_mm);
        let spacing = Vec3::from_array(self.grid.spacing_mm);
        let mut cut_surface = Vec::with_capacity(self.surface.positions.len());
        let positions = self
            .surface
            .positions
            .iter()
            .map(|point| {
                let point = origin + Vec3::from_array(*point) * spacing;
                cut_surface.push((1.0 + removal_at(point) / 0.66).clamp(0.0, 1.0));
                point.to_array()
            })
            .collect();
        ResectionFrame {
            tumor: Mesh {
                positions,
                indices: self.surface.indices.clone(),
            },
            cut_surface,
            tip_mm: tip.to_array(),
            removed_voxels,
            removed_ml: removed_voxels as f32 * self.voxel_mm3 / 1000.0,
        }
    }
}

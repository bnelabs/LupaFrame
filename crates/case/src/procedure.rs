use std::{fs, path::Path};

use fast_surface_nets::{SurfaceNetsBuffer, ndshape::RuntimeShape, surface_nets};
use glam::Vec3;
use serde::Deserialize;

use crate::{Grid, Mesh, Plane, inflate};

const BONE_LEVEL_HU: i16 = 400;
const MAX_VOXELS: usize = 12_000_000;

#[derive(Debug, Deserialize)]
pub struct Reference {
    #[serde(flatten)]
    pub grid: Grid,
    pub label: String,
    pub age_years: u8,
    pub source: String,
    pub source_url: String,
    pub source_series_uid: String,
    pub tool_path_ras_mm: [[f32; 3]; 2],
}

pub struct Section {
    pub size: [usize; 2],
    pub spacing_mm: [f32; 2],
    pub rgba: Vec<u8>,
}

/// A geometric swept-volume model. Bone is defined by a CT threshold and the
/// tool removes the intersection of this field with its prescribed motion.
pub struct Procedure {
    pub reference: Reference,
    ct: Vec<i16>,
    bone: Vec<f32>,
    remaining: Vec<f32>,
    progress: f32,
    diameter_mm: f32,
    removed: usize,
    surface: SurfaceNetsBuffer,
}

impl Procedure {
    pub fn open(path: &Path) -> Result<Self, String> {
        let read = |name| fs::read(path.join(name)).map_err(|error| format!("{name}: {error}"));
        let reference: Reference =
            serde_json::from_slice(&read("reference.json")?).map_err(|error| error.to_string())?;
        let size = grid_size(reference.grid)?;
        let bytes = inflate(&read("ct.gz")?, size * 2)?;
        if bytes.len() != size * 2 {
            return Err("CT samples do not match the reference grid.".into());
        }
        let ct = bytes
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        Self::new(reference, ct)
    }

    fn new(reference: Reference, ct: Vec<i16>) -> Result<Self, String> {
        let grid = reference.grid;
        let bounds = grid.voxel_to_ras(grid.dimensions.map(|size| size.saturating_sub(1)));
        if grid_size(grid)? != ct.len()
            || reference.tool_path_ras_mm.iter().any(|point| {
                (0..3).any(|axis| {
                    !point[axis].is_finite()
                        || point[axis] < grid.ras_origin_mm[axis]
                        || point[axis] > bounds[axis]
                })
            })
            || Vec3::from_array(reference.tool_path_ras_mm[0])
                .distance(Vec3::from_array(reference.tool_path_ras_mm[1]))
                < 1.0
        {
            return Err("The tool path must lie inside the CT grid.".into());
        }
        let mut cranial_bone = ct.iter().map(|&hu| hu > BONE_LEVEL_HU).collect::<Vec<_>>();
        retain_largest_component(&mut cranial_bone, grid.dimensions);
        let bone = ct
            .iter()
            .zip(cranial_bone)
            .map(|(&sample, cranial)| {
                let level =
                    ((f32::from(BONE_LEVEL_HU) - f32::from(sample)) * 0.004).clamp(-3.0, 3.0);
                if cranial { level } else { level.max(0.08) }
            })
            .collect::<Vec<_>>();
        if !bone.iter().any(|&sample| sample < 0.0) {
            return Err("The CT crop contains no bone at the reference threshold.".into());
        }
        Ok(Self {
            reference,
            ct,
            remaining: bone.clone(),
            bone,
            progress: 0.0,
            diameter_mm: 0.0,
            removed: 0,
            surface: SurfaceNetsBuffer::default(),
        })
    }

    pub fn origin_ras_mm(&self) -> [f32; 3] {
        let grid = self.reference.grid;
        std::array::from_fn(|axis| {
            grid.ras_origin_mm[axis]
                + (grid.dimensions[axis] - 1) as f32 * grid.spacing_mm[axis] * 0.5
        })
    }

    pub fn tip_ras_mm(&self) -> [f32; 3] {
        self.path_point(self.progress).to_array()
    }

    fn path_point(&self, progress: f32) -> Vec3 {
        let [start, end] = self.reference.tool_path_ras_mm.map(Vec3::from_array);
        start.lerp(end, progress)
    }

    pub fn removed_mm3(&self) -> f32 {
        self.removed as f32 * self.reference.grid.spacing_mm.iter().product::<f32>()
    }

    /// Seeking backward or changing the instrument reconstructs the state from
    /// the reference field, so replay and a direct seek have the same result.
    /// Returns whether the surface field changed.
    pub fn seek(&mut self, progress: f32, diameter_mm: f32) -> bool {
        if !progress.is_finite() || !diameter_mm.is_finite() || !(1.0..=14.0).contains(&diameter_mm)
        {
            return false;
        }
        let progress = progress.clamp(0.0, 1.0);
        let rebuild = progress < self.progress || diameter_mm != self.diameter_mm;
        let mut changed = rebuild && self.progress > 0.0;
        if rebuild {
            self.remaining.copy_from_slice(&self.bone);
            self.removed = 0;
            self.progress = 0.0;
            self.diameter_mm = diameter_mm;
        }
        if progress > self.progress {
            changed |= self.sweep(
                self.path_point(self.progress),
                self.path_point(progress),
                diameter_mm * 0.5,
            );
        }
        self.progress = progress;
        changed
    }

    fn sweep(&mut self, from: Vec3, to: Vec3, radius: f32) -> bool {
        let grid = self.reference.grid;
        let origin = Vec3::from_array(grid.ras_origin_mm);
        let spacing = Vec3::from_array(grid.spacing_mm);
        let low = ((from.min(to) - Vec3::splat(radius) - origin) / spacing).floor();
        let high = ((from.max(to) + Vec3::splat(radius) - origin) / spacing).ceil();
        let range = |axis: usize| {
            let last = (grid.dimensions[axis] - 1) as f32;
            low[axis].clamp(0.0, last) as usize..=high[axis].clamp(0.0, last) as usize
        };
        let travel = to - from;
        let travel_squared = travel.length_squared();
        if travel_squared <= f32::EPSILON {
            return false;
        }
        let mut changed = false;
        for z in range(2) {
            for y in range(1) {
                for x in range(0) {
                    let voxel = [x, y, z];
                    let offset = grid.offset(voxel);
                    if self.bone[offset] >= 0.0 {
                        continue;
                    }
                    let point = Vec3::from_array(grid.voxel_to_ras(voxel));
                    let projection = ((point - from).dot(travel) / travel_squared).clamp(0.0, 1.0);
                    let tool = radius - point.distance(from + travel * projection);
                    if tool >= 0.0 && tool > self.remaining[offset] {
                        self.removed += usize::from(self.remaining[offset] < 0.0);
                        self.remaining[offset] = tool;
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    pub fn mesh(&mut self, original: bool) -> Mesh {
        let grid = self.reference.grid;
        let dimensions = grid.dimensions.map(|size| size as u32);
        let shape = RuntimeShape::<u32, 3>::new(dimensions);
        let field = if original {
            &self.bone
        } else {
            &self.remaining
        };
        surface_nets(
            field,
            &shape,
            [0; 3],
            dimensions.map(|size| size - 1),
            &mut self.surface,
        );
        Mesh {
            positions: self
                .surface
                .positions
                .iter()
                .map(|point| {
                    std::array::from_fn(|axis| {
                        (point[axis] - (grid.dimensions[axis] - 1) as f32 * 0.5)
                            * grid.spacing_mm[axis]
                    })
                })
                .collect(),
            indices: self.surface.indices.clone(),
        }
    }

    pub fn section(&self, plane: Plane, index: usize, mark_removal: bool) -> Section {
        let grid = self.reference.grid;
        let normal = plane.normal();
        let [u, v] = plane.screen_axes();
        let size = grid.plane_size(plane);
        let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
        for row in 0..size[1] {
            for col in 0..size[0] {
                let mut voxel = [0; 3];
                voxel[u] = col;
                voxel[v] = row;
                voxel[normal] = index.min(grid.dimensions[normal] - 1);
                let offset = grid.offset(voxel);
                let value = ((f32::from(self.ct[offset]) + 400.0) * (255.0 / 1800.0))
                    .clamp(0.0, 255.0) as u8;
                if mark_removal && self.bone[offset] < 0.0 && self.remaining[offset] >= 0.0 {
                    rgba.extend_from_slice(&[88, 202, 199, 255]);
                } else {
                    rgba.extend_from_slice(&[value, value, value, 255]);
                }
            }
        }
        Section {
            size,
            spacing_mm: [grid.spacing_mm[u], grid.spacing_mm[v]],
            rgba,
        }
    }
}

/// Retains the largest face-connected structure in an x-fastest voxel mask.
pub fn retain_largest_component(mask: &mut [bool], dimensions: [usize; 3]) {
    let [width, height, depth] = dimensions;
    let stride = width * height;
    let mut largest = Vec::new();
    let mut component = Vec::new();
    for start in 0..mask.len() {
        if !std::mem::replace(&mut mask[start], false) {
            continue;
        }
        component.clear();
        component.push(start);
        let mut next = 0;
        while next < component.len() {
            let index = component[next];
            let x = index % width;
            let y = index / width % height;
            let z = index / stride;
            let mut visit = |position: usize| {
                if std::mem::replace(&mut mask[position], false) {
                    component.push(position);
                }
            };
            if x > 0 {
                visit(index - 1);
            }
            if x + 1 < width {
                visit(index + 1);
            }
            if y > 0 {
                visit(index - width);
            }
            if y + 1 < height {
                visit(index + width);
            }
            if z > 0 {
                visit(index - stride);
            }
            if z + 1 < depth {
                visit(index + stride);
            }
            next += 1;
        }
        if component.len() > largest.len() {
            std::mem::swap(&mut component, &mut largest);
        }
    }
    for index in largest {
        mask[index] = true;
    }
}

fn grid_size(grid: Grid) -> Result<usize, String> {
    if grid
        .dimensions
        .iter()
        .any(|&size| !(3..=512).contains(&size))
        || grid.voxel_count() > MAX_VOXELS
        || grid.ras_origin_mm.iter().any(|value| !value.is_finite())
        || grid
            .spacing_mm
            .iter()
            .any(|step| !step.is_finite() || !(0.05..=5.0).contains(step))
    {
        return Err("Invalid reference CT geometry.".into());
    }
    Ok(grid.voxel_count())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn specimen() -> Procedure {
        let grid = Grid {
            dimensions: [96, 64, 64],
            spacing_mm: [0.25; 3],
            ras_origin_mm: [-42.0, 12.0, 30.0],
        };
        let mut ct = vec![-1000; grid.voxel_count()];
        for z in 1..63 {
            for y in 1..63 {
                for x in 1..95 {
                    ct[grid.offset([x, y, z])] = 1000;
                }
            }
        }
        Procedure::new(
            Reference {
                grid,
                label: "Analytic specimen".into(),
                age_years: 40,
                source: "Generated for the test".into(),
                source_url: String::new(),
                source_series_uid: String::new(),
                tool_path_ras_mm: [[-37.0, 20.0, 38.0], [-24.0, 20.0, 38.0]],
            },
            ct,
        )
        .unwrap()
    }

    #[test]
    fn removed_volume_agrees_with_the_analytic_capsule() {
        let mut procedure = specimen();
        assert_eq!(procedure.removed_mm3(), 0.0);
        assert!(procedure.seek(1.0, 6.0));
        let exact = std::f32::consts::PI * (3.0f32.powi(2) * 13.0 + 4.0 / 3.0 * 3.0f32.powi(3));
        assert!(
            ((procedure.removed_mm3() - exact) / exact).abs() < 0.025,
            "computed {}, analytic {exact}",
            procedure.removed_mm3(),
        );
        let changed = procedure.section(Plane::Axial, 32, true);
        assert!(
            changed
                .rgba
                .chunks_exact(4)
                .any(|pixel| pixel == [88, 202, 199, 255])
        );
        assert_eq!(
            procedure.section(Plane::Axial, 32, false).rgba,
            specimen().section(Plane::Axial, 32, false).rgba,
        );
    }

    #[test]
    fn replay_rewinds_and_diameter_changes_the_result() {
        let mut procedure = specimen();
        let mut direct = specimen();
        direct.seek(1.0, 6.0);
        for step in 1..=10 {
            procedure.seek(step as f32 / 10.0, 6.0);
        }
        assert_eq!(procedure.removed, direct.removed);
        procedure.seek(0.0, 6.0);
        assert_eq!(procedure.remaining, procedure.bone);
        assert_eq!(procedure.removed, 0);
        procedure.seek(1.0, 4.0);
        assert!(procedure.removed > 0 && procedure.removed < direct.removed);
    }

    #[test]
    fn independent_bright_artifacts_are_outside_the_bone_model() {
        let mut mask = [false; 5 * 4 * 3];
        mask[6..9].fill(true);
        mask[59] = true;
        retain_largest_component(&mut mask, [5, 4, 3]);
        assert_eq!(mask.iter().filter(|keep| **keep).count(), 3);
        assert!(!mask[59]);
    }

    #[test]
    fn air_does_not_count_as_removed_bone() {
        let mut procedure = specimen();
        procedure.sweep(
            Vec3::new(-42.0, 12.0, 20.0),
            Vec3::new(-32.0, 12.0, 20.0),
            3.0,
        );
        assert_eq!(procedure.removed, 0);
    }
}

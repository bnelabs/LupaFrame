use std::io::Read;

use flate2::read::GzDecoder;
use serde::Deserialize;

pub mod catalog;
pub mod lumbar;
pub mod mechanics;
pub mod mri;
pub mod procedure;
pub mod resection;
pub mod section;
pub mod targets;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plane {
    Axial,
    Coronal,
    Sagittal,
}

impl Plane {
    pub const ALL: [Self; 3] = [Self::Axial, Self::Coronal, Self::Sagittal];

    pub fn name(self) -> &'static str {
        match self {
            Self::Axial => "Axial",
            Self::Coronal => "Coronal",
            Self::Sagittal => "Sagittal",
        }
    }

    pub fn normal(self) -> usize {
        match self {
            Self::Axial => 2,
            Self::Coronal => 1,
            Self::Sagittal => 0,
        }
    }

    pub fn screen_axes(self) -> [usize; 2] {
        match self {
            Self::Axial => [0, 1],
            Self::Coronal => [0, 2],
            Self::Sagittal => [1, 2],
        }
    }

    pub fn edges(self) -> [&'static str; 4] {
        match self {
            Self::Axial => ["A", "L", "P", "R"],
            Self::Coronal => ["S", "L", "I", "R"],
            Self::Sagittal => ["S", "P", "I", "A"],
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Grid {
    pub dimensions: [usize; 3],
    pub spacing_mm: [f32; 3],
    pub ras_origin_mm: [f32; 3],
}

impl Grid {
    pub fn voxel_count(self) -> usize {
        self.dimensions.iter().product()
    }

    pub fn offset(self, [x, y, z]: [usize; 3]) -> usize {
        x + self.dimensions[0] * (y + self.dimensions[1] * z)
    }

    pub fn voxel_to_world(self, voxel: [usize; 3]) -> [f32; 3] {
        std::array::from_fn(|axis| {
            (voxel[axis] as f32 - (self.dimensions[axis] - 1) as f32 / 2.0) * self.spacing_mm[axis]
        })
    }

    pub fn world_to_voxel(self, world: [f32; 3]) -> [usize; 3] {
        std::array::from_fn(|axis| {
            (world[axis] / self.spacing_mm[axis] + (self.dimensions[axis] - 1) as f32 / 2.0)
                .round()
                .clamp(0.0, (self.dimensions[axis] - 1) as f32) as usize
        })
    }

    pub fn voxel_to_ras(self, voxel: [usize; 3]) -> [f32; 3] {
        std::array::from_fn(|axis| {
            self.ras_origin_mm[axis] + voxel[axis] as f32 * self.spacing_mm[axis]
        })
    }

    pub fn voxel_to_pixel(self, plane: Plane, voxel: [usize; 3]) -> [usize; 2] {
        let [u, v] = plane.screen_axes();
        [
            self.dimensions[u] - 1 - voxel[u],
            self.dimensions[v] - 1 - voxel[v],
        ]
    }

    pub fn pixel_to_voxel(
        self,
        plane: Plane,
        slice: usize,
        [column, row]: [usize; 2],
    ) -> [usize; 3] {
        let [u, v] = plane.screen_axes();
        let mut voxel = [0; 3];
        voxel[plane.normal()] = slice.min(self.dimensions[plane.normal()] - 1);
        voxel[u] = self.dimensions[u] - 1 - column.min(self.dimensions[u] - 1);
        voxel[v] = self.dimensions[v] - 1 - row.min(self.dimensions[v] - 1);
        voxel
    }

    pub fn plane_size(self, plane: Plane) -> [usize; 2] {
        plane.screen_axes().map(|axis| self.dimensions[axis])
    }
}

#[derive(Debug, Deserialize)]
pub struct Provenance {
    pub collection: String,
    pub url: String,
    pub licence: String,
    pub case_label: String,
    pub sequence: String,
    pub segmentation: String,
    pub preparation: String,
    pub space: String,
    #[serde(default)]
    pub clinic_case_id: String,
    #[serde(default)]
    pub mri_date: String,
    #[serde(default)]
    pub series_uid: String,
    #[serde(default)]
    pub finding_label: String,
    #[serde(default)]
    pub source_mri_sha256: String,
    #[serde(default)]
    pub source_contour_sha256: String,
    #[serde(default)]
    pub requires_lumbar_numbering: bool,
    #[serde(default)]
    pub source_id_issuer: String,
}

#[derive(Debug, Deserialize)]
pub struct Metadata {
    #[serde(flatten)]
    pub grid: Grid,
    pub finding: [usize; 3],
    pub model_center_mm: [f32; 3],
    pub model_extent_mm: [f32; 3],
    pub finding_extent_mm: [f32; 3],
    pub finding_volume_ml: f32,
    pub overview: String,
    pub provenance: Provenance,
}

#[derive(Debug)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

pub struct Demo {
    pub metadata: Metadata,
    voxels: Vec<u8>,
    pub brain: Mesh,
    pub finding: Mesh,
}

pub struct Slice {
    pub width: usize,
    pub height: usize,
    pub spacing_mm: [f32; 2],
    pub intensity: Vec<u8>,
    pub brain: Vec<u8>,
    pub finding: Vec<u8>,
}

impl Demo {
    pub fn volume_channels(&self) -> [&[u8]; 3] {
        let count = self.metadata.grid.voxel_count();
        let (signal, masks) = self.voxels.split_at(count);
        let (brain, finding) = masks.split_at(count);
        [signal, brain, finding]
    }

    pub fn decode_bundle(mut bytes: &[u8]) -> Result<Self, String> {
        bytes = bytes
            .strip_prefix(b"LFCASE\x01\0")
            .ok_or("This file is not a LupaFrame case.")?;
        let mut blocks = [&[][..]; 4];
        for block in &mut blocks {
            *block = take_case_block(&mut bytes).ok_or("The case file is incomplete.")?;
        }
        if !bytes.is_empty() {
            return Err("Unexpected extra data in the case file.".into());
        }
        Self::decode(blocks[0], blocks[1], blocks[2], blocks[3])
    }

    pub fn decode(
        metadata: &[u8],
        volume: &[u8],
        brain: &[u8],
        finding: &[u8],
    ) -> Result<Self, String> {
        let metadata: Metadata = serde_json::from_slice(metadata).map_err(|e| e.to_string())?;
        let grid = metadata.grid;
        if grid.dimensions.iter().any(|&n| !(2..=512).contains(&n))
            || grid
                .spacing_mm
                .iter()
                .any(|&mm| !mm.is_finite() || mm <= 0.0)
            || metadata
                .finding
                .iter()
                .zip(grid.dimensions)
                .any(|(&i, n)| i >= n)
        {
            return Err("Invalid MRI grid.".into());
        }
        let voxels = inflate(volume, grid.voxel_count() * 3)?;
        if voxels.len() != grid.voxel_count() * 3 {
            return Err("MRI, brain and finding must share one voxel grid.".into());
        }
        if voxels[2 * grid.voxel_count() + grid.offset(metadata.finding)] == 0 {
            return Err("The finding marker falls outside the finding mask.".into());
        }
        Ok(Self {
            metadata,
            voxels,
            brain: decode_mesh(brain)?,
            finding: decode_mesh(finding)?,
        })
    }

    pub fn slice(&self, plane: Plane, index: usize) -> Slice {
        let grid = self.metadata.grid;
        let [width, height] = grid.plane_size(plane);
        let count = grid.voxel_count();
        let mut output = Slice {
            width,
            height,
            spacing_mm: plane.screen_axes().map(|axis| grid.spacing_mm[axis]),
            intensity: Vec::with_capacity(width * height),
            brain: Vec::with_capacity(width * height),
            finding: Vec::with_capacity(width * height),
        };
        for row in 0..height {
            for column in 0..width {
                let at = grid.offset(grid.pixel_to_voxel(plane, index, [column, row]));
                output.intensity.push(self.voxels[at]);
                output.brain.push(self.voxels[count + at]);
                output.finding.push(self.voxels[2 * count + at]);
            }
        }
        output
    }
}

fn take_case_block<'a>(remaining: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, rest) = remaining.split_first_chunk::<4>()?;
    let (block, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    *remaining = rest;
    Some(block)
}

fn append_case_block(bytes: &mut Vec<u8>, block: &[u8]) -> Result<(), String> {
    let length = u32::try_from(block.len())
        .map_err(|_| "A case component exceeds the format size limit.")?;
    bytes.extend(length.to_le_bytes());
    bytes.extend(block);
    Ok(())
}

fn inflate(bytes: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    GzDecoder::new(bytes)
        .take(limit as u64 + 1)
        .read_to_end(&mut output)
        .map_err(|error| error.to_string())?;
    if output.len() > limit {
        return Err("The decoded case data exceeds its expected size.".into());
    }
    Ok(output)
}

pub fn decode_mesh(compressed: &[u8]) -> Result<Mesh, String> {
    let bytes = inflate(compressed, 128 * 1024 * 1024)?;
    if bytes.len() < 8 {
        return Err("Invalid surface header.".into());
    }
    let number = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let vertex_count = u64::from(number(0));
    let index_count = u64::from(number(4));
    let end = 8 + 12 * vertex_count;
    if vertex_count == 0
        || index_count == 0
        || index_count % 3 != 0
        || end + 4 * index_count != bytes.len() as u64
    {
        return Err("Invalid surface dimensions.".into());
    }
    let positions: Vec<[f32; 3]> = bytes[8..end as usize]
        .chunks_exact(12)
        .map(|vertex| {
            std::array::from_fn(|axis| {
                f32::from_le_bytes(vertex[axis * 4..axis * 4 + 4].try_into().unwrap())
            })
        })
        .collect();
    let indices: Vec<u32> = (end as usize..bytes.len()).step_by(4).map(number).collect();
    if positions.iter().flatten().any(|value| !value.is_finite())
        || indices
            .iter()
            .any(|&index| u64::from(index) >= vertex_count)
    {
        return Err("Invalid vertex or index in the surface.".into());
    }
    Ok(Mesh { positions, indices })
}

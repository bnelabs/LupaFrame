use std::{io::Read, sync::Arc};

use flate2::read::GzDecoder;

use crate::Grid;

#[derive(Clone)]
pub struct Preview {
    pub grid: Grid,
    pub signal: Arc<[u8]>,
}

impl Preview {
    pub fn read(input: impl Read) -> Option<Self> {
        Self::read_with_limits(input, [512; 3])
    }

    pub(crate) fn read_numbering(input: impl Read) -> Option<Self> {
        Self::read_with_limits(input, [512, 512, 1024])
    }

    fn read_with_limits(input: impl Read, limits: [usize; 3]) -> Option<Self> {
        let mut volume = GzDecoder::new(input);
        let mut header = [0; 44];
        volume.read_exact(&mut header).ok()?;
        if &header[..8] != b"LFMRI\x01\0\0" {
            return None;
        }
        let fields: [u32; 9] = std::array::from_fn(|index| {
            let offset = 8 + index * 4;
            u32::from_le_bytes(
                header[offset..offset + 4]
                    .try_into()
                    .expect("four-byte MRI field"),
            )
        });
        let [x, y, z, sx, sy, sz, rx, ry, rz] = fields;
        let grid = Grid {
            dimensions: [x as usize, y as usize, z as usize],
            spacing_mm: [sx, sy, sz].map(f32::from_bits),
            ras_origin_mm: [rx, ry, rz].map(f32::from_bits),
        };
        if !grid
            .dimensions
            .iter()
            .zip(limits)
            .all(|(size, limit)| (2..=limit).contains(size))
            || grid.voxel_count() > 512_usize.pow(3)
            || !grid.spacing_mm.iter().all(|s| s.is_finite() && *s > 0.0)
            || !grid.ras_origin_mm.iter().all(|r| r.is_finite())
        {
            return None;
        }
        let count = grid.voxel_count();
        let mut signal = Vec::with_capacity(count);
        volume
            .take(count as u64 + 1)
            .read_to_end(&mut signal)
            .ok()?;
        (signal.len() == count).then(|| Self {
            grid,
            signal: signal.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Preview;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    fn preview_bytes(dimensions: [u32; 3]) -> Vec<u8> {
        let mut volume = GzEncoder::new(Vec::new(), Compression::fast());
        volume.write_all(b"LFMRI\x01\0\0").unwrap();
        for size in dimensions {
            volume.write_all(&size.to_le_bytes()).unwrap();
        }
        for field in [1.0_f32, 1.0, 1.0, 0.0, 0.0, 0.0] {
            volume.write_all(&field.to_le_bytes()).unwrap();
        }
        let count = dimensions.iter().product::<u32>() as usize;
        volume.write_all(&vec![127; count]).unwrap();
        volume.finish().unwrap()
    }

    #[test]
    fn only_numbering_previews_accept_a_longer_superior_axis() {
        let baseline = preview_bytes([2, 2, 512]);
        assert!(Preview::read(baseline.as_slice()).is_some());
        let tall = preview_bytes([2, 2, 1024]);
        assert!(Preview::read(tall.as_slice()).is_none());
        let numbering = Preview::read_numbering(tall.as_slice()).unwrap();
        assert_eq!(numbering.grid.dimensions, [2, 2, 1024]);
        assert_eq!(numbering.signal.last(), Some(&127));
        for dimensions in [[513, 2, 2], [2, 513, 2], [2, 2, 1025]] {
            let oversized = preview_bytes(dimensions);
            assert!(Preview::read_numbering(oversized.as_slice()).is_none());
        }
    }
}

//! Native prepared cases with several targets on one source MRI.

use std::{collections::HashSet, ops::Range};

use serde::{Deserialize, Serialize};

use crate::{Demo, Grid, take_case_block};

pub const MAGIC: &[u8; 8] = b"LFCASE\x02\0";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Roster {
    clinic_case_id: String,
    source_case_id: String,
    source_mri_sha256: String,
    reviewed_by: String,
    targets: Vec<Target>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    id: String,
    label: String,
    bookmark_ras_mm: [f32; 3],
}

impl Roster {
    fn read(bytes: &[u8]) -> Result<Self, String> {
        let roster: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if [
            &roster.clinic_case_id,
            &roster.source_case_id,
            &roster.reviewed_by,
        ]
        .iter()
        .any(|value| value.is_empty() || value.trim() != value.as_str())
            || !sha256(&roster.source_mri_sha256)
        {
            return Err(
                "The target list needs a clinic case ID, source ID, MRI checksum and reviewer."
                    .into(),
            );
        }
        if roster.targets.len() < 2 {
            return Err("The reviewed target list must include at least two targets.".into());
        }
        let mut ids = HashSet::new();
        for target in &roster.targets {
            if target.id.is_empty()
                || !target
                    .id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
                || !ids.insert(target.id.to_ascii_lowercase())
                || target.label.trim().is_empty()
                || target
                    .bookmark_ras_mm
                    .iter()
                    .any(|value| !value.is_finite())
            {
                return Err(
                    "Each target needs a unique ID, contour label and finite RAS bookmark.".into(),
                );
            }
        }
        Ok(roster)
    }

    fn bind_identity(&self, demo: &mut Demo) {
        demo.metadata
            .provenance
            .clinic_case_id
            .clone_from(&self.clinic_case_id);
    }
}

fn sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

struct Payload {
    bytes: Range<usize>,
    bookmark: [usize; 3],
}

pub struct TargetCases {
    bytes: Vec<u8>,
    roster: Roster,
    canonical_roster: String,
    payloads: Vec<Payload>,
}

impl TargetCases {
    /// Check every listed target before any target can be presented.
    pub fn decode(bytes: Vec<u8>) -> Result<(Self, Demo), String> {
        let mut remaining = bytes
            .strip_prefix(MAGIC)
            .ok_or("This file has no target list.")?;
        let roster =
            Roster::read(take_case_block(&mut remaining).ok_or("The target list is missing.")?)?;
        let mut payloads = Vec::new();
        let mut first: Option<Demo> = None;
        let mut bookmarks = Vec::new();
        for (index, target) in roster.targets.iter().enumerate() {
            let block = take_case_block(&mut remaining)
                .ok_or_else(|| format!("Target {} is missing from this case.", target.id))?;
            let mut demo = Demo::decode_bundle(block)
                .map_err(|error| format!("Target {} could not be opened. {error}", target.id))?;
            let source = &demo.metadata.provenance;
            if source.requires_lumbar_numbering {
                return Err(
                    "Open lumbar cases individually to review their vertebral numbering.".into(),
                );
            }
            if !roster
                .source_mri_sha256
                .eq_ignore_ascii_case(&source.source_mri_sha256)
                || roster.source_case_id != source.case_label
                || (!source.clinic_case_id.is_empty()
                    && roster.clinic_case_id != source.clinic_case_id)
            {
                return Err(format!(
                    "Target {} belongs to a different source case or MRI.",
                    target.id
                ));
            }
            if source.finding_label != target.label {
                return Err(format!(
                    "Target {} has a different contour label from the reviewed list.",
                    target.id
                ));
            }
            if !sha256(&source.source_contour_sha256) {
                return Err(format!(
                    "Target {} has no source contour checksum.",
                    target.id
                ));
            }
            let grid = demo.metadata.grid;
            if let Some(expected) = &first {
                let expected_source = &expected.metadata.provenance;
                if grid != expected.metadata.grid
                    || demo.volume_channels()[..2] != expected.volume_channels()[..2]
                    || source.series_uid != expected_source.series_uid
                    || source.sequence != expected_source.sequence
                    || source.mri_date != expected_source.mri_date
                {
                    return Err(format!(
                        "Target {} does not share the prepared MRI and source series.",
                        target.id
                    ));
                }
            } else {
                bookmarks = roster
                    .targets
                    .iter()
                    .map(|entry| {
                        bookmark_voxel(grid, entry.bookmark_ras_mm).ok_or_else(|| {
                            format!("Target {} has a bookmark outside the source MRI.", entry.id)
                        })
                    })
                    .collect::<Result<_, _>>()?;
            }
            let mask = demo.volume_channels()[2];
            if bookmarks
                .iter()
                .enumerate()
                .any(|(other, &voxel)| (mask[grid.offset(voxel)] != 0) != (index == other))
                || !surface_matches_bounds(&demo)
            {
                return Err(format!(
                    "Target {} does not match its reviewed MRI bookmark or contour.",
                    target.id
                ));
            }
            let bookmark = bookmarks[index];
            demo.metadata.finding = bookmark;
            roster.bind_identity(&mut demo);
            let end = bytes.len() - remaining.len();
            payloads.push(Payload {
                bytes: end - block.len()..end,
                bookmark,
            });
            if first.is_none() {
                first = Some(demo);
            }
        }
        if !remaining.is_empty() {
            return Err("The case contains a target outside the reviewed list.".into());
        }
        let mut canonical = roster.clone();
        canonical.targets.sort_by(|a, b| a.id.cmp(&b.id));
        let canonical_roster =
            serde_json::to_string(&canonical).map_err(|error| error.to_string())?;
        let first = first.ok_or("The case has no targets.")?;
        Ok((
            Self {
                bytes,
                roster,
                canonical_roster,
                payloads,
            },
            first,
        ))
    }

    pub fn target_count(&self) -> usize {
        self.payloads.len()
    }

    pub fn id(&self, index: usize) -> Option<&str> {
        self.roster
            .targets
            .get(index)
            .map(|target| target.id.as_str())
    }

    pub fn roster_json(&self) -> &str {
        &self.canonical_roster
    }

    pub fn target(&self, index: usize) -> Result<Demo, String> {
        let payload = self
            .payloads
            .get(index)
            .ok_or("The target is not in this case.")?;
        let mut demo = Demo::decode_bundle(&self.bytes[payload.bytes.clone()])?;
        self.roster.bind_identity(&mut demo);
        demo.metadata.finding = payload.bookmark;
        Ok(demo)
    }
}

fn bookmark_voxel(grid: Grid, ras_mm: [f32; 3]) -> Option<[usize; 3]> {
    let mut voxel = [0; 3];
    for (axis, coordinate) in ras_mm.into_iter().enumerate() {
        let position = ((coordinate - grid.ras_origin_mm[axis]) / grid.spacing_mm[axis]).round();
        if !position.is_finite() || !(0.0..grid.dimensions[axis] as f32).contains(&position) {
            return None;
        }
        voxel[axis] = position as usize;
    }
    Some(voxel)
}

fn surface_matches_bounds(demo: &Demo) -> bool {
    let grid = demo.metadata.grid;
    let [width, height, _] = grid.dimensions;
    let mut low = grid.dimensions;
    let mut high = [0; 3];
    for (offset, &value) in demo.volume_channels()[2].iter().enumerate() {
        if value != 0 {
            let voxel = [
                offset % width,
                offset / width % height,
                offset / (width * height),
            ];
            for (axis, coordinate) in voxel.into_iter().enumerate() {
                low[axis] = low[axis].min(coordinate);
                high[axis] = high[axis].max(coordinate);
            }
        }
    }
    let low = grid.voxel_to_world(low);
    let high = grid.voxel_to_world(high);
    (0..3).all(|axis| {
        let span = demo.finding.positions.iter().map(|point| point[axis]);
        let mesh_low = span.clone().fold(f32::INFINITY, f32::min);
        let mesh_high = span.fold(f32::NEG_INFINITY, f32::max);
        // The preparer smooths the marching-cubes surface near the mask boundary.
        let tolerance = 2.0 * grid.spacing_mm[axis];
        (mesh_low - low[axis]).abs() <= tolerance && (mesh_high - high[axis]).abs() <= tolerance
    })
}

/// The reviewed list comes from a separate intake record, rather than from the supplied contours.
pub fn pack(roster: &[u8], mut candidates: Vec<(String, Vec<u8>)>) -> Result<Vec<u8>, String> {
    let expected = Roster::read(roster)?;
    let mut bytes = MAGIC.to_vec();
    crate::append_case_block(&mut bytes, roster)?;
    for target in expected.targets {
        let index = candidates
            .iter()
            .position(|(id, _)| id == &target.id)
            .ok_or_else(|| format!("Target {} from the reviewed list was omitted.", target.id))?;
        let (_, bundle) = candidates.swap_remove(index);
        crate::append_case_block(&mut bytes, &bundle)?;
    }
    if !candidates.is_empty() {
        return Err("A supplied target is duplicated or outside the reviewed list.".into());
    }
    let (verified, _) = TargetCases::decode(bytes)?;
    Ok(verified.bytes)
}

use std::io::Write;

use flate2::{Compression, write::GzEncoder};
use lupa_case::targets::{MAGIC, TargetCases, pack};
use serde_json::json;

const SOURCE: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const CONTOUR: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const A: [usize; 3] = [3, 4, 5];
const B: [usize; 3] = [12, 9, 10];

fn block(output: &mut Vec<u8>, data: &[u8]) {
    output.extend((data.len() as u32).to_le_bytes());
    output.extend(data);
}

fn compressed(data: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn contour_mesh(voxel: [usize; 3]) -> Vec<u8> {
    let [x, y, z] = voxel.map(|n| n as f32 - 7.5);
    let mut mesh = Vec::new();
    mesh.extend(3_u32.to_le_bytes());
    mesh.extend(3_u32.to_le_bytes());
    for vertex in [[x, y, z], [x + 1.0, y, z], [x, y + 0.5, z + 0.5]] {
        for value in vertex {
            mesh.extend(value.to_le_bytes());
        }
    }
    for index in [0_u32, 1, 2] {
        mesh.extend(index.to_le_bytes());
    }
    compressed(&mesh)
}

fn source_case(label: &str, voxel: [usize; 3], mesh_center: [usize; 3], intensity: u8) -> Vec<u8> {
    let metadata = json!({
        "dimensions": [16, 16, 16], "spacing_mm": [1.0, 1.0, 1.0], "ras_origin_mm": [0., 0., 0.],
        "finding": voxel, "model_center_mm": [0., 0., 0.], "model_extent_mm": [16., 16., 16.],
        "finding_extent_mm": [2., 1., 1.], "finding_volume_ml": 0.002, "overview": "Review fixture",
        "provenance": {
            "collection": "Fixture", "url": "", "licence": "", "case_label": "Source-1",
            "sequence": "Contrast T1", "segmentation": "Fixture mask", "preparation": "", "space": "RAS",
            "finding_label": label, "source_mri_sha256": SOURCE, "source_contour_sha256": CONTOUR
        }
    });
    let count = 16 * 16 * 16;
    let mut volume = vec![intensity; count];
    volume.resize(2 * count, 1);
    volume.resize(3 * count, 0);
    let [x, y, z] = voxel;
    let offset = x + 16 * (y + 16 * z);
    volume[2 * count + offset] = 1;
    volume[2 * count + offset + 1] = 1;
    let mut output = b"LFCASE\x01\0".to_vec();
    block(&mut output, &serde_json::to_vec(&metadata).unwrap());
    block(&mut output, &compressed(&volume));
    block(&mut output, &contour_mesh(voxel));
    block(&mut output, &contour_mesh(mesh_center));
    output
}

fn roster() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "clinic_case_id": "Appointment-1", "source_case_id": "Source-1", "source_mri_sha256": SOURCE,
        "reviewed_by": "Rehearsal inventory reviewer",
        "targets": [
            {"id": "A", "label": "First contour", "bookmark_ras_mm": [4., 4., 5.]},
            {"id": "B", "label": "Second contour", "bookmark_ras_mm": [12., 9., 10.]}
        ]
    }))
    .unwrap()
}

fn prepared() -> Vec<(String, Vec<u8>)> {
    vec![
        ("A".into(), source_case("First contour", A, A, 92)),
        ("B".into(), source_case("Second contour", B, B, 92)),
    ]
}

#[test]
fn each_loaded_target_uses_its_reviewed_bookmark() {
    let (case, first) = TargetCases::decode(pack(&roster(), prepared()).unwrap())
        .ok()
        .unwrap();
    assert_eq!(case.target_count(), 2);
    assert_eq!(case.id(0), Some("A"));
    assert_eq!(case.id(1), Some("B"));
    assert_eq!(first.metadata.finding, [4, 4, 5]);
    let second = case.target(1).ok().unwrap();
    assert_eq!(second.metadata.finding, B);
    assert_eq!(second.metadata.provenance.clinic_case_id, "Appointment-1");
    assert_eq!(first.volume_channels()[0], second.volume_channels()[0]);
    assert_ne!(first.volume_channels()[2], second.volume_channels()[2]);
}

#[test]
fn labels_and_geometry_cannot_trade_places() {
    let mut swapped = prepared();
    swapped[0].0 = "B".into();
    swapped[1].0 = "A".into();
    assert!(
        pack(&roster(), swapped)
            .unwrap_err()
            .contains("different contour label")
    );

    let mut mislabeled = prepared();
    mislabeled[0].1 = source_case("First contour", B, B, 92);
    assert!(
        pack(&roster(), mislabeled)
            .unwrap_err()
            .contains("reviewed MRI bookmark")
    );

    let mut wrong_surface = prepared();
    wrong_surface[0].1 = source_case("First contour", A, B, 92);
    assert!(
        pack(&roster(), wrong_surface)
            .unwrap_err()
            .contains("bookmark or contour")
    );
}

#[test]
fn omitted_targets_fail_at_preparation_and_open() {
    let mut candidates = prepared();
    let _ = candidates.pop();
    assert!(
        pack(&roster(), candidates.clone())
            .unwrap_err()
            .contains("Target B")
    );
    let mut incomplete = MAGIC.to_vec();
    block(&mut incomplete, &roster());
    block(&mut incomplete, &candidates[0].1);
    assert!(
        TargetCases::decode(incomplete)
            .err()
            .unwrap()
            .contains("Target B is missing")
    );
}

#[test]
fn both_targets_must_use_identical_prepared_mri_pixels() {
    let mut candidates = prepared();
    candidates[1].1 = source_case("Second contour", B, B, 81);
    assert!(
        pack(&roster(), candidates)
            .unwrap_err()
            .contains("prepared MRI")
    );
}

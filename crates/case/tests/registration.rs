use std::{collections::HashMap, fs, path::Path};

use lupa_case::{Demo, Plane, resection::Resection, section};

fn case(folder: &str) -> Demo {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/case")
        .join(folder);
    let read = |name| fs::read(path.join(name)).unwrap();
    Demo::decode(
        &read("demo.json"),
        &read("volume.gz"),
        &read("brain.gz"),
        &read("finding.gz"),
    )
    .unwrap()
}

#[test]
fn one_finding_location_matches_mri_and_mesh_in_all_three_planes() {
    for folder in ["", "schwannoma"] {
        check_registration(&case(folder));
    }
}

fn check_registration(demo: &Demo) {
    let grid = demo.metadata.grid;
    let point = demo.metadata.finding;
    let world = grid.voxel_to_world(point);
    assert_eq!(grid.world_to_voxel(world), point);
    for plane in Plane::ALL {
        let index = point[plane.normal()];
        let [u, v] = grid.voxel_to_pixel(plane, point);
        assert_eq!(grid.pixel_to_voxel(plane, index, [u, v]), point);
        let slice = demo.slice(plane, index);
        assert_ne!(slice.finding[v * slice.width + u], 0);
        assert_ne!(slice.intensity[v * slice.width + u], 0);
    }
    for (axis, value) in world.into_iter().enumerate() {
        let mut positions = demo.finding.positions.iter().map(|vertex| vertex[axis]);
        assert!(positions.any(|vertex| vertex < value));
        assert!(positions.any(|vertex| vertex > value));
    }
    assert_eq!(
        grid.pixel_to_voxel(Plane::Axial, 0, [0, 0]),
        [grid.dimensions[0] - 1, grid.dimensions[1] - 1, 0,]
    );
    assert_eq!(
        grid.pixel_to_voxel(Plane::Sagittal, 0, [0, 0]),
        [0, grid.dimensions[1] - 1, grid.dimensions[2] - 1,]
    );
}

#[test]
fn sections_are_closed_and_keep_the_finding_relief() {
    for folder in ["", "schwannoma"] {
        check_sections(&case(folder));
    }
}

fn check_sections(demo: &Demo) {
    for plane in Plane::ALL {
        let index = demo.metadata.finding[plane.normal()];
        let slice = demo.slice(plane, index);
        let mesh = section::build(&slice);
        assert!(mesh.positions.len() > 1000);
        assert_eq!(mesh.positions.len(), mesh.accent.len());
        assert!(mesh.positions.iter().any(|v| v[2] == 0.0));
        assert!(
            mesh.positions
                .iter()
                .any(|v| v[2] == section::BASE_MM + section::RELIEF_MM)
        );

        let mut edges = HashMap::<_, (u32, i32)>::new();
        for triangle in mesh.positions.chunks_exact(3) {
            let key = |v: [f32; 3]| v.map(|value| if value == 0.0 { 0 } else { value.to_bits() });
            for i in 0..3 {
                let a = key(triangle[i]);
                let b = key(triangle[(i + 1) % 3]);
                assert_ne!(a, b);
                let (edge, sign) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
                let counts = edges.entry(edge).or_default();
                counts.0 += 1;
                counts.1 += sign;
            }
        }
        assert!(
            edges
                .values()
                .all(|&(count, winding)| count == 2 && winding == 0)
        );

        let stl = mesh.stl().unwrap();
        let faces = u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize;
        assert_eq!(faces, mesh.positions.len() / 3);
        assert_eq!(stl.len(), 84 + 50 * faces);
        for (facet, expected) in stl[84..].chunks_exact(50).zip(mesh.positions.chunks_exact(3)) {
            let component = |i| f32::from_le_bytes(facet[4 * i..4 * (i + 1)].try_into().unwrap());
            let normal = glam::Vec3::from_array(std::array::from_fn(component));
            let vertices = std::array::from_fn::<_, 3, _>(|i| {
                std::array::from_fn(|axis| component(3 + 3 * i + axis))
            });
            assert_eq!(&vertices, expected);
            assert!((normal.length_squared() - 1.0).abs() < 1e-4);
            let [a, b, c] = vertices.map(glam::Vec3::from_array);
            assert!(normal.dot((b - a).cross(c - a).normalize()) > 0.9999);
        }
    }
}

#[test]
fn a_local_bundle_loads_and_a_truncated_bundle_fails() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/case");
    let mut bundle = b"LFCASE\x01\0".to_vec();
    for file in ["demo.json", "volume.gz", "brain.gz", "finding.gz"] {
        let bytes = fs::read(path.join(file)).unwrap();
        bundle.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        bundle.extend_from_slice(&bytes);
    }
    assert!(Demo::decode_bundle(&bundle).is_ok());
    bundle.pop();
    assert!(Demo::decode_bundle(&bundle).is_err());
}

#[test]
fn meningioma_debulking_preserves_the_registered_tumor_frame() {
    let demo = case("");
    let mut model = Resection::new(&demo).unwrap();
    assert!((model.source_volume_ml() - demo.metadata.finding_volume_ml).abs() < 0.001);

    let bounds = |vertices: &[[f32; 3]]| {
        vertices.iter().fold(
            ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
            |(lo, hi), v| {
                (
                    std::array::from_fn(|j| lo[j].min(v[j])),
                    std::array::from_fn(|j| hi[j].max(v[j])),
                )
            },
        )
    };
    let (source_low, source_high) = bounds(&demo.finding.positions);
    let before = model.sample(0.0);
    let during = model.sample(0.60);
    let after = model.sample(1.0);
    let rewind = model.sample(0.0);
    let (low, high) = bounds(&before.tumor.positions);
    for j in 0..3 {
        assert!((low[j] - source_low[j]).abs() < 0.9 && (high[j] - source_high[j]).abs() < 0.9);
    }
    assert_eq!(before.removed_voxels, 0);
    assert!(during.removed_voxels > 0 && after.removed_voxels > during.removed_voxels);
    assert!(after.removed_ml < model.source_volume_ml());
    assert!(after.cut_surface.iter().any(|&weight| weight > 0.5));
    assert_eq!(before.tumor.positions, rewind.tumor.positions);
    assert_eq!(before.tumor.indices, rewind.tumor.indices);
}

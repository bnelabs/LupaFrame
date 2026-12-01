use std::{
    env, fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};

use lupa_case::{
    Demo,
    resection::{Resection, ResectionFrame},
};
use serde::Serialize;

const FPS: usize = 24;
const LAST_FRAME: usize = 191;
const APPROACH_START: usize = 0;
const APPROACH_END: usize = 44;
const FIRST_PASS: usize = 50;
const LAST_PASS: usize = 143;
const TOOL_OUT: usize = 160;

#[derive(Serialize)]
struct Frame {
    mesh: String,
    tip: [f32; 3],
    tool_visible: bool,
    approach: f32,
    removed_ml: f32,
}

#[derive(Serialize)]
struct Sequence {
    fps: usize,
    axis: [f32; 3],
    original_ml: f32,
    seed_ras_mm: [f32; 3],
    before_frame: usize,
    during_frame: usize,
    after_frame: usize,
    frames: Vec<Frame>,
}

fn write_surface(path: &Path, frame: &ResectionFrame) -> io::Result<()> {
    let mut out = BufWriter::new(fs::File::create(path)?);
    let mesh = &frame.tumor;
    out.write_all(&(mesh.positions.len() as u32).to_le_bytes())?;
    out.write_all(&(mesh.indices.len() as u32).to_le_bytes())?;
    for vertex in &mesh.positions {
        for coordinate in vertex {
            out.write_all(&coordinate.to_le_bytes())?;
        }
    }
    for index in &mesh.indices {
        out.write_all(&index.to_le_bytes())?;
    }
    for weight in &frame.cut_surface {
        out.write_all(&weight.to_le_bytes())?;
    }
    out.flush()
}

fn portion(frame: usize, start: usize, end: usize) -> f32 {
    let t = frame.saturating_sub(start) as f32 / (end - start) as f32;
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn export(case: &Path, folder: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let read = |name| fs::read(case.join(name));
    let demo = Demo::decode(
        &read("demo.json")?,
        &read("volume.gz")?,
        &read("brain.gz")?,
        &read("finding.gz")?,
    )?;
    if !demo
        .metadata
        .provenance
        .collection
        .to_lowercase()
        .contains("meningioma")
    {
        return Err("Use the prepared LupaFrame meningioma case.".into());
    }
    let mut resection = Resection::new(&demo)?;
    let original_ml = resection.source_volume_ml();
    fs::create_dir_all(folder)?;
    let axis = resection.outward();
    let mut previous = 0;
    let mut mesh = String::new();
    let mut current_count = 0;
    let mut state = resection.sample(0.0);
    let mut frames = Vec::with_capacity(LAST_FRAME + 1);
    for frame in 0..=LAST_FRAME {
        let cut = frame.clamp(FIRST_PASS, LAST_PASS);
        if frame == 0 || cut != previous {
            state = resection.sample(portion(frame, FIRST_PASS, LAST_PASS));
            if state.removed_voxels < current_count || state.tumor.indices.is_empty() {
                return Err(format!("Invalid removal geometry in frame {frame}.").into());
            }
            mesh = format!("tumor-{frame:04}.bin");
            write_surface(&folder.join(&mesh), &state)?;
            previous = cut;
            current_count = state.removed_voxels;
        }
        let retreat = portion(frame, LAST_PASS, TOOL_OUT);
        let arrival = 1.0 - portion(frame, APPROACH_END, FIRST_PASS);
        let tip =
            std::array::from_fn(|j| state.tip_mm[j] + axis[j] * (50.0 * retreat + 37.0 * arrival));
        frames.push(Frame {
            mesh: mesh.clone(),
            tip,
            tool_visible: (APPROACH_END + 1..TOOL_OUT).contains(&frame),
            approach: portion(frame, APPROACH_START, APPROACH_END),
            removed_ml: state.removed_ml,
        });
    }
    if state.removed_ml < 0.65 || state.removed_ml > original_ml - 0.65 {
        return Err("The example must show removal and residual tumor.".into());
    }
    let seed_ras_mm = demo.metadata.grid.voxel_to_ras(demo.metadata.finding);
    let sequence = Sequence {
        fps: FPS,
        axis,
        original_ml,
        seed_ras_mm,
        before_frame: APPROACH_END,
        during_frame: 111,
        after_frame: TOOL_OUT,
        frames,
    };
    serde_json::to_writer(
        BufWriter::new(fs::File::create(folder.join("sequence.json"))?),
        &sequence,
    )?;
    println!(
        "Finding RAS {seed_ras_mm:?} mm. Published grid {:.3} mL, illustrative removal {:.3} mL, residual {:.3} mL.",
        original_ml,
        state.removed_ml,
        original_ml - state.removed_ml
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [case, folder] = args.as_slice() else {
        return Err("Usage: lupa-meningioma-frames CASE_FOLDER OUTPUT_FOLDER".into());
    };
    export(case, folder)
}

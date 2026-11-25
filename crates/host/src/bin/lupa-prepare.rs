use std::{
    error::Error,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    process::Command,
};

use uuid::Uuid;

const USAGE: &str = "lupa-prepare nifti IMAGE LABEL METADATA OUTPUT.lfcase [BRAIN_MASK]\n\
                     lupa-prepare nrrd IMAGE LABEL METADATA OUTPUT.lfcase [BRAIN_MASK]\n\
                     lupa-prepare rtstruct SERIES RTSTRUCT ROI METADATA OUTPUT.lfcase BRAIN_MASK";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!("lupaframe-{}", Uuid::new_v4()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn python(script: &str, args: &[&OsStr]) -> Result<(), Box<dyn Error>> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools");
    let executable = std::env::var_os("LUPAFRAME_PREP_PYTHON").unwrap_or_else(|| "python3".into());
    let status = Command::new(executable)
        .arg(directory.join(script))
        .args(args)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{script} ended before the case was prepared.").into())
    }
}

fn prepare() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mode = args.first().and_then(|arg| arg.to_str()).unwrap_or("");
    if mode == "--help" || mode == "-h" {
        println!("{USAGE}");
        return Ok(());
    }
    let workspace = Scratch::new()?;
    let temp = &workspace.0;
    let (image, label, metadata, output, brain) = match mode {
        "nifti" if (5..=6).contains(&args.len()) => (
            PathBuf::from(&args[1]),
            PathBuf::from(&args[2]),
            &args[3],
            &args[4],
            args.get(5).map(PathBuf::from),
        ),
        "nrrd" if (5..=6).contains(&args.len()) => {
            let convert = |input: &OsStr, name: &str| -> Result<PathBuf, Box<dyn Error>> {
                let path = temp.join(name);
                python("nrrd_volume.py", &[input, path.as_os_str()])?;
                Ok(path)
            };
            (
                convert(&args[1], "image.nii.gz")?,
                convert(&args[2], "label.nii.gz")?,
                &args[3],
                &args[4],
                args.get(5)
                    .map(|path| convert(path, "brain.nii.gz"))
                    .transpose()?,
            )
        }
        "rtstruct" if args.len() == 7 => {
            python(
                "dicom_pair.py",
                &[&args[1], &args[2], &args[3], temp.as_os_str()],
            )?;
            (
                temp.join("scan.nii.gz"),
                temp.join("label.nii.gz"),
                &args[4],
                &args[5],
                Some(PathBuf::from(&args[6])),
            )
        }
        _ => return Err(USAGE.into()),
    };
    let output = Path::new(output);
    if output.extension().and_then(|ext| ext.to_str()) != Some("lfcase") {
        return Err("Choose an output filename ending in .lfcase.".into());
    }
    if output.exists() {
        return Err("Choose an output filename that is unused.".into());
    }
    let prepared = temp.join("prepared");
    let bundle = temp.join("case.lfcase");
    let mut command = vec![
        image.as_os_str(),
        label.as_os_str(),
        prepared.as_os_str(),
        OsStr::new("--metadata"),
        metadata,
        OsStr::new("--bundle"),
        bundle.as_os_str(),
    ];
    if let Some(brain) = &brain {
        command.extend([OsStr::new("--brain-mask"), brain.as_os_str()]);
    }
    python("prepare_case.py", &command)?;
    let mut destination = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output)?;
    if let Err(error) = io::copy(&mut File::open(bundle)?, &mut destination) {
        drop(destination);
        let _ = fs::remove_file(output);
        return Err(error.into());
    }
    println!("Case prepared at {}", output.display());
    Ok(())
}

fn main() {
    if let Err(error) = prepare() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

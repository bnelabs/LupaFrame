use std::{
    error::Error,
    ffi::OsStr,
    fs::{self, DirBuilder},
    io,
    path::{Path, PathBuf},
    process::Command,
};

use uuid::Uuid;

const USAGE: &str = "lupa-prepare nifti IMAGE LABEL METADATA OUTPUT.lfcase [BRAIN_MASK]\n\
                     lupa-prepare nrrd IMAGE LABEL METADATA OUTPUT.lfcase [BRAIN_MASK]\n\
                     lupa-prepare rtstruct SERIES RTSTRUCT ROI METADATA OUTPUT.lfcase BRAIN_MASK\n\
                     lupa-prepare list-rtstruct SERIES RTSTRUCT\n\
                     lupa-prepare import-rtstruct SERIES RTSTRUCT ROI_NUMBER OUTPUT.lfcase BRAIN_MASK\n\
                     lupa-prepare preview-mri SERIES OUTPUT.lfmri.gz\n\
                     lupa-prepare list-dicom-seg SERIES LESION_SEG BRAIN_SEG\n\
                     lupa-prepare import-dicom-seg SERIES LESION_SEG LESION_NUMBER BRAIN_SEG BRAIN_NUMBER OUTPUT.lfcase [--from-pacs]\n\
                     lupa-prepare targets REVIEWED_TARGETS.json OUTPUT.lfcase TARGET_ID TARGET.lfcase [TARGET_ID TARGET.lfcase ...]\n\
                     lupa-prepare lumbar DIAGNOSTIC.lfcase OUTPUT.lfcase [NUMBERING_MRI_SERIES]";

struct Scratch(PathBuf);

impl Scratch {
    fn new_in(parent: &Path) -> io::Result<Self> {
        let path = parent.join(format!(".lupaframe-{}", Uuid::new_v4()));
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn python(script: &str, args: &[&OsStr]) -> Result<(), Box<dyn Error>> {
    let executable = std::env::current_exe()?;
    let resources = executable
        .parent()
        .ok_or("The preparation tool has no parent directory.")?
        .join("../Resources");
    let bundled_tools = resources.join("scan-prep");
    let directory = if bundled_tools.is_dir() {
        bundled_tools
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools")
    };
    let runtime = resources.join("scan-python");
    let packaged_python = resources.join("../MacOS/scan-python3");
    let developer_python = runtime.join("bin/python3");
    let mut command = if packaged_python.is_file() {
        let mut command = Command::new(packaged_python);
        command
            .env_clear()
            .env("PYTHONHOME", &runtime)
            .env("PYTHONPATH", resources.join("../Frameworks"))
            .args(["-P", "-s", "-B", "-X", "utf8"])
            .arg(directory.join("run-packaged-preparation.py"));
        command
    } else if developer_python.is_file() {
        let mut command = Command::new(developer_python);
        command.args(["-I", "-B"]);
        command
    } else {
        let mut command = Command::new(
            std::env::var_os("LUPAFRAME_PREP_PYTHON").unwrap_or_else(|| "python3".into()),
        );
        command.arg("-B");
        command
    };
    let status = command.arg(directory.join(script)).args(args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{script} ended before the case was prepared.").into())
    }
}

fn publish_case(
    output: &Path,
    generate: impl FnOnce(&Path) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    if output.extension().and_then(|ext| ext.to_str()) != Some("lfcase") {
        return Err("Choose an output filename ending in .lfcase.".into());
    }
    if output.exists() {
        return Err("Choose an output filename that is unused.".into());
    }
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let staging = Scratch::new_in(parent)?;
    let bundle = staging.0.join("case.lfcase");
    generate(&bundle)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bundle, fs::Permissions::from_mode(0o600))?;
    }
    fs::File::open(&bundle)?.sync_all()?;
    fs::hard_link(bundle, output)?;
    println!("Case prepared.");
    Ok(())
}

fn prepare() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mode = args.first().and_then(|arg| arg.to_str()).unwrap_or("");
    if mode == "--help" || mode == "-h" {
        println!("{USAGE}");
        return Ok(());
    }
    if mode == "targets" && args.len() >= 3 && (args.len() - 3).is_multiple_of(2) {
        return publish_case(Path::new(&args[2]), |output| {
            let roster = fs::read(&args[1])?;
            let candidates = args[3..]
                .chunks_exact(2)
                .map(|pair| {
                    let id = pair[0].to_str().ok_or("The target ID must be UTF-8.")?;
                    Ok::<_, Box<dyn Error>>((id.to_owned(), fs::read(&pair[1])?))
                })
                .collect::<Result<_, _>>()?;
            fs::write(output, lupa_case::targets::pack(&roster, candidates)?)?;
            Ok(())
        });
    }
    if mode == "preview-mri" && args.len() == 3 {
        return python(
            "dicom_pair.py",
            &[OsStr::new("preview-mri"), &args[1], &args[2]],
        );
    }
    if mode == "lumbar" && matches!(args.len(), 3 | 4) {
        return publish_case(Path::new(&args[2]), |bundle| {
            let diagnostic = fs::read(&args[1])?;
            let reference = if let Some(series) = args.get(3) {
                let folder = bundle
                    .parent()
                    .ok_or("The case staging folder is missing.")?;
                let metadata = folder.join("numbering.json");
                let preview = folder.join("numbering.lfmri.gz");
                python(
                    "dicom_pair.py",
                    &[
                        OsStr::new("preview-mri"),
                        series,
                        preview.as_os_str(),
                        OsStr::new("--source-metadata"),
                        metadata.as_os_str(),
                    ],
                )?;
                Some((fs::read(metadata)?, fs::read(preview)?))
            } else {
                None
            };
            let reference = reference
                .as_ref()
                .map(|(meta, preview)| (meta.as_slice(), preview.as_slice()));
            fs::write(bundle, lupa_case::lumbar::pack(&diagnostic, reference)?)?;
            Ok(())
        });
    }
    if mode == "list-rtstruct" && args.len() == 3 {
        return python(
            "dicom_pair.py",
            &[&args[1], &args[2], OsStr::new("--list-rois")],
        );
    }
    if mode == "list-dicom-seg" && args.len() == 4 {
        return python(
            "dicom_pair.py",
            &[
                OsStr::new("seg"),
                &args[1],
                &args[2],
                &args[3],
                OsStr::new("--list"),
            ],
        );
    }
    let workspace = Scratch::new_in(&std::env::temp_dir())?;
    let temp = &workspace.0;
    let source_metadata = temp.join("source.json");
    let (image, label, metadata, output, brain): (
        PathBuf,
        PathBuf,
        &OsStr,
        &OsStr,
        Option<PathBuf>,
    ) = match mode {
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
        "import-rtstruct" if args.len() == 6 => {
            python(
                "dicom_pair.py",
                &[
                    &args[1],
                    &args[2],
                    &args[3],
                    temp.as_os_str(),
                    OsStr::new("--roi-number"),
                ],
            )?;
            (
                temp.join("scan.nii.gz"),
                temp.join("label.nii.gz"),
                source_metadata.as_os_str(),
                args[4].as_os_str(),
                Some(PathBuf::from(&args[5])),
            )
        }
        "import-dicom-seg" if args.len() == 7 || (args.len() == 8 && args[7] == "--from-pacs") => {
            let mut options: Vec<&OsStr> = vec![
                OsStr::new("seg"),
                &args[1],
                &args[2],
                &args[4],
                OsStr::new("--select"),
                &args[3],
                &args[5],
                OsStr::new("--output"),
                temp.as_os_str(),
            ];
            if args.len() == 8 {
                options.push(&args[7]);
            }
            python("dicom_pair.py", &options)?;
            (
                temp.join("scan.nii.gz"),
                temp.join("label.nii.gz"),
                source_metadata.as_os_str(),
                args[6].as_os_str(),
                Some(temp.join("brain.nii.gz")),
            )
        }
        _ => return Err(USAGE.into()),
    };
    let prepared = temp.join("prepared");
    publish_case(Path::new(output), |bundle| {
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
        if matches!(mode, "import-rtstruct" | "import-dicom-seg") {
            command.push(OsStr::new("--preserve-scan"));
        }
        if mode == "import-dicom-seg" {
            command.push(OsStr::new("--registered-labels"));
        }
        python("prepare_case.py", &command)
    })
}

fn main() {
    if let Err(error) = prepare() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

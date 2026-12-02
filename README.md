# LupaFrame

LupaFrame is a consultation viewer for neurosurgeons and neurologists. The native macOS preview opens with a searchable index of 42 procedures across six specialties. The index describes the clinical purpose and intended result of each procedure and includes two interactive example MRI cases.

## Procedure library

Build with `sh tools/build-native.sh` and open `target/native/LupaFrame.app`. Search by procedure or abbreviation, or filter by specialty. Meningioma resection opens first. It and vestibular schwannoma resection include published example MRIs with source tumor masks. **Inspect MRI** opens the axial, coronal and sagittal viewer. The slice controls show the source RAS position and **Focus on finding** centers the view on the finding in the current plane. The imaging examples show pre-treatment anatomy. The procedure descriptions describe the intended change.

**Play 3D resection** shows the meningioma intact, during illustrative internal debulking, and with residual tumor. The original and remaining surfaces use the same MRI coordinates. The local viewing cutaway stays fixed as the Rust model removes part of the tumor label. Tissue appearance, the instrument, and its motion are illustrative. The example uses fixed surrounding anatomy and models a geometric removal volume.

To regenerate the film with Rust, Blender 4.5, and FFmpeg, run these commands from the repository root.

```sh
cargo run --locked --release -p lupa-host --features atlas-prep --bin lupa-meningioma-frames -- web/case target/meningioma/geometry
blender -b --factory-startup --python tools/render_meningioma.py -- web/case target/meningioma/geometry target/meningioma/render --engine eevee --resolution 1600 --samples 12
ffmpeg -framerate 24 -i target/meningioma/render/frame-%04d.png -c:v libx264 -crf 16 -pix_fmt yuv420p -movflags +faststart native/assets/meningioma-resection.mp4
```

The selection research is recorded in the [procedure catalog](crates/case/src/procedure-catalog.json), which identifies the source, region, period and evidence type for each figure. [Global Neurosurgery Initiative](https://pubmed.ncbi.nlm.nih.gov/29701548/) · [Japan Neurosurgical Society registry](https://pmc.ncbi.nlm.nih.gov/articles/PMC8666296/) · [Global Neurotrauma Outcomes Study](https://pubmed.ncbi.nlm.nih.gov/35305318/)

Set `LUPA_REFERENCE_CASES_DIR` to the prepared review package when building the registered meningioma preview. Each case directory (`remind-017` and `sub-olf01`) contains `case.lfcase` and `review.mov` or `review.mp4`. The meningioma panel opens on ReMIND-017, and the case picker changes both the video and **Inspect MRI**. From MRI, **Review resection** opens at the first modeled operative chapter with the current slice beside the video. **Back to MRI** restores the current plane, slice, and tumor outline setting. Choose **Chapters** during the full review to start at a specific stage or return to the reveal. ReMIND-017 also offers **Extended rim pass (4K)** from `rim-4k.mp4` and **First rim lift (4K)** when `rim-first-4k.mp4` is included. The registered movies show modeled operative motion and acquired MRI endpoints. [ReMIND](https://doi.org/10.7937/3RAG-D070) · [OpenNeuro ds007345](https://openneuro.org/datasets/ds007345)

### Render review

Review the exported movie at native resolution and at playback speed before replacing a case film. Check the portrait, translucent reveal, exposure, debulking, rim removal, and MRI endpoint. Look for credible facial proportions and lighting, clear depth at the reveal, stable tissue contours, and a sharply visible instrument tip and tissue interface through each contact. Where the scene depicts contact-driven removal, check the tip against the preceding tissue mesh and verify that contact comes before removal. Verify that the reveal holds the published lesion in scan coordinates throughout the camera move. Compare the actual frames with the skull-base animation for material and lighting quality, the planning figures for anatomical clarity, and the microscope footage for the appearance of instrument contact and tissue movement. [Ghost Medical meningioma animation at 0:19–0:24](https://ghostmedical.com/video/transpetrosal-surgical-approach-for-petroclival-meningioma-removal-baylor-scott-white/) · [Surgical Theater planning examples, figures 1 and 2](https://pmc.ncbi.nlm.nih.gov/articles/PMC11096627/#F1) · [Published microscope footage at 4:44](https://pubmed.ncbi.nlm.nih.gov/41568193/)

Check the full instrument and the moving fragment against relevant surrounding anatomy throughout approach, contact, and withdrawal. For contours inferred from scans, report whether modeled intersections change when the contour shifts within the limits of the available imaging. Record which shots improved over the previous export and where the published examples still read better. Keep clips with unresolved intersections in review.

## Cranial exposure preview

Launch the app with `--exposure` to open the cranial exposure preview. Choose **Woman · 59 years** or **Man · 39 years** to load the head and shoulders from that reference's CT. **Play demonstration** moves from the CT-derived exterior to a controlled virtual tool pass. Drag the tool-travel slider to inspect the simulation. Change the tip diameter to recompute removal. **Before** and **Simulation** compare the same view, and the CT pane marks the corresponding removed voxels in teal.

Rust advances the geometric model in physical millimetres and generates the altered bone surface and CT comparison. The simulation estimates the volume intersected by the moving virtual tip in the thresholded cranial bone. The demonstration trajectory is illustrative. Validation against physical removal, tool forces and soft-tissue responses are future work.

Use the native executable to open the exposure preview or check the two prepared references and the rendered result directly.

```sh
cargo test --locked --workspace
target/native/LupaFrame.app/Contents/MacOS/LupaFrame --exposure
target/native/LupaFrame.app/Contents/MacOS/LupaFrame --check-procedure target/native/procedure-review
```

Launch with `--consultation` to open the original scan consultation interface.

## Native 3D consultation viewer

On Apple silicon with Xcode tools, CMake, and Rust available, build with `sh tools/build-native.sh` and launch the native executable with `--consultation`. The build keeps its SDK and compiled dependencies under `target`. The app bundle contains the Filament renderer, VTK scan viewer and demo data.

- **Play walkthrough** moves from a photographic Visible Human reference body to a 3D view of the case. The body opening and the case are labeled by source. In the case view, the brain fades so the growth can be seen in its original position. The camera moves while the case anatomy stays fixed.
- Choose **Scan** to see the linked MRI sections. **Top**, **Front**, and **Side** choose the cut direction. Drag the depth slider to explore the prepared slices.
- **Clinician details** shows the grayscale source section, scan coordinates, segmentation provenance, and measurements. **Open case** loads a prepared `.lfcase` locally. **Export print STL** exports the selected section in millimetres for a slicer.
- **Whole body anatomy** lets you turn the body, adjust skin opacity, or move into the head, neck, or heart. **Cervical nerves** continues from the body to a separate MRI-derived neck reference. **Cortical folds** shows both hemispheres of the 7 T reference. The cases use their own MRI and labels.
- **Head and neck photographs** lets you move through the skull and neck using photographs of the Visible Human specimen. Choose a view, drag the depth slider, or play the section tour. The surface and the pictures share the same physical grid.
- **Detail** is the default. It uses screen-space occlusion, temporal antialiasing and contact-hardening shadows. Switch it off for the lighter rendering path.

Run the native renderer and scan-alignment checks with the same assets and camera path used in the app.

```sh
target/native/LupaFrame.app/Contents/MacOS/LupaFrame --benchmark target/native/verification
```

The optional `--record-film` command renders the 20.4-second 3D walkthrough at 2880 × 1800 and 30 fps. Give it a named pipe to stream PPM frames into an encoder or a directory to save the individual frames. The recording uses a higher-quality lighting pass, with depth of field on the reference body and sharp focus through the case reveal. `--record` renders the same walkthrough at 1600 × 1000 and 60 fps.

The [SOFA compression example](native/mechanics/SoftMaterial.scn) is an independent mechanics check with prescribed material properties and a 2 N load on a synthetic specimen. The native consultation walkthrough uses the scan and labels directly.

## Browser prototype

Build the Rust viewer for WebAssembly and run the local Rust host.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.130
sh tools/build-web.sh
cargo run --locked -p lupa-host
```

Open [LupaFrame locally](http://127.0.0.1:4380). To choose another port, run `cargo run --locked -p lupa-host -- 4381`. The model uses WebGL 2. You can still browse the MRI and export an STL when WebGL 2 is unavailable.

The [clinic-facing website](http://127.0.0.1:4380/site/) runs on the same host and describes the product in development.

```sh
cargo test --locked --workspace
```

`lupa-case` owns the voxel grid, linked coordinates, and printable geometry. `lupa-render` owns the model, camera, picking, and shaders through Glow. `lupa-viewer` connects them to the browser through WebAssembly. `lupa-host` serves the local app and talks to printers. Native interfaces can reuse the case and rendering crates.

## Open a local case

Prepare a scalar scan and a matching, reviewed label volume. Use a brain-extracted scan or pass the aligned brain mask with `--brain-mask`. Supply the plain-language description and source details through `--metadata`. See `tools/schwannoma_metadata.json` for the fields.

```sh
cargo run --locked -p lupa-host --bin lupa-prepare -- \
  nifti scan.nii.gz labels.nii.gz case-metadata.json my-case.lfcase brain.nii.gz
```

Choose **Open case** in the native 3D consultation viewer or open `my-case.lfcase` under **Clinician details** in the browser viewer. Both read the case from your files. For a different label value, the underlying preparation script accepts `--label`.

For either bundled meningioma case, **Inspect MRI** opens the source scan. Select **Review resection** in the inspector to carry the selected plane, slice, and outline into the panel beside the modeled procedure. From the procedure library, **Review resection → Show MRI** opens the same panel. Hide the MRI to return to full-width playback.

In the MRI inspector, choose **Show 3D** to see the same case's scan-derived brain and tumor beside the MRI. **Translucent** reveals the tumor through the brain surface. **Linked slice** cuts the model at the plane and position selected in the MRI and maps the same scan pixels onto that cut. This works for bundled cases and prepared imports.

In the olfactory groove example, **Compare follow-up** displays the acquired follow-up MRI 538 days after surgery beside the original preoperative MRI. Both panels share the plane, slice position, and focus. The tumor outline belongs to the preoperative scan. An optional `followup.lfmri.gz` built with `tools/prepare_followup.py` goes beside the reference `case.lfcase`. The tool takes both acquired scans and an existing rigid RAS registration.

In the native case workspace, **Open from PACS** searches a DICOMweb endpoint by accession number or Study Instance UID. An accession must match exactly one study. If several studies match an accession, search by Study Instance UID. Check the returned patient ID, study date, accession, and Study Instance UID against the imaging order before choosing series. The app reuses the last successful endpoint while it is open. Enter any required bearer token for each search. LupaFrame checks the study, series, and instance identifiers in every retrieved file.

**Open MRI** displays the selected MRI in axial, coronal, and sagittal planes using its physical slice coordinates. It works without segmentation. The app uses automatic display contrast and reads the scan from temporary files. **Back to study** returns to the same PACS result and selected series. **Open local scan → Open DICOM MRI** provides the same review for a folder or ZIP with one classic single-frame MRI series. Use **Open prepared case** to open an existing `.lfcase` with its registered labels.

When a PACS study includes MRI and SEG series, **Prepare 3D case** opens the MRI, tumor SEG, and brain SEG selection. Use the same SEG for both roles if it contains two distinct segments. Confirm the source segments and choose where to save the prepared case. LupaFrame downloads the selected DICOM files temporarily and records the PACS origin in the case file. **Save series** exports the original DICOM files. You can start from a local DICOM folder or ZIP using **Open local scan → Prepare DICOM scan**. With **DICOM SEG**, LupaFrame checks the study, Frame of Reference, and any image references, then maps the source mask grids to the MRI display grid. With **RT Structure Set**, choose a matching contour and supply a NIfTI brain mask aligned to the original MRI grid.

**Save and inspect** opens the prepared MRI and its outline. Check the contour in the axial, coronal, and sagittal views, enter the reviewer name, and choose **Approve** to enable **Show 3D**. **Reject** hides the outline and keeps the source MRI available. LupaFrame records the decision and source provenance locally. Changing the MRI or contour requires a new review, even when the prepared case has the same filename.

Preparation runs locally using the bundled `lupa-prepare` tool. Set `LUPA_PREP_PYTHON_DIR` at build time to embed a relocatable Python installation with NumPy, SciPy, nibabel, scikit-image, pydicom, and any required DICOM pixel decoders. Otherwise, set `LUPAFRAME_PREP_PYTHON` at launch to point to an installed Python with those packages.

The `lupa-prepare` command also has `nrrd`, `rtstruct`, and `import-dicom-seg` modes. Run `lupa-prepare --help` for the arguments. The DICOM import paths use a classic single-frame MRI series. Binary SEG import requires patient-coordinate frame geometry. For other scanner series, use 3D Slicer or dcm2niix to prepare the aligned image and label first. The preparation command calls Python with NumPy, SciPy, nibabel, scikit-image, pydicom and pixel decoders for DICOM, and pynrrd for NRRD. Set `LUPAFRAME_PREP_PYTHON` if your environment uses a different Python executable.

[Technology review](docs/technology-review.md) · [Public data sources](docs/data-sources.md)

## Print a section

1. Select the MRI plane and slice.
2. Open **3D print** and download the STL. Its outline follows the extracted brain on that slice. The base is 3 mm thick, and the finding rises a further 1.4 mm when present.
3. Open the STL in your slicer and use the profile for your printer and material. The model is in millimetres. The on-screen colour identifies the finding. Printed colour depends on the slicing and printer setup.
4. In LupaFrame, choose **OctoPrint** or **Moonraker**, enter the local address, and check the connection. A typical OctoPrint address is `http://octopi.local`. Direct Moonraker connections commonly use port `7125`. Enter the printer software’s API key when required.
5. Upload the sliced `.gcode`. **Start print** asks for confirmation and checks that the printer is ready before submitting the job.

Printer credentials stay in memory while the page is open. The local host sends them to the selected printer service. Other slicers can import the downloaded STL directly.

## Case source

The meningioma example uses the first tumour study containing both `T1CE.nii.gz` and `truth.nii.gz` in the Hwang et al. dataset archive. The source is distributed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The second example uses the TCIA VS-SEG-101 contrast MRI and its published acoustic neuroma contour, with brain extraction by SynthStrip. [Meningioma dataset](https://doi.org/10.5281/zenodo.5945963) · [Vestibular schwannoma dataset](https://doi.org/10.7937/TCIA.9YTJ-5Q73) · [SynthStrip study](https://doi.org/10.1016/j.neuroimage.2022.119474)

The released meningioma MRI is already brain-extracted and uses an oblique grid. Preparation verifies the image and mask affines and preserves native voxel spacing for axis-aligned volumes. Oblique volumes are reformatted to RAS with linear interpolation for MRI and nearest neighbour for masks. Surfaces are lightly smoothed. The renderer and printable sections use that same grid in millimetres.

To reproduce the assets, run the preparation utility with NumPy, SciPy, nibabel, and scikit-image on the supplied brain-extracted T1CE and its published mask.

```sh
python tools/prepare_case.py T1CE.nii.gz truth.nii.gz web/case
```

# LupaFrame

LupaFrame is a consultation viewer with meningioma and vestibular schwannoma demos. Each opens on a translucent body reference and moves into the case's 3D anatomy to reveal the growth. The native macOS app uses Filament on Metal for lighting and camera moves, VTK for scan sections, and Rust for data preparation, case loading and printable geometry.

## Cranial exposure preview

The native app opens a clinician-led reference demonstration for neurosurgery and neurology. Choose **Woman · 59 years** or **Man · 39 years** to load the head and shoulders from that reference's CT. **Play demonstration** moves from the CT-derived exterior to a controlled virtual tool pass. Drag the tool-travel slider to inspect the simulation. Change the tip diameter to recompute removal. **Before** and **Simulation** compare the same view, and the CT pane marks the corresponding removed voxels in teal.

Rust advances the geometric model in physical millimetres and generates the altered bone surface and CT comparison. The simulation estimates the volume intersected by the moving virtual tip in the thresholded cranial bone. The demonstration trajectory is illustrative. Validation against physical removal, tool forces and soft-tissue responses are future work.

Build with `sh tools/build-native.sh`. Open `target/native/LupaFrame.app` or check the two prepared references and the rendered result directly.

```sh
cargo test --locked --workspace
target/native/LupaFrame.app/Contents/MacOS/LupaFrame --check-procedure target/native/procedure-review
```

Launch with `--consultation` to open the original scan consultation interface.

## Native macOS viewer

On Apple silicon with Xcode tools, CMake, and Rust available, build with `sh tools/build-native.sh`. Open `target/native/LupaFrame.app`. The build keeps its SDK and compiled dependencies under `target`. The app bundle contains its renderer and demo data.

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

Choose **Open case** in the native app or open `my-case.lfcase` under **Clinician details** in the browser viewer. Both read the case from your files. For a different label value, the underlying preparation script accepts `--label`.

The `lupa-prepare` command also has `nrrd` and `rtstruct` modes. Run `lupa-prepare --help` for the arguments. The RTSTRUCT path takes a classic single-frame DICOM folder or ZIP and a brain mask in the source frame. For other scanner series, use 3D Slicer or dcm2niix to prepare the aligned image and label first. The preparation command calls Python with NumPy, SciPy, nibabel, scikit-image, pydicom and pixel decoders for DICOM, and pynrrd for NRRD. Set `LUPAFRAME_PREP_PYTHON` if your environment uses a different Python executable.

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

# Anatomy data and licenses

Use CC0, public-domain, or attribution-only sources for the built-in cases and reference models. Check the license of the actual scan, labels, mesh, texture, and model weights before reuse. Record the source version, credit, and changes so the assets can be distributed with a paid app and used for mesh export and printing. Patient scans loaded by a clinic remain private cases. The project’s software license does not change the terms in this document.

These reference assets use fixed, processed releases of NLM data. See the links below for the source collections.

## Cranial exposure reference CT

Courtesy of the U.S. National Library of Medicine. The NLM Visible Human Project CT series are distributed as public-domain reference images through the National Cancer Institute Imaging Data Commons. The two cadaver references are individual examples in the chosen adult 35–64 age band. [NLM Visible Human Project in IDC](https://portal.imaging.datacommons.cancer.gov/collections/nlm_visible_human_project/)

| Preset | CT series UID | Observed source coverage |
| --- | --- | --- |
| Woman, 59 years | `1.3.6.1.4.1.5962.1.3.370.2.1672334394.26545` | 985 axial images with 1 mm depth spacing |
| Man, 39 years | `1.3.6.1.4.1.5962.1.3.32.4.1672334394.26545` | 844 axial images with 1 mm depth spacing |

The packaged preview shows the head and shoulders. The head volume is sampled in axis-aligned RAS at 1.5 × 1.5 × 1 mm. The exterior uses a 1.5 mm isotropic grid from the same series. Preparation uses each source image's position and spacing, applies its CT rescale slope and intercept, and interpolates onto both RAS grids. The bone layer keeps the largest connected region above 400 HU. The display exterior uses the largest connected region above −370 HU, fills enclosed air on axial slices, and applies a display filter before extracting its surface. The CT comparison and tool target share the prepared head grid. The source series and illustrative trajectory are recorded in each `reference.json`.

The two reference assets are packaged with the app. To prepare or replace them from canonical inputs, supply co-located, axis-aligned RAS head and context NIfTI volumes in millimetres, plus a manifest with the reference identity and trajectory fields from the packaged JSON.

```sh
cargo run --locked --release -p lupa-host --features atlas-prep --bin lupa-prepare-procedure -- \
    head-ras.nii.gz context-ras.nii.gz manifest.json new-reference-folder
```

## In the prototype

| Source | Content and preparation | License |
| --- | --- | --- |
| Hwang et al., Seoul National University | One contrast MRI and the published meningioma mask. LupaFrame reformats the image to RAS and derives the display and print surfaces. | [Dataset](https://doi.org/10.5281/zenodo.5945963) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Shapey et al., Vestibular-Schwannoma-SEG | VS-SEG-101 contrast MRI and the acoustic neuroma contour from the matching RTSTRUCT. LupaFrame rasterizes the label in the source image grid and derives the display and print surfaces. The brain mask used the authors' adult SynthStrip model without CSF. | [TCIA dataset and license](https://doi.org/10.7937/TCIA.9YTJ-5Q73) · [SynthStrip weights offered under MIT or CC BY 4.0](https://surfer.nmr.mgh.harvard.edu/docs/synthstrip/) |
| Cohen-Adad et al. and Valošek et al., Spine Generic Public Database | Spinal cord and C2–C8 dorsal nerve rootlets from the same 0.8 mm isotropic T2 MRI of subject `sub-amu02`. The rootlet reference combines four raters' labels using STAPLE. LupaFrame extracts and centers the surfaces in millimetres from that MRI's RAS grid. | [Source release](https://github.com/spine-generic/data-multi-subject/tree/r20250310) · [CC BY 4.0 license](https://github.com/spine-generic/data-multi-subject/blob/r20250310/LICENSE) · [Rootlet study](https://doi.org/10.1162/imag_a_00218) |
| Lüsebrink et al., 7 T longitudinal MRI | The published FreeSurfer pial surfaces of both hemispheres of `sub-yv98`, session `0481`. LupaFrame verifies each download's SHA-256, centers both surfaces together in millimetres, and preserves their 596,772 triangles. The studio material colors are illustrative. This reference is shown independently of the tumor cases. | [Dataset release and CC0 grant](https://doi.org/10.18112/openneuro.ds003563.v1.0.1) · [Study](https://doi.org/10.1038/s41597-021-00923-w) |
| Soltani, Fisher, Nickerson, Hunter and Castaneda Ruan, SPARC human whole-body scaffold, v8 | Skin, 50 named bone and cartilage surfaces, brainstem, heart, lungs, digestive and bladder surfaces, all 31 spinal levels and 962 drawable nerve paths. The published centerlines use illustrative thickness. The atlas's geometry and coordinates stay together in the whole-body and cervical reference views. | [Dataset and CC BY 4.0 grant](https://discover.pennsieve.io/datasets/307) · [DOI](https://doi.org/10.26275/BBVG-GJ86) |
| Visible Human Project, original direct-color male head series | 116 photographs from source numbers 1001–1231 at 2 mm intervals. LupaFrame crops and downsamples the source, removes the exterior blue mounting material and reconstructs the specimen's outline. The photographs supply the section colors and the surface color samples. Blue material inside the specimen remains visible. | Courtesy of the U.S. National Library of Medicine. [Source photographs](https://data.lhncbc.nlm.nih.gov/public/Visible-Human/Male-Images/PNG_format/head/index.html) · [NLM terms](https://www.nlm.nih.gov/databases/download/terms_and_conditions.html) |
| Visible Human Project, original direct-color male whole-body series | 235 source positions from numbers 1001–2873 at 8 mm intervals. LupaFrame removes the calibration cards and mounting block, reconstructs the photographed outline and samples its color. It interpolates four positions with blank or damaged outlines where the original specimen blocks meet. The reference body's partial translucency is for explanation. | Courtesy of the U.S. National Library of Medicine. [Source photographs](https://data.lhncbc.nlm.nih.gov/public/Visible-Human/Male-Images/PNG_format/index.html) · [NLM terms](https://www.nlm.nih.gov/databases/download/terms_and_conditions.html) |
| Segmented Internal Organs of the Visible Human Male, Höhne, Pflesser, Pommert, Riemer, Schiemann, Schubert, Schumacher and Tiede | The torso bones, lungs and bronchi, heart, liver, and spinal cord come from the published labels of the same specimen. The source labels are averaged onto a 2 mm grid for surface extraction. A single translation aligns the torso with the photographs. The largest translation difference from nine individual slice fits was 5 mm. | [Source dataset](https://doi.org/10.5281/zenodo.15882019) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |

The cervical surfaces are for viewing and contain some edges shared by more than two faces. The case cross-section exporter prepares its own print meshes. The whole-body reference is a fitted anatomical scaffold. Its nerve paths are drawn from the source team's landmark placements and literature. The right T7 posterior ramus lateral branch has zero-length geometry in the release and is omitted. The 7 T brain and cervical recordings each remain in their own source coordinate systems. [SPARC preparation and limitations](https://discover.pennsieve.io/datasets/307)

### Rebuild the body atlas

The source checksum list covers the SPARC v8 `files/derivative` metadata and the 35 mesh files selected from it. Copy `human_body_metadata.json` into the source folder and the corresponding mesh JSON files into its `derivatives` subfolder. The importer keeps a common millimetre scale, reorients the axes, welds duplicate surface vertices and wraps small tubes around the line segments. The camera targets are derived from the skin around the head, the C4 roots, both vestibular nerves and the heart. [Source files and license](https://discover.pennsieve.io/datasets/307)

```sh
cd source-folder
shasum -a 256 -c /path/to/LupaFrame/native/assets/body/source-sha256.txt
cd /path/to/LupaFrame
cargo run --locked --release -p lupa-host --features atlas-prep --bin lupa-prepare-body -- source-folder native/assets/body
```

### Rebuild the cervical atlas

Use the Spine Generic download instructions for release `r20250310`. Put `sub-amu02_T2w.nii.gz`, `sub-amu02_T2w_label-SC_seg.nii.gz`, and `sub-amu02_T2w_desc-staple_label-rootlets_dseg.nii.gz` in the source folder. The Rust command verifies the source files' SHA-256 hashes, dimensions, and RAS transforms. It uses labels 2 through 8 for the documented cervical rootlet levels and omits label 9. [Source release and download instructions](https://github.com/spine-generic/data-multi-subject/tree/r20250310)

```sh
cargo run --locked -p lupa-host --features atlas-prep --bin lupa-prepare-cervical-atlas -- source-folder new-atlas-folder
```

### Rebuild the photographic reference

Download the files in `native/assets/photographs/source-sha256.txt` from the NLM head series. Verify the SHA-256 list from the download directory. The original 0.33 mm in-plane and 1 mm depth spacing comes from the source. The importer reverses columns to RAS and uses the original file numbers to index the displayed orientation and depth. [Source acquisition](https://www.nlm.nih.gov/research/visible/getting_data.html) · [Source orientation and spacing](https://github.com/ImagingDataCommons/NLM-Visible-Human-Project-DICOM-Conversion)

```sh
cd source-folder
shasum -a 256 -c < /path/to/LupaFrame/native/assets/photographs/source-sha256.txt
cd /path/to/LupaFrame
cargo run --locked --release -p lupa-host --features atlas-prep --bin lupa-prepare-photographs -- source-folder native/assets/photographs
```

The consultation opening uses files listed in `native/assets/portrait/source-sha256.txt`. They span the six NLM anatomy folders. Keep the original file names in one folder. Extract the `labels` and `rgb` folders of the SIO archive to one directory. The second command checks orientation and estimates the translation from the shared photographs before making the organ surfaces. The reference body and a tumor example represent different people. The camera changes scenes before displaying the case. [Visible Human photographs](https://data.lhncbc.nlm.nih.gov/public/Visible-Human/Male-Images/PNG_format/index.html) · [SIO atlas](https://doi.org/10.5281/zenodo.15882019)

```sh
cargo run --locked --release -p lupa-host --features atlas-prep --bin lupa-prepare-photographs -- body-photos native/assets/portrait --body
cargo run --locked --release -p lupa-host --features atlas-prep --bin lupa-prepare-sio -- sio-source native/assets/portrait/body.rgba.gz native/assets/portrait
```

## High-resolution sources for the next models

| Anatomy | Source | What we can use it for |
| --- | --- | --- |
| Whole brain, vessels and cross-sections | [Lüsebrink et al. 7 T reference, CC0](https://doi.org/10.1038/s41597-021-00923-w) | Same-subject 0.25 mm T1 MRI, 0.45 mm T2 MRI and 0.15 mm time-of-flight angiography. Build a detailed reference from the volumes and review each structure that will be labeled. |
| Posterior fossa near an acoustic neuroma | [Vestibular-Schwannoma-SEG, CC BY 4.0](https://doi.org/10.7937/TCIA.9YTJ-5Q73) | Use the paired high-resolution T2 for the inner-ear region and its published cochlea and tumor contours where provided. Trace additional visible nerves on that scan with a clinician before displaying them as case anatomy. |
| Spinal nerves outside the cervical MRI's field of view | [SPARC Generic Human Spinal Nerves Scaffold, CC BY 4.0](https://doi.org/10.26275/S0PO-USDK) | Use the 31-nerve scaffold for a labeled teaching view. It is parameterized reference geometry. |
| Skull and vertebrae | [TotalSegmentator CT dataset, CC BY 4.0](https://doi.org/10.5281/zenodo.22688904) | Use published CT bone labels to create surfaces. Select a scan that covers the relevant anatomy. The source CT and its label map set the detail we can recover. |

Use an existing scan with permission to publish it and its derivatives when adding original open data. For a new public dataset, agree on consent and release terms with the imaging or donor institution before acquisition. De-identify both metadata and any identifying image content, then have a clinician review the traced structures. 3D Slicer can prepare segmentation masks and export model surfaces at no software-license cost. Imaging and expert annotation still take resources. [OpenNeuro publication requirements](https://docs.openneuro.org/user-guide/) · [DICOM confidentiality profiles](https://dicom.nema.org/medical/dicom/current/output/chtml/part15/chapter_E.html) · [3D Slicer license](https://slicer.readthedocs.io/en/latest/user_guide/about.html#license)

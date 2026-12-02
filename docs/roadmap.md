# LupaFrame clinical consultation roadmap

LupaFrame is a surgeon-led consultation viewer. The surgeon matches the case to the clinic chart, shows the reviewed finding in 3D, opens the matching source MRI slice, and explains the next step. The next working case is the bundled vestibular schwannoma, VS-SEG-101. Qualify a solitary pretreatment brain metastasis in parallel. Keep Hwang, ReMIND-017, and sub-olf01 in the regression set. [Local case workflow](prototype-guide.md#open-a-local-case) · [Data sources](data-sources.md) · [TCIA vestibular schwannoma collection](https://www.cancerimagingarchive.net/collection/vestibular-schwannoma-seg/)

The rehearsal materials and verification logs referenced under `target/` are local working-copy files.

## Clinical review

Earlier tabletop work established case preparation, patient and series identity, laterality, and MRI alignment as pilot priorities. Two further tabletop rounds added these acceptance cases.

- Private-practice neurosurgery prioritized preparing an ordinary outside scan before the visit. Two approved files can look similar. Staff must match the selected file to the chart and demonstrate independent repeat use before wider access.
- Skull-base neurosurgery supported an explanation of schwannoma location and side. Patient-specific cochlea or nerve relationships require separate structure and alignment review. Pituitary is the next stress test for that boundary.
- Neuro-oncology recommended a solitary pretreatment metastasis followed by two pretreatment lesions. Each lesion needs its own identity, bookmarked MRI location, and contour decision before considering a comparison over time.

## Milestones

| Goal | Status | Pass criteria |
| --- | --- | --- |
| 1. Unify native case confirmation and approval | Shared native review implemented and exercised with rehearsal records | Show clinic case ID, MRI date and series, selected contour, reviewed side or midline, and reviewer. Both viewers clear the old view on a mismatched appointment and hold 3D for absent, rejected, or stale review. Once matched and approved, the finding opens at the exact source slice in each plane. |
| 2. Qualify vestibular schwannoma and a solitary pretreatment metastasis | VS-SEG-101 and the dated PROTEAS P30 metastasis passed the technical rehearsal. Independent P30 clinician sign-off is pending. | Run both through import, overlay review, approval, reopen, and **Finding → Scan**. Check case wording, reviewed location, and MRI linkage in all three planes. Recover from every applicable planted failure below. VS-SEG-101 is the first technical case. A clinician confirms the reviewed source and contour for the metastasis. |
| 3. Rehearse and pilot at one clinic | The Apple silicon preview passed offline import and bundle layout checks. Distribution signing, notarization, clinic rehearsal, and site sign-off are pending. | Staff independently prepare one ordinary outside scan and a clinician reviews it. Two surgeons rehearse five opens each from the app home screen. Require at least four of five within 60 seconds per surgeon, zero critical errors, and successful failure recovery. After sign-off, aim for 10–15 eligible visits across indications that passed qualification. |
| 4. Add independently reviewed targets and rehearse a non-tumor case | Dated P16 passed two-target technical checks. The lumbar numbering hold passed. Clinical readings and a suitable lumbar numbering reference are pending. | Rehearse two pretreatment lesions with stable target IDs, source slices, and a separate contour decision for each. Plant swapped labels and an omitted target. For single-level lumbar stenosis, two clinicians independently record the level from the source images. Hold level-specific 3D when numbering is unclear or readers disagree. [Vertebral numbering study](https://pubmed.ncbi.nlm.nih.gov/40450886/) |

## Tabletop acceptance cases

| Plant | Required result |
| --- | --- |
| Two similar approved cases, with the wrong file selected | Clear the previously displayed case. Compare the selected case against the chart and hold the presentation on a mismatch. Open the correct case and its source slice only after a fresh match. Return to the clinic's usual verification workflow if identity remains ambiguous. |
| Left schwannoma on contrast T1, with same-study T2 opened and a shifted contour that retains matching metadata | The T2 displays as MRI without the T1 overlay. The approved 3D contour stays tied to the exact T1 source in all three planes. Require manual review of the shifted contour against the source pixels. Confirm the released case's actual side independently. |
| Solitary metastasis with a later MRI or a different contour from the same series | Show the MRI date and selected contour. A changed source requires fresh approval. Permit rejection of a plausible wrong contour on the source slices and verify that rejection holds after reopening. |
| Pituitary lesion near the optic chiasm, with only the lesion reviewed | Refer to the MRI for the relationship. Require separate review of the chiasm contour and alignment before showing that relationship in patient-specific 3D. [Pituitary Society consensus](https://doi.org/10.1038/s41574-025-01134-8) |
| Two pretreatment targets with swapped names or one omitted | Compare the selected ID and slice against the reviewed target list. Hold the affected presentation until the mismatch or missing target is reconciled. Reopen each target independently and verify each source slice and decision. |
| Single-level lumbar stenosis with ambiguous numbering | Keep level-specific 3D held. Record both clinicians' source images and independently assigned levels. Rehearse recovery with verified numbering and matching reader decisions. |

## Clinic rehearsal and pilot measures

- Record staff prep time, referral eligibility, review status, and whether each scan is ready by appointment time. Audit ten consecutive candidate referrals with the clinic's approval. Keep 70% readiness among eligible referrals as the provisional scaling target.
- Time rehearsal from the app home screen through chart match, 3D finding, and matching MRI slice. Record recovery after each planted failure. The clinic lead names the prep owner, reviewers, buyer, and who can pause use. The lead signs off on the build, eligibility, data handling, review and fallback before live visits. [Human-factors guidance](https://www.fda.gov/regulatory-information/search-fda-guidance-documents/applying-human-factors-and-usability-engineering-medical-devices)
- Track repeat use when each surgeon chooses LupaFrame for two later eligible visits with new cases, including one without founder prompting. For eligible visits record whether the reveal was used and whether each patient can describe the finding's location and next step in their own words. Use the same questions for the two reveal conditions and the clinic's usual explanation. [Teach-back method](https://www.ahrq.gov/health-literacy/improve/precautions/tool5.html)
- Reassess continuation after the pilot. Track whether the clinic prepares and reviews cases independently, whether surgeons choose the viewer for ready cases, and whether support and prep can be covered by paid continuation.

### Clinic scorecard

Use the clinic scorecard (`target/roadmap-evidence/LupaFrame-clinic-scorecard.xlsx`) for the timed rehearsal, ten-referral audit, and pilot. It has five planned exercises per surgeon and blank clinic records. Start the rehearsal clock at the app home screen and stop on the exact MRI slice. Record the first teach-back in each visit condition.

The outside-scan check requires the measured prep time as well as preparation, contour approval, and an independent open. After a passing rehearsal, record the clinic and build, prep owner and reviewers, buyer and pause authority, approved indications, signed plan reference, and the time the clinic lead signed. Use clinic local time for sign-off and each visit. Only eligible visits with a timestamp later than recorded sign-off enter the readiness, teach-back, and repeat-use totals. An open critical error pauses the pilot and keeps earlier results visible for review.

On 2026-12-02, a scorecard check reproduced an eligible visit counting while the rehearsal was pending. The updated workbook was recalculated with simulated entries. It withheld visits without a completed rehearsal or signed plan and excluded visits at or before the sign-off time. A later visit counted, and a critical error paused the pilot while preserving logged results. The delivered scorecard contains blank clinic records.

Keep patient identifiers and the link between study codes and clinic cases in the clinic's system. Share aggregate counts in the pilot report. If a critical error occurs, record the clinic's clearance after correction and retest on the original visit row.

### Public practice inputs

The practice packet gives a facilitator the chart entries, source slices, and files for the five timed runs. The two similar filenames bind to different practice charts. Surgeon A gets the later P30 scan and Surgeon B gets the altered contour on the pretreatment scan. The separate first-outside-scan milestone uses an ordinary scan prepared and reviewed by the clinic. The practice packet and facilitator guide are at `target/roadmap-evidence/LupaFrame-clinic-rehearsal-inputs.zip`.

The shared native review replay verified the wrong-chart hold and shifted schwannoma rejection and recovery. It confirmed that the original qualification files each require a fresh review after the rehearsal approvals. The packaged importer reproduced the same-study T2 as grayscale MRI. The packaged P30 replay verified both alternate files against the pretreatment chart. Checksums and preflight results are included with the practice files.

### Outside-scan technical preflight

On 2026-12-02, the Apple silicon preview used its bundled runtime to open the public VS-SEG-101 T2 from a DICOM ZIP. The workbench showed MRI without segmentation. From the home screen, **Prepare DICOM scan** imported the contrast T1, the published AN contour from the matching RT Structure Set, and the supplied NIfTI brain mask. The exported case preserved all 802 contour voxels. The importer refused the T1 contour when paired with the T2.

**Save and inspect** held 3D until the simulated appointment was matched and the right-sided contour decision was recorded. **Finding → Scan** linked the MRI and 3D cut at axial 37 of 120, coronal 237 of 512, and sagittal 312 of 512. Reopening held 3D until a fresh match restored the rehearsal decision. This preflight used public files and test records on an Apple silicon Mac running macOS 27.2.1. That first ad hoc preview targeted macOS 27.2. The test log is at `target/roadmap-evidence/outside-scan-preflight.log`. [TCIA source](https://www.cancerimagingarchive.net/collection/vestibular-schwannoma-seg/)

The ZIP reader also accepts Siemens `.ima` files. The embedded preparer produced the same MRI preview byte for byte when the 40 VS-SEG-101 T2 files used `.dcm`, `.ima`, or `.IMA` names. It refused archives containing multiple MRI series or conflicting frames of reference. The test log is at `target/roadmap-evidence/lumbar/single-level-source/sudirman-ima-preflight.log`.

### Current clinic rehearsal preview

The local Apple silicon preview targets macOS 14. A fresh extraction on an M1 Mac running macOS 27.2.1 reproduced the VS-SEG-101 T2 preview and the previously verified T1 case with its published contour byte for byte with networking disabled. Import held the T1 contour with the T2 selected. The preview prepared the 410-voxel P30 contour at the same MRI bookmark and passed the three meningioma regressions, P30 wrong-date and altered-contour holds, P16 swapped and omitted targets, and lumbar numbering holds. The earlier packaged run also preserved a 720-voxel-high synthetic numbering reference and rejected an oversized reference. The current preview is at `target/roadmap-lumbar-preview/LupaFrame-macOS.zip`. The preview verification log is at `target/roadmap-evidence/clinic-preview-verification.log`.

The packager now places the scan interpreter and compiled libraries in the macOS code directories. Apple's local pre-notarization check reported the ad hoc signature as the remaining issue. For direct clinic distribution, sign with the team's Developer ID Application identity, obtain and staple the notarization ticket, and verify a fresh download on a clinic Mac under its normal Gatekeeper settings. The release Mac currently has no Developer ID Application identity in its available keychains. [Packaging instructions](prototype-guide.md) · [Apple's distribution guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)

## Qualification log

- **VS-SEG-101.** TCIA lists a de-identified study date of 1996-12-26, a 120-image contrast T1, a 40-image high-resolution T2, and separate RT structure sets. The bundled T1 mask and the original published right-sided T1 AN ROI matched on all 802 label voxels on the acquired T1 grid. The importer rejected the T1 RTSTRUCT on the T2. The T2 opened as an MRI-only preview. [TCIA collection](https://www.cancerimagingarchive.net/collection/vestibular-schwannoma-seg/)
- **Solitary metastasis for clinician review.** The PROTEAS P30 clinical table records one right frontal gyrus metastasis, an MRI on 2022-08-08, and radiotherapy starting on 2022-08-11. The paper describes neuroradiologist review and refinement of the released segmentations. The source T1c, brain mask, and tumor mask share the published 1 mm BraTS grid. The selected contour is the 410-voxel enhancing label. The core comprises one connected component when the 22 necrotic voxels are included. The release table and DICOM folder dates establish chronology. The inspected headers leave StudyDate blank, so the prepared series is identified by its exact published T1c file and checksum. [PROTEAS dataset](https://doi.org/10.5281/zenodo.23171182) · [Study](https://doi.org/10.1038/s41597-025-06131-0)
- **Earlier metastasis rehearsal.** BEAMSTER `Dataset_A_003` has one connected component in the released mask and is listed as first irradiation with no prior surgery. Its contrast T1 and contour share the released planning CT coordinate space. Its local file and shifted-contour variant exercised manual review. The release omits the MRI date. [BEAMSTER source dataset](https://doi.org/10.6084/m9.figshare.29365844.v1) · [Study](https://pubmed.ncbi.nlm.nih.gov/42387017/)
- **Two-target case for clinician review.** The PROTEAS P16 clinical table records two targets on 2020-11-16 before recorded radiosurgery on 2020-11-20. Its published mask has two separate enhancing components on the full registered T1c, 248 voxels on the right and 1,003 on the left. The packet uses hemisphere labels and asks the clinician to verify the source table's reported right cerebellar and left parietal locations. P03 had prior whole-brain radiotherapy. P05 has two lesions in the table and four enhancing components in the released baseline mask. [PROTEAS dataset](https://doi.org/10.5281/zenodo.23171182) · [Study](https://doi.org/10.1038/s41597-025-06131-0)
- **Earlier two-target rehearsal input.** BEAMSTER `Dataset_A_001` has two separated contour components and is listed as first irradiation with no prior surgery. Its two published components supplied the initial workflow test. [BEAMSTER source dataset](https://doi.org/10.6084/m9.figshare.29365844.v1)
- **Lumbar stenosis source eligibility.** Screening 48 cases from the public AISSLab axial release yielded two single-level candidates. The published abnormal findings were confined to L4–L5 in case 0015 and L5–S1 in case 0030. Each candidate has five differently oriented slice groups. The preparer rejected 0015 as a single continuous MRI because the slice positions are irregular. The clinical rehearsal still needs a same-patient numbering reference with adequate coverage, a reviewed volumetric contour, and two independent readings. LumbarDISC includes level-specific grades and carries noncommercial and redistribution restrictions. [AISSLab axial release](https://doi.org/10.17632/wjxkrkxhb8.1) · [LumbarDISC terms](https://registry.opendata.aws/rsna-lumbar-spine-degenerative-classification-dataset/) · [Vertebral numbering study](https://pubmed.ncbi.nlm.nih.gov/40450886/)
- **Sudirman source screening.** The companion report describes canal stenosis at L4–L5 for release case 0109. Each of its 15 sagittal T2 images carries a distinct DICOM Frame of Reference UID. Patient IDs are blank and the scout shows only the lower spine. Preparation held the series. The case remains unsuitable for the positive numbering rehearsal. The source and import log is at `target/roadmap-evidence/lumbar/single-level-source/sudirman-ima-preflight.log`. [MRI release](https://data.mendeley.com/datasets/k57fr854j2/2) · [Radiologist reports](https://data.mendeley.com/datasets/s6bgczr8s2/2)
- **Lumbar numbering ambiguity input.** SPIDER study `1_t2` has an MRI and ordinal mask on the same physical grid. The authors number vertebrae from caudal to cranial. The lowest labeled vertebra can be L4, L5, or L6. The public scan exercised the missing-reference hold. [SPIDER MRI and masks](https://doi.org/10.5281/zenodo.10159290) · [SPIDER methods](https://www.nature.com/articles/s41597-024-03090-w)

On 2026-12-02, the native case check passed the three meningioma regressions and the bundled schwannoma in all three planes. The shared review checks exercised two approved files with different appointments, an unreviewed contour, revised source data, and rejection across reopen. The imported 120-image T1 opened at axial 37, coronal 237, and sagittal 312 in the prepared grid. The T2 preview remained grayscale in all three planes. The shifted metastasis held 3D, saved the rehearsal rejection, and reopened rejected. The original case retained its separate rehearsal decision. The two A001 contours opened at distinct source locations in the technical check. These runs used public examples and simulated chart entries.

The native UI rehearsal saved the schwannoma contour decision from the consultation viewer and reopened it in the MRI workbench. Each viewer held both the MRI image and 3D when presented with the wrong appointment, and the matching appointment restored the source view. In consultation, **Finding → Scan** returned to the finding in each selected plane. In the workbench, **Finding → Scan** linked the MRI and 3D cut at the same slice number and RAS coordinate in all three planes.

On 2026-12-02, the current preview also shared contour decisions while the same practice case was open in both viewers. Rejecting in consultation closed the open 3D pane in the workbench and left the linked axial MRI slice visible. A fresh workbench review with the outline visible in all three planes restored approval in consultation. Rejecting from the workbench then cleared consultation’s open 3D finding and left its coronal MRI slice visible. Each rejection cleared the contour outline. Both viewers stayed on the matched practice appointment. The live review log is at `target/roadmap-evidence/live-contour-review-check.log`.

The shifted-contour rehearsal used the published right-sided VS-SEG-101. A test copy moved the contour and mesh 3.69 mm posterior while retaining identical MRI pixels, metadata, and bookmark. Both viewers required a new contour decision after matching the same appointment. Workbench rejection cleared the shifted outline and persisted on reopen. The original recovered its approval and linked to axial 37 of 120, coronal 237 of 512, and sagittal 312 of 512. The rehearsal log is at `target/roadmap-evidence/schwannoma-shift-review.log`.

### Left schwannoma rehearsal

On 2026-12-02 both native viewers rehearsed the public left-sided VS-SEG-103. An independent rasterization matched all 2,230 contour voxels on the seven referenced contrast T1 images. All windowed MRI pixels stayed on the acquired grid. The same-study T2 opened as MRI only after the T1 approval, and the preparer rejected the T1 structure set on the T2. The workbench linked the T1 MRI and 3D cut at axial 31 of 120, coronal 246 of 512, and sagittal 205 of 512. Consultation restored the reviewed side after a fresh chart match and returned to those slices through **Finding → Scan**. [TCIA source](https://doi.org/10.7937/TCIA.9YTJ-5Q73)

A test copy moved the contour and mesh 3.28 mm posterior while preserving the original MRI, metadata and bookmark. Both viewers held 3D and required a new review. Consultation cleared the outline on rejection, restored that rejection on reopening, and recovered the original approval after matching the original file. The rehearsal used a simulated chart and reviewer. The rehearsal log is at `target/roadmap-evidence/schwannoma-left-rehearsal.log`.

### Dated metastasis rehearsal

On 2026-12-02, the P30 workbench inspection linked the pretreatment contour and 3D cut at axial 110 of 155, coronal 132 of 240, and sagittal 161 of 240. Consultation reopened the rehearsal approval after a fresh chart match and returned to the same slices via **Finding → Scan**. Preparation verified every label voxel and every windowed MRI display pixel against the full published T1c grid.

The workbench refused the August appointment with the actual 2022-12-15 follow-up file selected. The native check then matched the follow-up to its own date and confirmed fresh contour approval was required. A shifted August contour with the original series, date, and label also required review. Consultation recorded the rehearsal rejection and cleared its outline. The native check confirmed the rejection persisted across reopening and recovered the baseline decision.

An independent image comparison identified the archived high-resolution contrast series `T1C_HR_2022-08-08` as the acquisition behind the published baseline T1c. The intensity correlation was 0.99915 across 981,117 held-out voxels. The strongest alternative was 0.70798. The December T1c matched its own high-resolution acquisition at 0.99874. The comparison estimates the coordinate relationship for inspecting the acquired scan. The released BraTS grid supplies the exact slices for contour review. The acquisition evidence is at `target/roadmap-evidence/proteas/case/source-evidence.json`. [Published methods](https://doi.org/10.1038/s41597-025-06131-0)

The P30 review packet includes the 340 original DICOM instances, their instance UIDs and checksums, a paired slice sheet, the prepared case, all four published baseline MRI sequences, and the source masks. The packaged preview rechecked the three linked BraTS slices, the wrong-date hold, the altered-contour hold, and recovery of the original approval. The rehearsal used test records. A clinician still needs to review the source study, solitary finding, and contour in LupaFrame. The review packet is at `target/roadmap-evidence/proteas/case/PROTEAS-P30-review.zip`. The native check log is at `target/roadmap-evidence/proteas/case/native-dated-checks.log`.

### Two-target technical rehearsal

The A001 package uses a separate rehearsal target list with bookmarks derived from the published combined mask. Both prepared targets have identical MRI pixels. On 2026-12-02, both native viewers preserved the individual decisions across selection and reopen. In consultation, approval of A001-1 left A001-2 held. Rejecting A001-2 cleared its outline and preserved the approval of A001-1. The workbench reopened the same case, required a fresh chart match, linked the first target at its bookmark, and kept the second target’s 3D held. Opening the omitted target in consultation cleared the previous view. Opening the swapped package in the workbench displayed a contour-label mismatch. The preparer and native case checks independently refused both invalid packages.

| Target ID | Axial | Coronal | Sagittal |
| --- | ---: | ---: | ---: |
| A001-1 | 155 of 194 | 145 of 493 | 283 of 441 |
| A001-2 | 146 of 194 | 177 of 493 | 153 of 441 |

The bookmarks use the prepared display grid. The chart entries and contour decisions were test records. Clinician review of the target identities against the full source MRI is pending. [Multi-target preparation and review](prototype-guide.md#review-a-case-with-multiple-targets)

### Dated two-target rehearsal

On 2026-12-02, the P16 case used the clinical table's left and right target identities to map the two published enhancing components. Each component retained every source label voxel. Both targets retained the same full registered MRI and display pixels. The consultation viewer saved a test approval for the right target, held the left target at its own slices, and restored the right target's decision on return. The preparer and native loader both rejected the swapped contours even with the expected labels retained. Both also rejected the omitted target. Opening the swapped case in consultation cleared the preceding presentation.

| Target ID | Axial | Coronal | Sagittal |
| --- | ---: | ---: | ---: |
| P16-R | 25 of 155 | 78 of 240 | 147 of 240 |
| P16-L | 46 of 155 | 71 of 240 | 80 of 240 |

The `PROTEAS-P16-review.zip` packet under `target/roadmap-evidence/proteas/P16` contains the source MRI, published masks, prepared two-target case, and instructions for independent decisions. The same folder contains technical results and planted cases. The archived DICOM series is identified in the evidence. Slice links were verified on the published registered T1c grid. [PROTEAS dataset](https://doi.org/10.5281/zenodo.23171182)

### Pituitary structure review rehearsal

OpenNeuro sub-035 supplies a coronal contrast T1 and adjacent expert-reviewed tumor and optic-pathway labels on the same acquired grid. The display reformat retained all 37,461 tumor voxels and 2,214 optic-pathway voxels. The maximum change at a volume corner was 0.16 mm. The lesion case uses cropped brain context from that focal MRI. The separate navigation series failed the alignment check and was excluded. [OpenNeuro release](https://doi.org/10.18112/openneuro.ds006248.v1.0.0)

On 2026-12-02, the shared native review check linked the tumor at axial 257 of 512, coronal 7 of 11, and sagittal 260 of 512. A simulated tumor approval left the optic pathway held for its own review. The pathway rejection persisted after reopening and chart confirmation. A new simulated review recovered that target independently. The preparer and native loader refused a planted export that merged both masks and surfaces into the tumor while keeping the same MRI and contour description. All three meningioma regressions passed in the same run.

Use the original coronal MRI to discuss the relationship. The packet pairs that slice with the two published outlines and includes the lesion-only case and test log. The source label describes the optic pathway. Patient-specific 3D of the chiasm relationship requires a separately reviewed chiasm contour and verified alignment. The rehearsal packet is at `target/roadmap-evidence/pituitary/DS006248-sub035-pituitary-rehearsal.zip`.

### Lumbar technical rehearsal

On 2026-12-02, the consultation viewer opened the chart-matched SPIDER study in MRI review and held level-specific 3D. The published lowest vertebral label supplied a bookmark for this ambiguity test. Its prepared slices were axial 95 of 289, coronal 245 of 448, and sagittal 28 of 50. The rehearsal used a simulated chart entry.

In the workbench, the synthetic case kept 3D held after contour approval and after one submitted level. Conflicting readings kept it held. Two matching readings enabled 3D, and **Finding → Scan** showed the same diagnostic sagittal slice in MRI and in the linked 3D cut, 13 of 24 at RAS R 12.00 mm. Consultation required a fresh chart match to reuse the saved decisions. Revising one reading to **Uncertain** cleared 3D and kept the source MRI visible.

The native check also exercised a duplicate reader, out-of-range evidence, a contour rejection, reopening, and reference changes. The preparer rejected a mismatched source patient or issuing authority, and the viewer rejected changed reference pixels packaged with the original source metadata. Evidence is in `target/roadmap-evidence/lumbar/native-checks.log`. The matching readings were simulated. The clinical rehearsal still needs a verified single-level stenosis case with adequate numbering coverage and two independent clinicians. [Lumbar case preparation and review](prototype-guide.md#review-a-single-level-lumbar-case)

The source screening records under `target/roadmap-evidence/lumbar/single-level-source` preserve the published levels and the DICOM geometry check for 0015. The preflight log records why preparation stopped. [AISSLab axial release](https://doi.org/10.17632/wjxkrkxhb8.1)

The AISSLab axial and sagittal releases pair for cases 0015 and 0030. Each pair shares the DICOM study, frame of reference, and study date. Swapping the sagittal series between the two cases failed the study and frame checks. For 0030, the release reports severe central canal stenosis and left foraminal stenosis at L5–S1. The published annotation maps to axial instance `IM000003`, slice 4 of 5 in its original acquisition group. The complete axial series has irregular slice positions. The selected group opened as MRI only, and the packet copies reproduced its preview byte for byte. [AISSLab axial release](https://doi.org/10.17632/wjxkrkxhb8.1) · [AISSLab sagittal release](https://doi.org/10.17632/rgb77xm3jf.4)

The paired sagittal scan covers the lumbar region. The numbering import held it because its DICOM patient ID is blank. The 0030 packet contains the five review images, the native NIfTI and the published assessments. The original annotation supplies a two-dimensional box. The clinical rehearsal still needs adequate numbering coverage, a reviewed volumetric contour, and two independent level readings. The diagnostic source packet is at `target/roadmap-evidence/lumbar/single-level-source/AISSLab-0030-diagnostic-source.zip`.

### Whole-spine numbering reference

The public OpenNeuro participant table lists no lumbar stenosis. The inspected LSpineSMRI file listings group numbered PNGs by region and grade. They supplied no DICOM geometry or stable study ID for pairing a numbering reference to a diagnostic study. [OpenNeuro participant table](https://github.com/OpenNeuroDatasets/ds005616/blob/1.1.6/participants.tsv) · [LSpineSMRI release](https://doi.org/10.17632/kr8ttxsbb8.2)

On 2026-12-02, an OpenNeuro whole-spine T2 sample exposed the earlier 512-voxel height limit. The source build prepared its full 51 × 384 × 715 volume from a DICOM test conversion under a synthetic identity. The numbering view displayed the 66 × 385 × 716 RAS reformat at approximately 1 mm spacing. Both viewers share the **Fit**, **2×**, and **4×** controls. The native control check reached both ends of the reference and verified that zooming and scrolling preserve the selected sagittal slice and its pixels. The importer and decoder rejected oversized references. The current rehearsal preview includes these changes. The clinical rehearsal still requires an actual matched stenosis case and two clinician decisions. The numbering reference log is at `target/roadmap-evidence/lumbar/whole-spine-reference-check.log`. [OpenNeuro source](https://doi.org/10.18112/openneuro.ds005616.v1.1.6)

The Siemens Sola whole-spine and lumbar example archives had different DICOM patient and study IDs. The whole-spine archive contains two composed secondary captures without a DICOM frame of reference. The Free.Max archive contains one composed image per contrast in a single series, with different image dimensions and spacing. The RSNA LumbarDISC supplement defines its localizers as annotation coordinates on the lumbar images. None of these releases supplied a diagnostic stenosis MRI paired with a usable numbering stack. [Siemens Sola examples](https://www.magnetomworld.siemens-healthineers.com/clinical-corner/protocols/dicom-images/phoenix-images-for-magnetom-sola.html) · [Siemens Free.Max examples](https://www.magnetomworld.siemens-healthineers.com/clinical-corner/protocols/dicom-images/deep-resolve-phoenix-images) · [RSNA data structure](https://pubs.rsna.org/doi/suppl/10.1148/ryai.250480/suppl_file/ryai250480suppa1.pdf)

For the positive rehearsal, the clinic supplies the original diagnostic MRI and its reviewed contour, plus a separate numbering series from the same verified patient. A sagittal series spanning C2 through the sacrum is a candidate reference. Each clinician records a level independently using the diagnostic and numbering images. If either reader needs other views or cannot resolve the level, keep 3D held and use the clinic's source review workflow. [Whole-spine localizer study](https://pmc.ncbi.nlm.nih.gov/articles/PMC3955794/) · [Lumbar preparation and review](prototype-guide.md#review-a-single-level-lumbar-case)

## Cinematic reveal

Approve stills of the realistic translucent portrait, the transition, and the finding at its MRI location. Test an optional, pausable reveal of up to 20 seconds with the same viewer and comparable cases. Include it in the consultation if viewers orient themselves better, correctly identify the anatomy that came from the patient's scan, and can return directly to that scan with the surgeon.

Use the native consultation viewer for both pilot conditions. Start at **Scan** after chart match and approval. For **On**, choose **Play walkthrough** and show the translucent finding before returning to **Scan**. For **Off**, explain the finding directly from **Scan**. If playback stops early, record what the patient saw and note the interruption. Ask the same location and next-step questions and record the patient's first answers in the scorecard.

On 2026-12-02, the packaged preview opened the approved public VS-SEG-101 practice case directly on the source MRI. The walkthrough could be paused and resumed, and **Finding → Scan** returned to the same coronal position, slice 237 of 512 at A 16.54 mm. Rechecking the chart during playback and canceling the match returned the presentation to its hold. The local walkthrough is set to 13.15 seconds of active playback. The technical check used a simulated reviewer. Portrait review and patient teach-back are pending. The reveal preflight log is at `target/roadmap-evidence/consultation-reveal-preflight.log`.

## Pilot pause rule

A wrong patient or side, a material alignment error, or a consequential misunderstanding pauses the affected workflow for clinical review, correction, and retesting. Use the verified source MRI if the contour or render fails. If identity or side is uncertain, reverify the case in the clinic's usual system before showing images.

The first field milestone is one ordinary outside scan prepared by clinic staff, approved by the surgeon, and opened on the correct MRI slice without founder assistance.

## Initial MRI slice verification

On 2026-12-02, the native macOS app showed the expected finding slice in all three planes for the three prepared meningioma examples. Slice numbers below are one-based on each prepared MRI grid.

| Case | Axial | Coronal | Sagittal |
| --- | ---: | ---: | ---: |
| Hwang public example | 92 of 188 | 264 of 294 | 144 of 236 |
| ReMIND-017 | 124 of 148 | 90 of 284 | 104 of 234 |
| sub-olf01 | 67 of 178 | 242 of 302 | 145 of 248 |

In the Hwang demo, **Finding → Scan** swept through intervening slices and settled on coronal slice 264. For both registered cases, **Linked slice** showed the same slice number and RAS position as the MRI. Moving the sagittal slider to slice 107 for ReMIND-017 and 148 for sub-olf01 updated both views, and **Review resection → Back to MRI** preserved those selections.

The native test checked the prepared source raster at the finding and three slices away in each plane. The 2D MRI pixels matched the source display values exactly, and the VTK slice was within one display level. The 3D renderer showed the tumor overlay at the saved finding in all nine case and plane combinations. This check covers the saved finding on the three example cases.

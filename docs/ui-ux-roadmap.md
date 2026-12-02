# LupaFrame UI and UX roadmap

Redesign LupaFrame so a first-time user can choose a case, understand the finding, and reach its source MRI. The build remains a work-in-progress preview. Independent clinical review, site sign-off, and the pilot are tracked in the [clinical roadmap](roadmap.md).

The current release focus is the standalone app on macOS, Windows, and Linux. The selected motto is **Find it together.** The browser-only version is deferred.

The desktop redesign supports the same reviewed-case workflow across platforms. The clinical roadmap sets the competitive deliverables for clinic setup, outside-scan intake, trustworthy contour editing, patient comprehension and measured advantage. [Competitive milestones and deliverables](roadmap.md#competitive-milestones-and-deliverables)

## Baseline

On 2 December 2026, the clean local `main` and GitHub `main` matched at `ecfe647409a7900d6a2c4fe12de8ff3ba94fc3c5`. The redesign starts there on `codex/ui-ux-revamp`. Visual comparisons use the [v0.1.0-alpha.2 release](https://github.com/bnelabs/LupaFrame/releases/tag/v0.1.0-alpha.2) at `f6299fb3fc40d96f6d7f149287ae9548d68c8a67`. Its [package workflow](https://github.com/bnelabs/LupaFrame/actions/runs/46912838829) passed. Later changes on `main` cover the README, release guide and release-note generator.

## Milestones

| Milestone | Status | Acceptance check | Evidence |
| --- | --- | --- | --- |
| 1. Baseline and first use | Complete | Run the release, capture its default, busy, empty, held, and error states, then open a practice case, locate the finding, return to its MRI, and recover from a wrong case or series. Map the existing entry points. | [Released workflow and captures](#released-workflow). |
| 2. Visual direction and prototype | Native preview ready for review | Show native home, review, and linked study views with the same VS-SEG-101 finding in reviewed and review-required states. Confirm the direction with the user before wider implementation or costly rendering. | [Design review](#design-review) · [Running Mac preview](#native-workbench-preview). |
| 3. Native implementation | Workbench preview built and tested | Rework home and procedure library, PACS and local intake, chart matching, contour review, 3D consultation, MRI workbench, cranial exposure, and STL export. Verify reopening, case changes, held states, and recovery through the app. | [Native workbench evidence](#native-workbench-preview) · [Native launch and build guide](prototype-guide.md). |
| 4. Windows and Linux desktop implementation | Standalone packaging verified. Visual rollout awaits design approval. | Bundle the local viewer in a standalone app window for x86-64 and ARM64. Rework public case selection, MRI and model controls, atlas, case details, STL, and printer setup. Verify offline launch, keyboard, zoom, resize, errors, and MRI and STL without WebGL 2. | [Standalone app checks](#standalone-windows-and-linux) · [Package guide](releases.md#try-a-standalone-windows-or-linux-build). |
| 5. Verification and handoff | WIP package matrix verified. Broader acceptance pending. | Re-run the same baseline workflows and clinical fixtures. Record prompting, recovery, accessibility, and load, slice, and resource performance on the same hardware. Run the locked workspace tests, native review check, local-host smoke tests, and hosted package workflow with publication disabled. Preserve one reproducible candidate and its evidence. | [Preview verification](#preview-verification) · [Clinical acceptance fixtures](roadmap.md#tabletop-acceptance-cases). |

The published alpha.2 Windows and Linux packages open in the system browser. The desktop preview reuses the bundled viewer and assets through WebView2 on Windows and WebKitGTK on Linux. [Embedded viewer platform requirements](https://github.com/tauri-apps/wry#platform-considerations) · [WebView2 distribution](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution)

## Released workflow

The Codex developer walkthrough ran on 2 December 2026 on an Apple M1 Mac with 16 GB of memory and macOS 27.2.1. An isolated home directory held the simulated review records. Both archives matched the published checksums. The Mac ran the released Apple silicon executable. The in-app browser ran the HTML, WebAssembly and data extracted byte for byte from the Linux ARM64 release, served by a macOS build of the same Rust host. The linked hosted run covers package checks on Windows and Linux.

| Step | Observed behavior and first-use finding | Capture |
| --- | --- | --- |
| Start native | The app opens on a selected procedure in the 42-item library. Practice cases look like other entries. Procedure copy clipped at the right edge of its column on this Mac. A search with zero matches offers little guidance for resetting it. | [Default](../target/ui-ux/baseline/01-native-start.jpg) · [Schwannoma](../target/ui-ux/baseline/02-native-practice-case.jpg) · [Empty search](../target/ui-ux/baseline/10-native-empty-search.jpg) |
| Open and review | Select Vestibular schwannoma resection → **Inspect MRI**. The MRI appears with 3D disabled. Inspect the contour in the three planes, choose **Contour review**, then enter the test reviewer and select Right. The disabled 3D action and short status require the user to find review in the top corner. | [Held](../target/ui-ux/baseline/03-native-bundled-review-required.jpg) · [Review form](../target/ui-ux/baseline/04-native-contour-dialog.jpg) · [Approved](../target/ui-ux/baseline/07-native-reviewed.jpg) |
| Return to source | In the workbench, choose **Show 3D**, move off the finding, then **Finding → Scan**. The MRI and 3D cut return to the same position. In consultation, the equivalent route uses separate **Finding** and **Scan** steps with **Top**, **Front**, and **Side** for the planes. Pausing playback exposes **Resume walkthrough** and keeps the reference body label visible. | [Workbench link](../target/ui-ux/baseline/09-native-linked-coronal.jpg) · [Consultation MRI](../target/ui-ux/baseline/17-native-consultation-mri.jpg) · [Consultation finding](../target/ui-ux/baseline/18-native-consultation-finding.jpg) · [Paused](../target/ui-ux/baseline/19-native-consultation-paused.jpg) |
| Match a prepared case | **Open local scan → Open prepared case** opens the full-grid VS-SEG-101 fixture. A wrong date holds both MRI and 3D. The correct date restores MRI and offers contour review. Cancel after **Recheck appointment** returns to the hold. The user has to reopen the chart form after an error. | [Chart required](../target/ui-ux/baseline/11-native-chart-hold.jpg) · [Wrong date](../target/ui-ux/baseline/12-native-wrong-date.jpg) · [Recovered MRI](../target/ui-ux/baseline/13-native-correct-chart-review-required.jpg) · [Cancel](../target/ui-ux/baseline/14-native-cancelled-match.jpg) |
| Find a study | **Open from PACS** asks for an endpoint and accession or Study Instance UID. A loopback test endpoint returned an empty study list after a delay. A disabled button carried the busy state, followed by a retry dialog. The local-scan menu offers **Open DICOM MRI** and **Prepare DICOM scan** alongside prepared case intake. | [Busy](../target/ui-ux/baseline/15-native-pacs-loading.jpg) · [No study](../target/ui-ux/baseline/16-native-pacs-empty.jpg) |
| Inspect browser MRI | Choose Vestibular schwannoma in **Demo case**. The main screen shows a color cross-section. Open **Clinician details** and find **Source MRI** below the metadata and import controls. An arrow key moved axial slice 26 to 27 and updated its RAS position. | [Default](../target/ui-ux/baseline/20-browser-start.jpg) · [Schwannoma](../target/ui-ux/baseline/21-browser-schwannoma.jpg) · [Source dialog](../target/ui-ux/baseline/22-browser-source-mri.jpg) |
| Recover browser MRI | Simulate missing WebGL 2. Grayscale MRI still responds, and the STL action is enabled. A delayed missing case asset reveals loading and error states. The failed switch restores the picker to the previous case and explicitly says which view is retained. | [MRI fallback](../target/ui-ux/baseline/25-browser-without-webgl.jpg) · [Loading](../target/ui-ux/baseline/26-browser-loading.jpg) · [Error](../target/ui-ux/baseline/27-browser-case-error.jpg) |
| Use secondary tools | Browser **Nerve atlas** opened the reference atlas. **3D print** exposed the printer connection fields and produced a valid binary STL for axial 27 with 158,592 triangles and 7,929,684 bytes. Printer testing used the form only. Native `--exposure` opened the Visible Human CT demonstration and changing tool travel updated simulated removal. | [Browser atlas](../target/ui-ux/baseline/24-browser-atlas.jpg) · [Print](../target/ui-ux/baseline/23-browser-print.jpg) · [Native exposure](../target/ui-ux/baseline/28-native-exposure.jpg) |

The native workbench and consultation both returned to these positions from another slice in the bundled VS-SEG-101 display grid.

| Plane | Slice | RAS position |
| --- | --- | --- |
| Axial | 26 of 105 | S −28.59 mm |
| Coronal | 202 of 425 | A 16.54 mm |
| Sagittal | 233 of 349 | R 24.18 mm |

The separately imported full-grid VS-SEG-101 in the chart exercise showed axial 37 of 120 at the same S −28.59 mm. The bundled Hwang meningioma opened as the default case and passed the source linkage test. The release skipped ReMIND-017 and sub-olf01 because its bundle lacks the optional registered cases. The accessibility trees exposed plane names and the MRI position. The browser walkthrough exercised keyboard slice navigation. Timing, learnability and any prompting from independent first-use participants remain later checks.

### Technical baseline

- `cargo test --locked --workspace --jobs 2` passed 17 tests at `ecfe647`. The released `--check-case-review` passed both bundled cases, two approved appointments, stale source data, rejection and recovery. [Cargo log](../target/ui-ux/baseline/cargo-test.log) · [Native review log](../target/ui-ux/baseline/native-case-review.log)
- P30 rejected the wrong date and shifted contour and recovered the pretreatment case. P16 loaded both published targets and verified independent approvals and bookmarks. The lumbar check covered missing numbering reference, disagreement and revision. [P30](../target/ui-ux/baseline/native-P30.log) · [P16](../target/ui-ux/baseline/native-P16.log) · [Lumbar](../target/ui-ux/baseline/native-lumbar.log)
- The released `--benchmark` verified both findings against VTK slices and Metal renders. The medians were 3.57 ms for the 1280 × 800 interactive benchmark and 6.11 ms for 1600 × 1000 detail. Peak process memory for the full run was about 500 MiB. These measures cover the renderer and provide a repeatable reference for the candidate. [Metal benchmark](../target/ui-ux/baseline/native-render-benchmark.log)
- The local Rust host served the released WebAssembly with `application/wasm`. Browser console warnings and errors were empty on the normal path. The test endpoint injected a missing volume and simulated WebGL 2 unavailability. [Loopback test server](../target/ui-ux/support/serve-fixtures.py)
- With both released native viewers open on the same public VS-SEG-101 T1, selecting **Reject contour** in consultation withdrew the shared test approval. The already-open workbench disabled 3D and retained sagittal 233 of 349 at R 24.18 mm. Consultation returned to coronal 202 of 425 at A 16.54 mm. Both hid the outline. The two identical executables used one isolated review store. [Live observations](../target/ui-ux/review-fixtures/native-withdrawal.txt) · [Workbench](../target/ui-ux/review-fixtures/04-workbench-after-withdrawal.jpg) · [Consultation](../target/ui-ux/review-fixtures/03-consultation-after-withdrawal.jpg)
- The released importer read all 40 VS-SEG-101 T2 instances on the distinct T2 series. Its decoded preview raster and geometry matched the rehearsal bytes. The released native app also refused the P16 files with a swapped contour and an omitted target. [T2 import](../target/ui-ux/review-fixtures/t2-import.log) · [P16 planted files](../target/ui-ux/review-fixtures/p16-planted.log)

## Design review

The proposal starts with choosing a case. The source MRI stays visible while the neighboring pane shows either the 3D finding or the action that can open it. The case ID, MRI date, source series and review state sit above both views. The browser uses the same layout and identifies its contour as published. The MRI-only example explains the WebGL 2 requirement beside an available source scan.

The clickable design preview uses slices emitted by the existing native Rust MRI path, with their recorded physical aspect and RAS positions. It uses a still cropped from the released native 3D view. Review approval, intake and live 3D are represented for layout review. The prototype was tested at 1280 × 720 and 390 × 844. In each plane, moving to a nearby sample and choosing **Finding → Scan** restored the source coordinate. The held state retained MRI, removed 3D, and explained the required review. At laptop width the return action fit in the initial viewport.

[Open the interactive preview](../target/ui-ux/design/index.html) · [Native home](../target/ui-ux/design/native-home.jpg) · [Reviewed practice case](../target/ui-ux/design/native-reviewed.jpg) · [Review required](../target/ui-ux/design/native-review-required.jpg) · [Browser](../target/ui-ux/design/browser.jpg) · [Narrow MRI-only browser](../target/ui-ux/design/browser-mri-only-narrow.jpg)

The icon uses two scan frames and a focal point. CMake builds the standalone app icon from the vector source. The native library header uses **Find it together.** [Icon PNG](../target/ui-ux/design/lupaframe-icon.png) · [Editable icon SVG](../native/assets/lupaframe-icon.svg)

## Native workbench preview

The AppKit workbench puts the source MRI and 3D finding in adjacent panes. The right pane displays the next chart or contour action while 3D is held. The header carries the MRI date, sequence, reviewed side and reviewer. Native MRI and Metal rendering still use the shared case and review paths.

The developer opened VS-SEG-101 in the running AppKit preview, inspected the contour in all three planes, and recorded a simulated right-sided approval. From a different slice in each plane, **Finding → Scan** restored the released MRI and 3D coordinates in the table above. It placed keyboard focus on the MRI plane control. Rejection removed 3D and the outline while keeping the selected source slice. The fresh package reopened with the same rejection and showed how to start a new review. [UI observations](../target/ui-ux/candidate-checks/workbench-ui.log) · [Review required](../target/ui-ux/candidate-checks/native-workbench-review-required.jpg) · [Reviewed](../target/ui-ux/candidate-checks/native-workbench-reviewed.jpg) · [Linked coronal slice](../target/ui-ux/candidate-checks/native-workbench-source-linked.jpg) · [Reopened rejection](../target/ui-ux/candidate-checks/native-workbench-rejected.jpg)

The package passed ad hoc signature verification, the bundled runtime import test, and the native checks for chart confirmation, P16 including the planted target errors, P30, lumbar numbering, and the byte-matched T2 preview. Hwang and VS-SEG-101 loaded in the packaged native checker. The local Homebrew Rust linker reported three compiler-builtins object files targeting a newer macOS version. The packaged app and both Rust helpers declare macOS 14.0 as their minimum. The compiled UI was exercised on macOS 27.2.1. The hosted package passed signature, case review, and bundled Python runtime checks on macOS 15.8.2. A launch on macOS 14 remains pending. [Package smoke log](../target/ui-ux/candidate-checks/package.log) · [Candidate check runner](../target/ui-ux/support/check-native-candidate.sh) · [Hosted Apple silicon job](https://github.com/bnelabs/LupaFrame/actions/runs/46932527388/job/143646794332)

The packaged workbench and consultation shared an isolated VS-SEG-101 review store. Consultation returned from an offset to the saved source in all three planes. Rejecting the contour in consultation dropped the already-open workbench into the hold within 0.80 seconds on this run. Both viewers removed 3D and the outline and kept their MRI positions. The workbench required no additional activation or action. [Paired native review log](../target/ui-ux/candidate-checks/paired-native-review.log)

A separate build of the same native source with the archived ReMIND-017 and sub-olf01 assets passed the source checker for all four cases. In the registered workbench a simulated approval enabled linked 3D and the modeled resection for each case. **Back to MRI** restored the exact previously selected sagittal slice and the outline-off setting. Rapid UI automation could open the prior case while a new selection was settling. The passing run confirmed the selected case's preview before opening. Verify rapid case changes as part of the desktop workflow gate. [Registered regression log and asset hashes](../target/ui-ux/candidate-checks/registered-native-review.log) · [Native test script](../target/ui-ux/support/check-native-source-review.swift)

Three runs of the same Metal benchmark on the M1 kept both findings at their original coordinates. The candidate measured 3.85–4.60 ms median in interactive mode and 6.96–7.87 ms in detail mode, against 3.57 ms and 6.11 ms in the released baseline run. Peak RSS was about 705 MiB in the candidate and 500 MiB in the baseline. The OS-reported peak memory footprint was about 1.02 GiB in all four runs. This benchmark runs before the library and workbench start. [Candidate run 1](../target/ui-ux/candidate-checks/render-benchmark.log) · [Run 2](../target/ui-ux/candidate-checks/render-benchmark-2.log) · [Run 3](../target/ui-ux/candidate-checks/render-benchmark-3.log)

On the 16 GB M1 MacBook Air running macOS 27.2.1, a developer timing test exercised both signed packages through AppKit accessibility. After one warm-up per build, five trials per build alternated order with a fresh review profile and one app running at a time. The script opened the bundled VS-SEG-101 MRI with 3D held, moved between axial slices 26 and 27 ten times per trial, and verified S −28.59 mm and S −27.09 mm after each change. The timing ends when the accessible MRI and coordinate update. RSS was sampled 300 ms after the last slice change.

| Measure | Released alpha.2 median (range) | Workbench preview median (range) |
| --- | ---: | ---: |
| Launch to enabled Inspect MRI | 601 ms (547–709) | 609 ms (598–783) |
| Choose vestibular schwannoma | 170 ms (159–181) | 167 ms (165–187) |
| Inspect MRI to axial slice 26 | 411 ms (380–433) | 442 ms (424–545) |
| Change an axial slice | 1.53 ms (1.34–6.40) | 1.72 ms (1.35–13.57) |
| Workbench RSS | 289 MiB (285–303) | 294 MiB (292–301) |

The UI test covers the held MRI view and includes accessibility call overhead. [Timing samples](../target/ui-ux/candidate-checks/workbench-timing.ndjson) · [Timing script](../target/ui-ux/support/measure-workbench-timing.swift)

Build with Rust 1.99.1 and the repository's native and scan-runtime scripts. Use `LUPA_TARGET_DIR=target/ui-ux/build`, `LUPA_BUILD_JOBS=2`, `CARGO_BUILD_JOBS=2`, `MACOSX_DEPLOYMENT_TARGET=14.0` and the pinned `scan-python` runtime. The standard `tools/release.py macos` command packages the app locally. The preview is for evaluating the workbench on the M1 Mac. [Mac workbench ZIP](../target/ui-ux/candidate/LupaFrame-workbench-preview-macos-arm64.zip) · [Checksum](../target/ui-ux/candidate/SHA256SUMS.txt)

## Standalone Windows and Linux

The desktop launcher starts a loopback server inside the LupaFrame app process and serves the packaged viewer in its own window. The launcher uses the selected icon and **Find it together.** in the window title. The broader viewer redesign follows the pending design review.

At `747c7f1d8bfb430c65da77de17652d9430623bad`, both Windows ZIPs and both installed Ubuntu architectures passed the desktop smoke test with WebGL 2. The test opened meningioma, switched to VS-SEG-101, checked the source DOI, moved from axial slice 26 to 27, and confirmed that the canvas held MRI data. Axial slice 27 showed RAS 24.2, 16.5, −27.1 mm. The export saved a 7,929,684-byte binary STL with 158,592 triangles. Closing the window stopped the loopback listener. Fedora installation and Arch package content checks passed on both architectures. [Windows x86-64](https://github.com/bnelabs/LupaFrame/actions/runs/46932527388/job/143647091035) · [Windows ARM64](https://github.com/bnelabs/LupaFrame/actions/runs/46932527388/job/143647090981) · [Linux x86-64](https://github.com/bnelabs/LupaFrame/actions/runs/46932527388/job/143647091027) · [Linux ARM64](https://github.com/bnelabs/LupaFrame/actions/runs/46932527388/job/143647091045)

The Windows shutdown test inspects the system listener table. The Linux test checks that the loopback connection is refused. The graphical Linux test uses Ubuntu. Fedora and Arch checks cover packaging and host startup. Desktop checks for keyboard navigation, scaling, fallback without WebGL 2, and printed output to a physical device are separate from this smoke test.

## Preview verification

All 17 locked Rust workspace tests passed locally. The workflow at `747c7f1d8bfb430c65da77de17652d9430623bad` completed with publication disabled. It checked the five platform builds and verified checksums for the full package set and the Arch recipe. GitHub Actions retains the WIP packages and the local checkout retains the signed Mac workbench preview, checksum manifest, and test evidence. [Workflow and packages](https://github.com/bnelabs/LupaFrame/actions/runs/46932527388) · [Hosted checksum manifest](../target/ui-ux/candidate-checks/hosted/SHA256SUMS.txt)

All local test apps were closed. The temporary debug build and both timing-test extracts were deleted after verification. The current build directory, Mac preview, and referenced rehearsal and UX evidence remain in the workspace.

## Checks that follow the implementation

- Run VS-SEG-101 and the bundled meningioma first. Record which of Hwang, ReMIND-017, and sub-olf01 are actually loaded. Exercise two distinct appointments with approved decisions, cancellation of the chart match, rejection, stale approval, and withdrawal with both native viewers open.
- Check **Finding → Scan** in three planes in the MRI workbench and consultation. Keep the same-study T2 available as MRI while the approved T1 finding stays tied to its own source series. Match source series, plane, slice and RAS position.
- Exercise PROTEAS P30 wrong date and shifted contour, PROTEAS P16 swapped or omitted targets, adjacent pituitary anatomy requiring its own alignment and review, and lumbar numbering holds with uncertainty or disagreement.
- Record first-use conditions and the person doing each walkthrough. Clinic rehearsal and patient teach-back depend on actual participants. Use public practice cases for developer testing.
- Preserve the clinical evidence and lumbar rehearsal preview in `target/roadmap-evidence` and `target/roadmap-lumbar-preview`. Keep this task’s temporary files under `target/ui-ux`. Remove superseded files once their replacement and references are verified.

# LupaFrame handover

## Start the next goal

Work in `/Users/barisnacierzeren/Documents/ChatGPT/LupaFrame` on `codex/ui-ux-revamp`. Start one Codex goal for the [competitive roadmap](roadmap.md#competitive-milestones-and-deliverables). Keep the standalone Apple silicon Mac, Windows, and Linux apps as the release focus. Use **Find it together.** and the [LupaFrame icon](../native/assets/lupaframe-icon.svg).

> Make LupaFrame a supportable desktop workflow for surgeon-led consultation. Complete competitive milestone 5 with the same reviewed case and exact source return on each desktop platform. Then qualify one ordinary outside scan with clinic staff under milestones 6 and 9. Use measured staff effort, source verification and patient teach-back to establish whether LupaFrame improves on existing workflows. Update each milestone with deliverables, pass criteria and observed evidence.

LupaFrame trails Surgical Theater in patient-specific planning and clinical deployment. Its first measurable opportunity is a shorter, more reliable outpatient consultation workflow for a reviewed vestibular schwannoma or solitary pretreatment metastasis. The roadmap also benchmarks Brainlab, Medtronic, Materialise, and 3D Slicer. Milestones 7–11 track contour correction, the patient reveal, clinic deployment, comparative evidence, and a focused planning extension.

## Checkout and artifacts

```sh
cd /Users/barisnacierzeren/Documents/ChatGPT/LupaFrame
git status --short --branch
git log -6 --oneline
git diff --stat origin/codex/ui-ux-revamp...HEAD
(cd target/ui-ux/candidate && shasum -a 256 -c SHA256SUMS.txt && cat SOURCE-COMMIT.txt)
```

- The local branch includes the competitive roadmap at `89cc3b5`, the Mac case-switch repair at `7cc21123f721b190793298ce74c0289cd4f70e80` and the embedded standalone workbench at `f2596d0e479350da26ae98aff740f6af74ea5766`. The upstream branch was last checked at `f5853986da2e091a351e1c73c89d372bebd5b87b`. This checkout carries local commits. Inspect the diff before choosing a source ref for hosted builds.
- The only local workbench archive is the [Apple silicon WIP ZIP](../target/ui-ux/candidate/LupaFrame-workbench-preview-macos-arm64.zip) at `7cc21123f721b190793298ce74c0289cd4f70e80`. SHA-256 `3ba1e8242c34e6ff2eb8575a4712147a3857520cccf9afd6840cdec2f9c5c85a`. It contains Hwang and VS-SEG-101. Its signature is ad hoc. The current ZIP ran checks on macOS 27.2.1. Testing this ZIP on macOS 14 and public distribution signing remain open. [Package check](../target/ui-ux/candidate-checks/final-package.log)
- [Hosted run 46932527388](https://github.com/bnelabs/LupaFrame/actions/runs/46932527388) used `747c7f1d8bfb430c65da77de17652d9430623bad` with publication disabled. It exercised the previous app sources on five platforms, including the Windows and Ubuntu standalone windows on x86-64 and ARM64. Use the same workflow for the updated embedded workbench and confirm the artifact retention status.
- Preserve the [clinic evidence](../target/roadmap-evidence), [lumbar rehearsal ZIP](../target/roadmap-lumbar-preview/LupaFrame-macOS.zip), [baseline and design evidence](ui-ux-roadmap.md#released-workflow), and [candidate checks](../target/ui-ux/candidate-checks). Reuse `target/ui-ux/build` for local builds and remove superseded task outputs after verifying the replacement.

## UX closeout

The closeout used the workbench direction already shown in the design preview. The Mac app keeps its native MRI and Metal views, shared chart and contour review, and source-linked finding. The small practice viewer in the Windows and Linux app windows now puts source MRI beside 3D and labels case, MRI date, sequence and contour provenance. The open case is hidden during a switch and recovered if loading fails. Advanced details, the atlas, color cross-section and STL export remain reachable.

| Check | Result and next gate |
| --- | --- |
| Native practice, registered cases and review | The new ZIP passed review, P16 swapped and omitted target checks, P30 wrong date and changed contour, lumbar numbering and byte-matched same-study T2. A separate build with archived ReMIND-017 and sub-olf01 reproduced the original source race before the repair and passed immediate switching plus the exact resection-to-MRI return after it. [Before](../target/ui-ux/candidate-checks/rapid-native-switch-before.log) · [After](../target/ui-ux/candidate-checks/rapid-native-switch-after.log) · [Native fixture runner](../target/ui-ux/support/check-native-candidate.sh) |
| Native secondary views | Existing PACS, DICOM intake, prepared-case intake, consultation, cranial exposure and export are reachable through the original entry points. A full redesign and accessibility pass for those screens is open. The existing consultation and workbench shared review and withdrew 3D after a simulated rejection in the prior workbench build. [Shared review evidence](../target/ui-ux/candidate-checks/paired-native-review.log) |
| Windows and Linux | The installers and listener shutdown passed on the earlier source revision. The updated embedded code passed local asset checks for keyboard operation, exact three-plane source return, case and import error recovery, and MRI and STL with WebGL 2 enabled and disabled. Bring the updated app through WebView2 and WebKitGTK package checks. Shared clinic chart matching, reviewer decisions and outside-scan intake still need a cross-platform workflow. [Installed platform evidence](ui-ux-roadmap.md#standalone-windows-and-linux) · [Embedded verification log](../target/ui-ux/candidate-checks/embedded-workbench.log) |
| Clinical acceptance | Developer walkthroughs used public practice cases and simulated approvals. Independent clinician review, staff intake on a clinic-authorized outside referral, patient teach-back, and site sign-off are open. [Clinic evidence and thresholds](roadmap.md#clinic-rehearsal-and-pilot-measures) |

## First implementation slice

1. Build the current standalone matrix with `publish=false` after choosing the authorized source ref. Confirm Windows and Ubuntu launch, source MRI without WebGL 2, exact three-plane return, keyboard focus, text scaling, STL and closure. All 17 locked Rust tests and the native fixture runner passed at closeout. Re-run the relevant checks when making changes. Record versions and commit hashes for every result. [Release scripts and workflow](releases.md) · [Desktop smoke test](../crates/desktop/src/smoke.js)
2. Use VS-SEG-101 and the two similar approved practice appointments to implement the first cross-platform **Open case → Match → Review → Finding → Scan** path. Reuse the case parser and source geometry in `crates/case` and the review behavior exercised by the native fixtures. Show case ID, date, series, contour revision, reviewed side and reviewer. Pass wrong appointment, revision, rejection and recovery on both desktop engines. [Native review](../native/ContourReview.mm) · [Shared case model](../crates/case/src/lib.rs) · [Verification criteria](ui-ux-roadmap.md#checks-that-follow-the-implementation)
3. Turn the Mac outside-scan preflight into a short, versioned clinic runbook. Use the existing VS-SEG-101 T1/T2 technical evidence and leave an evidence row for the clinic's independent outside-scan preparation and clinician review. Confirm owner, supported inputs, intended use, deployment, data handling, fallback and pause authority with the clinic before counting pilot visits. [Technical preflight](roadmap.md#outside-scan-technical-preflight) · [Clinic scorecard](../target/roadmap-evidence/LupaFrame-clinic-scorecard.xlsx)

Local Mac rebuild uses Rust 1.99.1, the pinned scan Python runtime, and two build jobs. From the checkout, use the native build guide and `python3 tools/release.py macos target/ui-ux/build/native/LupaFrame.app <scratch-output> 5`. The package script verifies architecture, signature, case review and runtime imports. Extract the archive and pass the absolute app path to `sh target/ui-ux/support/check-native-candidate.sh` for the planted-fixture checks. [Build guide](prototype-guide.md)

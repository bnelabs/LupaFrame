# LupaFrame clinical consultation roadmap

LupaFrame's first product is a surgeon-led consultation for adults with a single, clinician-confirmed convexity meningioma and a reviewed tumor contour. The surgeon opens an approved case, shows the finding in 3D, jumps to the corresponding source MRI slice, and explains the next step. The [linked MRI and 3D viewer](../README.md#open-a-local-case) is the starting point.

## Clinical review

Three simulated review rounds used private-practice neurosurgery and skull-base imaging perspectives. The practice reviewer identified case preparation as the main adoption risk. The imaging reviewer prioritized patient and series identity, laterality, and alignment between the contour and source MRI. The rounds narrowed the pilot to one clinic and made independent use, per-case clinician review, and written clinic approval prerequisites for patient use. Both reviewers asked to compare the same viewer with and without the cinematic reveal.

## Milestones

The weeks below are planning targets from clinic kickoff. Live visits depend on site approval and case accrual.

| Window | Milestone | Pass criteria |
| --- | --- | --- |
| Weeks 1–2 | Prove the intake path | Audit ten recent consecutive candidate referrals with clinic approval. Count eligible cases, reviewed contours, and cases ready by appointment time, including those that stall. Observe clinic staff prepare a representative outside scan at their workstation without founder help. Name the prep owner, clinician reviewer, and buyer. Treat 70% appointment readiness among eligible cases as a provisional target for scaling. |
| Weeks 3–5 | Prove the 3D finding and source MRI agree | Check roughly ten approved retrospective cases across all three MRI planes and 3D. Test wrong patient, series, laterality, and contour inputs. Block detectable mismatches. Have a clinician review the actual MRI overlay and record the source series and contour version they approved. Include a plausible wrong contour with valid metadata in rehearsal. [DICOM Segmentation IOD](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_A.51.html) |
| Weeks 6–7 | Prove independent use | Each of two surgeons rehearses five times on the clinic workstation. From LF's home screen, match an approved case to the appointment, show the finding in 3D, and open the matching source slice. Target four of five attempts within 60 seconds per surgeon, zero critical errors, and successful recovery from a planted failure. Measure preparation separately. [Human-factors guidance](https://www.fda.gov/regulatory-information/search-fda-guidance-documents/applying-human-factors-and-usability-engineering-medical-devices) |
| Weeks 8–12 target | Run a one-clinic pilot | The clinic lead signs off on the build, eligibility, per-case review, data handling, fallback, and who can pause use. Aim for 10–15 approved visits as cases accrue. Log prep time and the disposition of every eligible case. Ask patients to explain the finding's location and the next step in their own words and compare with the clinic's usual explanation. Count repeat use when each surgeon selects LF for two later eligible visits with new cases, including one without founder prompting. [Teach-back method](https://www.ahrq.gov/health-literacy/improve/precautions/tool5.html) |
| Months 4–6 | Earn paid continuation | Require one case prepared and approved entirely by the clinic and a signed continuation that covers actual prep and support. Improve contour intake if clinicians want to use LF and cases arrive unready. Revisit what LF adds to the consultation if clinicians skip ready cases. Repeat the workflow at a second practice before widening the indication. |

## Cinematic reveal

Approve stills of the realistic translucent portrait, the transition, and the finding at its MRI location. Test an optional, pausable reveal of up to 20 seconds with the same viewer and comparable cases. Include it in the consultation if viewers orient themselves better, correctly identify the anatomy that came from the patient's scan, and can return directly to that scan with the surgeon.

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

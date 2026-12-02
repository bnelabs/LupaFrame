# Outside MRI intake rehearsal

Revision 1 · 2 December 2026

The first field milestone is one ordinary outside referral prepared by clinic staff, reviewed by a clinician, and reopened at the correct MRI slice without founder assistance. The public VS-SEG-101 case provides the technical rehearsal. The clinic lead records approval for the build, workstation, intended use, data handling, and people taking part before the clinic uses an actual referral. [Pilot criteria](roadmap.md#clinic-rehearsal-and-pilot-measures)

## Supported inputs

| Input | Entry point | Check before continuing |
| --- | --- | --- |
| Clinic-authorized PACS or DICOMweb | In the Mac app, choose **Open from PACS**. Search by accession or Study Instance UID. Choose **Open MRI** for source review or **Prepare 3D case** when the study includes matching SEG. | Match the patient and issuer, study date, accession, and Study Instance UID to the order. Resolve an ambiguous accession by Study Instance UID. Record the selected Series Instance UID. Clinic endpoint testing is pending. |
| Local DICOM folder or ZIP | In the Mac app, choose **Open local scan → Open DICOM MRI** for MRI only or **Prepare DICOM scan** to include a contour. | Select one classic single-frame MRI series. Use `.dcm` or Siemens `.ima` files in ZIPs. Check the study, series and usable geometry against the source. |
| Binary DICOM SEG | In the Mac preparation view, select the MRI, finding segment, and aligned brain segment. The two segments can come from one SEG. | Verify the study, Frame of Reference, and referenced instances where present. Check the exact segment identifier and overlay against the source pixels in all three planes. [DICOM Segmentation IOD](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_A.51.html) |
| RT Structure Set | In the Mac **Prepare DICOM scan** flow, choose the matching RTSTRUCT, the intended ROI, and an aligned NIfTI brain mask. | Match the RTSTRUCT to the selected MRI series and its referenced images. Verify the rasterized ROI on the source pixels. A same-study T2 may be opened for MRI review when the contour belongs to T1. |
| Prepared `.lfcase` | Choose **Open local scan → Open prepared case** on Mac. In the standalone Windows and Linux review workbench, choose **Clinician details** and open the prepared file. | The Windows and Linux workflow takes a single finding and requires a clinic case ID, ISO MRI date, and source series ID in the package. Match those fields against the chart. Record the contour and prepared revision. Open multi-target and lumbar numbering cases on Mac. |

[Preparation and reference fields](prototype-guide.md#open-a-local-case)

## Independent rehearsal

1. The clinic lead records the build and workstation, intended indication, prep owner, clinician reviewer, and pause authority. The prep owner starts from the referral as received and logs active minutes through saving the inspected case. Record the point at which preparation stopped for an ineligible case.
2. Open the source from the clinic-authorized endpoint. Run a separate local DICOM fallback from the approved export. Verify that both paths select the same requested study and series before using the associated contour. Record the input path used for the measured referral.
3. Save a provenance entry with clinic case ID and verified source identity, MRI date, study and series identifiers, referenced instances or frames when available, acquisition or reformat, any registration transform or resampling, contour and target identifier, and the image and contour revisions. Keep the provenance and identifiers in the clinic's approved local records.
4. Match the appointment and have the clinician inspect the chosen outline in axial, coronal and sagittal views. Record the reviewed location, reviewer, time, and approval or rejection against the prepared revision. Use the matched source MRI if the contour is unavailable or rejected.
5. Reopen from the app home screen, match the appointment again, and use **Finding → Scan** in each plane. Record the displayed source series, slice index and RAS coordinate. Check the recorded location against the reviewer’s source. Record any prompting or correction and whether the open succeeded independently.
6. Exercise the wrong patient or appointment, wrong series, ambiguous identity, and changed source or contour with practice files. Verify each hold and recovery. Use the clinic's ordinary verification workflow when the identity is unresolved. Use the pilot pause rule for a wrong patient or side, a material alignment error, or a consequential misunderstanding. [Pilot pause rule](roadmap.md#pilot-pause-rule)

## Rehearsal record

| Check | Evidence or field to complete |
| --- | --- |
| Public technical control | VS-SEG-101 T2 MRI only. Contrast T1 with AN ROI 1 retained 802 contour voxels. **Finding → Scan** returned to axial 37/120, coronal 237/512 and sagittal 312/512. The T1 contour paired with T2 was refused. [Mac technical preflight](roadmap.md#outside-scan-technical-preflight) |
| Clinic-authorized endpoint and local export | Pending. Record endpoint authorization, pass or hold for each path, and the matched study and series. |
| Independent outside referral | Pending. Record the build, eligibility, prep owner, measured active minutes, clinician decision, and exact source returned for the independent open. |
| Referral audit and clinic sign-off | Pending. Use the clinic scorecard for ten consecutive candidate referrals, timed surgical rehearsal, and the sign-off fields. [Clinic scorecard](roadmap.md#clinic-scorecard) |

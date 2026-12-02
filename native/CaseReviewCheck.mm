#include "ContourReview.h"

#include <cstdio>
#include <stdexcept>

namespace {
void require(bool result, const char* reason) {
    if (!result) throw std::runtime_error(reason);
}

struct ReviewWorkspace {
    NSURL* directory = [NSURL fileURLWithPath:[NSTemporaryDirectory()
        stringByAppendingPathComponent:[@"lupaframe-review-" stringByAppendingString:NSUUID.UUID.UUIDString]]
        isDirectory:YES];

    ~ReviewWorkspace() { [NSFileManager.defaultManager removeItemAtURL:directory error:nullptr]; }
};

void visitAllPlanes(LFContourReview* review) {
    for (const auto plane : {Plane::Axial, Plane::Coronal, Plane::Sagittal}) [review inspectPlane:plane];
}

void checkFinding(const char* name, const CaseData& scan) {
    require(scan.checkAlignment(), "The rendered finding did not align in all three planes.");
    const auto& grid = scan.volume();
    const auto* voxel = grid.finding_voxel;
    const auto intensity = grid.signal[voxel[0] + grid.dimensions[0] * (voxel[1] + size_t(grid.dimensions[1]) * voxel[2])];
    std::printf("%s", name);
    for (const auto plane : {Plane::Axial, Plane::Coronal, Plane::Sagittal}) {
        const auto slice = scan.findingSlice(plane);
        const auto image = scan.scanImage(plane, slice, false);
        const auto pixel = 4 * (size_t(image.finding_pixel[1]) * image.dimensions[0] + image.finding_pixel[0]);
        const bool exact = pixel + 3 < image.rgba.len && image.rgba.data[pixel] == intensity &&
            image.rgba.data[pixel + 1] == intensity && image.rgba.data[pixel + 2] == intensity;
        lf_bytes_drop(image.rgba);
        require(exact, "The MRI inspector did not land on the source finding voxel.");
        std::printf(" %u/%u", slice + 1, scan.sliceCount(plane));
    }
    std::printf("\n");
}

void checkTargetReviews(const std::filesystem::path& path) {
    ReviewWorkspace scratch;
    CaseData scan(path);
    require(scan.targetCount() >= 2, "Provide a prepared case with at least two targets.");
    const auto firstID = text(scan.targetID(0));
    const auto secondID = text(scan.targetID(1));
    require(firstID != secondID, "Target IDs are not distinct.");
    const auto firstPosition = scan.findingPosition();
    checkFinding(firstID.c_str(), scan);
    auto* first = [[LFContourReview alloc] initWithScan:scan example:NO directory:scratch.directory];
    NSString* clinicID = [NSString stringWithUTF8String:text(scan.notes().clinicCaseId).c_str()];
    NSString* date = scan.notes().mriDate.len
        ? [NSString stringWithUTF8String:text(scan.notes().mriDate).c_str()] : @"2026-01-07";
    require([first matchCaseID:clinicID date:date sourceID:nil] && !first.canPresent,
            "The first target must be matched and then reviewed.");
    visitAllPlanes(first);
    require([first recordApproval:YES reviewer:@"Rehearsal reviewer A" location:@"Right"] && first.canPresent,
            "Approval did not enable presentation of the first target.");

    require(scan.selectTarget(1) && scan.findingPosition() != firstPosition, "The second target did not change the bookmark.");
    checkFinding(secondID.c_str(), scan);
    auto* second = [first reviewForSelectedTarget:scan];
    require(second.matchesAppointment && !second.canPresent, "The second target inherited approval from the first.");
    require([second recordApproval:NO reviewer:@"Rehearsal reviewer B" location:nil] && second.rejected && !second.canPresent,
            "The second target could not be held by its own reviewer.");
    require(scan.selectTarget(0), "The first target could not be restored.");
    auto* restored = [second reviewForSelectedTarget:scan];
    require(restored.canPresent && !restored.rejected && scan.findingPosition() == firstPosition,
            "The second target's rejection changed the first decision or bookmark.");

    CaseData reopened(path);
    require(reopened.selectTarget(1), "The second target could not reopen.");
    auto* rejected = [[LFContourReview alloc] initWithScan:reopened example:NO directory:scratch.directory];
    require(!rejected.matchesAppointment && !rejected.canPresent, "Reopen reused a previous appointment.");
    require([rejected matchCaseID:clinicID date:date sourceID:nil] && rejected.rejected && !rejected.canPresent,
            "The second target's rejection did not persist across reopen.");
    visitAllPlanes(rejected);
    require([rejected recordApproval:YES reviewer:@"Rehearsal reviewer B" location:@"Left"] && rejected.canPresent,
            "A new review could not recover the second target.");
    std::puts("Independent target approvals, selection, rejection, reopen and recovery passed.");
}
}

int checkDatedCaseReviews(const std::filesystem::path& baseline, const std::filesystem::path& later,
                          const std::filesystem::path& wrongContour) {
    const CaseData scan(baseline), followup(later), shifted(wrongContour);
    const auto source = scan.notes();
    const auto repeat = followup.notes();
    const auto wrong = shifted.notes();
    auto same = [](LfText first, LfText second) { return text(first) == text(second); };
    require(source.clinicCaseId.len && same(source.clinicCaseId, repeat.clinicCaseId)
            && same(source.clinicCaseId, wrong.clinicCaseId), "The rehearsal inputs must share one chart ID.");
    require(source.mriDate.len == 10 && repeat.mriDate.len == 10 && text(repeat.mriDate) > text(source.mriDate)
            && same(source.mriDate, wrong.mriDate), "Use an independently dated follow-up and a contour change on baseline.");
    require(source.seriesUid.len && repeat.seriesUid.len && !same(source.seriesUid, repeat.seriesUid)
            && same(source.seriesUid, wrong.seriesUid) && same(source.findingLabel, wrong.findingLabel),
            "The follow-up must be a different series. The wrong contour must use the same date, series, and label.");
    require(source.sourceMriHash.len == 64 && repeat.sourceMriHash.len == 64
            && !same(source.sourceMriHash, repeat.sourceMriHash) && same(source.sourceMriHash, wrong.sourceMriHash)
            && !same(source.sourceContourHash, wrong.sourceContourHash) && scan.findingPosition() != shifted.findingPosition(),
            "The MRI must change for follow-up and the contour must move for the baseline rejection.");
    checkFinding("Pretreatment contrast MRI", scan);
    checkFinding("Follow-up contrast MRI", followup);
    checkFinding("Altered contour on baseline MRI", shifted);

    ReviewWorkspace scratch;
    auto open = [&](const CaseData& data) {
        return [[LFContourReview alloc] initWithScan:data example:NO directory:scratch.directory];
    };
    auto label = [](LfText value) { return [NSString stringWithUTF8String:text(value).c_str()]; };
    NSString* identity = label(source.clinicCaseId);
    NSString* date = label(source.mriDate);
    NSString* laterDate = label(repeat.mriDate);
    auto* original = open(scan);
    require(!original.canPresent && [original matchCaseID:identity date:date sourceID:nil] && !original.canPresent,
            "The baseline must require a fresh chart match and contour review.");
    visitAllPlanes(original);
    require([original recordApproval:YES reviewer:@"Rehearsal only" location:@"Right"] && original.canPresent,
            "The technical baseline review could not be saved.");

    auto* laterReview = open(followup);
    require(![laterReview matchCaseID:identity date:date sourceID:nil] && !laterReview.canPresent,
            "A later MRI was accepted for the baseline appointment.");
    require([laterReview matchCaseID:identity date:laterDate sourceID:nil] && !laterReview.canPresent,
            "The follow-up reused the baseline approval.");
    auto* wrongReview = open(shifted);
    require([wrongReview matchCaseID:identity date:date sourceID:nil] && !wrongReview.canPresent,
            "The altered contour reused the baseline approval.");
    require([wrongReview recordApproval:NO reviewer:@"Rehearsal only" location:nil] && wrongReview.rejected,
            "The altered contour could not be rejected.");

    auto* wrongReopened = open(shifted);
    require([wrongReopened matchCaseID:identity date:date sourceID:nil] && wrongReopened.rejected
            && !wrongReopened.canPresent, "Reopen lost the rejection or showed the altered contour in 3D.");
    auto* recovered = open(scan);
    require(!recovered.canPresent && [recovered matchCaseID:identity date:date sourceID:nil] && recovered.canPresent,
            "Reopening the verified source after the failures did not restore its own approval.");
    std::puts("Wrong-date hold, new series review, same-series contour rejection, and baseline recovery passed.");
    return 0;
}

int checkLumbarReviews(const std::filesystem::path& ambiguous, const std::filesystem::path& numbered,
                       const std::filesystem::path& changed) {
    ReviewWorkspace scratch;
    auto open = [&](const CaseData& scan) {
        require(scan.requiresLumbarNumbering(), "The lumbar case did not require numbering.");
        return [[LFContourReview alloc] initWithScan:scan example:NO directory:scratch.directory];
    };
    auto match = [](LFContourReview* review, const CaseData& scan) {
        NSString* idFromChart = [NSString stringWithUTF8String:text(scan.notes().clinicCaseId).c_str()];
        NSString* date = scan.notes().mriDate.len
            ? [NSString stringWithUTF8String:text(scan.notes().mriDate).c_str()] : @"2026-01-07";
        return [review matchCaseID:idFromChart date:date sourceID:nil];
    };
    const auto approve = [](LFContourReview* review) {
        visitAllPlanes(review);
        return [review recordApproval:YES reviewer:@"Rehearsal contour reviewer" location:@"Midline"];
    };
    const CaseData unknown(ambiguous);
    checkFinding("Ambiguous lumbar fixture", unknown);
    auto* held = open(unknown);
    require(!held.matchesAppointment && !held.canPresent, "Lumbar preview opened without chart confirmation.");
    require(match(held, unknown) && approve(held) && !held.canPresent, "A contour alone lifted the lumbar hold.");
    require(![held recordNumbering:@"L4–L5" reader:@"Reader A" sagittalIndex:-1],
            "A named level was accepted without a numbering source.");
    require([held recordNumbering:@"Uncertain" reader:@"Reader A" sagittalIndex:-1]
            && [held recordNumbering:@"Uncertain" reader:@"Reader B" sagittalIndex:-1] && !held.canPresent,
            "Uncertain numbering lifted the lumbar hold.");
    auto* reopenedHeld = open(unknown);
    require(match(reopenedHeld, unknown) && !reopenedHeld.canPresent, "Reopening the ambiguous scan lifted the hold.");
    std::puts("No reference: chart match preserved MRI access and held 3D across reopen.");

    const CaseData supported(numbered);
    checkFinding("Numbered lumbar fixture", supported);
    require(supported.numberingSource().seriesUid.len, "The numbering reference has no series identity.");
    auto* reference = supported.cloneNumberingImage();
    require(reference, "The numbering MRI was not returned.");
    const auto geometry = lf_mri_preview_geometry(reference);
    const auto image = lf_mri_preview_slice(reference, static_cast<unsigned>(Plane::Sagittal), 0);
    require(image.rgba.data && image.dimensions[0] == geometry.dimensions[1]
            && image.dimensions[1] == geometry.dimensions[2], "The sagittal numbering image is unavailable.");
    lf_bytes_drop(image.rgba);
    lf_mri_preview_drop(reference);
    auto* first = open(supported);
    auto* second = open(supported);
    require(![first matchCaseID:@"Wrong chart" date:@"2026-01-07" sourceID:nil] && !first.canPresent,
            "The wrong chart opened the lumbar presentation.");
    require(match(first, supported) && match(second, supported), "The verified rehearsal chart could not be matched.");
    require(![first recordNumbering:@"L4–L5" reader:@"Reader A" sagittalIndex:geometry.dimensions[0]],
            "An out-of-range source slice was accepted.");
    require([first recordNumbering:@"L4–L5" reader:@"Reader A" sagittalIndex:0] && !first.canPresent,
            "One reader lifted the hold.");
    require([second recordNumbering:@"L4–L5" reader:@" READER  a " sagittalIndex:1] && !second.canPresent
            && [second.status hasPrefix:@"1 of 2"], "The same clinical reader counted twice.");
    require([first recordNumbering:@"L3–L4" reader:@"Reader B" sagittalIndex:1] && !first.canPresent
            && [first.status hasPrefix:@"Readers disagree"], "Different levels lifted the hold.");
    require([second recordNumbering:@"L4–L5" reader:@"Reader B" sagittalIndex:1] && !second.canPresent
            && [second.numberingLevel isEqual:@"L4–L5"], "Reader agreement bypassed contour review.");
    require(approve(second) && second.canPresent, "Contiguous source review and agreement did not enable 3D.");
    require([first refresh] && first.canPresent, "An open second viewer did not load the same reviewed level.");
    auto* reopened = open(supported);
    require(!reopened.canPresent && match(reopened, supported) && reopened.canPresent,
            "Reopen did not require a fresh match with the saved reviews.");
    require([first recordNumbering:@"Uncertain" reader:@"Reader A" sagittalIndex:1] && !first.canPresent,
            "An uncertain revision left 3D enabled.");
    require([reopened refresh] && !reopened.canPresent, "A second viewer kept 3D after an uncertain revision.");
    auto* rechecked = open(supported);
    require(match(rechecked, supported) && !rechecked.canPresent && [rechecked.status hasPrefix:@"Numbering uncertain"],
            "Reopen used the superseded level agreement.");
    require([first recordNumbering:@"L4–L5" reader:@"Reader A" sagittalIndex:0] && first.canPresent,
            "Two matching repeat readings could not restore the approved view.");
    require([first recordApproval:NO reviewer:@"Rehearsal contour reviewer" location:nil] && !first.canPresent,
            "Reader agreement bypassed a rejected contour.");
    require(approve(first) && first.canPresent, "Repeat contour review failed after rejection.");
    auto* revised = open(CaseData(changed));
    require(match(revised, supported) && !revised.canPresent && [revised.status hasPrefix:@"0 of 2"],
            "A changed numbering source reused a recorded level.");
    std::puts("Alternate chart, duplicate reader, disagreement, uncertainty, rejection, agreement, reopen and changed source passed.");
    return 0;
}

int checkCaseReviews(const std::filesystem::path& assets, const std::filesystem::path& targetCase) {
    if (!targetCase.empty()) checkTargetReviews(targetCase);
    checkFinding("Hwang axial/coronal/sagittal", CaseData(assets / "case"));
    checkFinding("VS-SEG-101 axial/coronal/sagittal", CaseData(assets / "case" / "schwannoma"));
    for (const auto id : {"remind-017", "sub-olf01"}) {
        const auto path = assets / "reference-cases" / id / "case.lfcase";
        if (std::filesystem::exists(path)) checkFinding(id, CaseData(path));
        else std::printf("%s skipped (build with the registered cases)\n", id);
    }

    const CaseData schwannoma(assets / "case" / "schwannoma");
    const CaseData meningioma(assets / "case");
    ReviewWorkspace scratch;
    auto open = [&](const CaseData& scan, BOOL example = NO) {
        return [[LFContourReview alloc] initWithScan:scan example:example directory:scratch.directory];
    };
    NSString* chartDate = @"1996-12-26";
    NSString* source = @"VS-SEG-101";
    NSString* reviewer = @"Rehearsal reviewer";
    auto* selected = open(schwannoma);
    require(!selected.matchesAppointment && !selected.canPresent, "A new case opened without a chart match.");
    require(![selected matchCaseID:@"Appointment-B" date:chartDate sourceID:@"Other ID"], "Wrong source ID matched.");
    require(![selected matchCaseID:@"Appointment-A" date:@"1997-01-02" sourceID:source], "Wrong MRI date matched.");
    require([selected matchCaseID:@"Appointment-A" date:chartDate sourceID:source], "The correct case did not match.");
    require(!selected.canPresent, "An unreviewed contour opened in 3D.");
    [selected inspectPlane:Plane::Axial];
    require(![selected recordApproval:YES reviewer:reviewer location:@"Right"], "One plane allowed approval.");
    visitAllPlanes(selected);
    require([selected recordApproval:YES reviewer:reviewer location:@"Right"] && selected.canPresent,
        "The matched and reviewed case did not open.");

    auto* other = open(meningioma);
    NSString* otherSource = [NSString stringWithUTF8String:text(meningioma.notes().caseLabel).c_str()];
    require([other matchCaseID:@"Appointment-B" date:chartDate sourceID:otherSource], "The second case did not match.");
    visitAllPlanes(other);
    require([other recordApproval:YES reviewer:reviewer location:@"Left"], "The second review did not save.");
    require(![other matchCaseID:@"Appointment-A" date:chartDate sourceID:nil] && !other.canPresent,
        "An approved case opened for a different appointment.");
    require([other matchCaseID:@"Appointment-B" date:chartDate sourceID:nil] && other.canPresent,
        "The other appointment did not recover.");

    auto* reopened = open(schwannoma);
    require(!reopened.canPresent, "A saved approval skipped appointment confirmation.");
    require([reopened matchCaseID:@"Appointment-A" date:chartDate sourceID:nil] && reopened.canPresent,
        "The saved approval did not reopen at the correct appointment.");
    require(!open(schwannoma, YES).canPresent, "The clinical review leaked into the published example.");

    // These variants differ only in the recorded source bytes, even if quantization
    // would leave the display volume or selected label unchanged.
    const auto demo = assets / "case" / "schwannoma";
    const auto revised = std::filesystem::path(scratch.directory.fileSystemRepresentation) / "revised";
    std::filesystem::create_directory(revised);
    for (const auto file : {"volume.gz", "brain.gz", "finding.gz"})
        std::filesystem::create_symlink(demo / file, revised / file);
    for (NSString* field in @[@"source_mri_sha256", @"source_contour_sha256"]) {
        NSData* original = [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:(demo / "demo.json").c_str()]];
        NSMutableDictionary* metadata = [NSJSONSerialization JSONObjectWithData:original
            options:NSJSONReadingMutableContainers error:nullptr];
        metadata[@"provenance"][field] = @"changed-source-digest";
        NSData* updated = [NSJSONSerialization dataWithJSONObject:metadata options:0 error:nullptr];
        require([updated writeToFile:[NSString stringWithUTF8String:(revised / "demo.json").c_str()] atomically:YES],
            "Could not write the revised fixture.");
        const CaseData changed(revised);
        auto* pending = open(changed);
        require([pending matchCaseID:@"Appointment-A" date:chartDate sourceID:source] && !pending.canPresent,
            "A changed source inherited approval.");
    }
    require([selected recordApproval:NO reviewer:reviewer location:nil], "The rejection could not be saved.");
    require([reopened refresh] && reopened.rejected && !reopened.canPresent, "An open viewer kept a rejected approval.");
    auto* rejected = open(schwannoma);
    require([rejected matchCaseID:@"Appointment-A" date:chartDate sourceID:nil] && rejected.rejected && !rejected.canPresent,
        "A rejected contour reopened in 3D.");
    std::puts("Case confirmation, two approved appointments, three-plane review, reopen, revised sources and rejection passed.");
    return 0;
}

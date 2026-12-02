#import "ContourReview.h"
#import <CommonCrypto/CommonDigest.h>

#include <array>
#include <fcntl.h>
#include <sys/file.h>
#include <unistd.h>

namespace {
NSURL* reviewDirectory() {
    NSURL* support = [NSFileManager.defaultManager URLsForDirectory:NSApplicationSupportDirectory
                                                           inDomains:NSUserDomainMask].firstObject;
    NSString* application = NSBundle.mainBundle.bundleIdentifier ?: @"org.lupaframe.consult";
    return [[support URLByAppendingPathComponent:application isDirectory:YES]
                     URLByAppendingPathComponent:@"Contour Reviews" isDirectory:YES];
}

NSURL* reviewFile(NSURL* directory, NSString* fingerprint) {
    return [[directory URLByAppendingPathComponent:fingerprint] URLByAppendingPathExtension:@"json"];
}

NSString* reviewText(LfText value) {
    return [[NSString alloc] initWithBytes:value.data length:value.len encoding:NSUTF8StringEncoding] ?: @"";
}
}

void populateTargetPicker(NSPopUpButton* picker, const CaseData& scan) {
    [picker removeAllItems];
    const auto count = scan.targetCount();
    picker.hidden = count < 2;
    if (picker.hidden) return;
    for (unsigned index = 0; index < count; ++index)
        [picker addItemWithTitle:reviewText(scan.targetID(index))];
    [picker selectItemAtIndex:scan.selectedTarget()];
    picker.accessibilityLabel = @"Finding target";
}

NSImage* caseMRIImage(LfScanImage data) {
    const auto [width, height] = data.dimensions;
    if (!width || !height || !data.rgba.data) return nil;
    auto* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nullptr pixelsWide:width
        pixelsHigh:height bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
        colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:width * 4 bitsPerPixel:32];
    if (!bitmap) return nil;
    memcpy(bitmap.bitmapData, data.rgba.data, data.rgba.len);
    auto* image = [[NSImage alloc] initWithSize:NSMakeSize(width * data.spacing_mm[0], height * data.spacing_mm[1])];
    [image addRepresentation:bitmap];
    return image;
}

static NSString* contourReviewFingerprint(const CaseData& scan, BOOL example) {
    // Bind the decision to the loaded data, which stays consistent if the file changes on disk.
    const char version[] = "LupaFrame contour review 2";
    auto* components = [NSMutableData dataWithBytes:version length:sizeof(version)];
    auto add = [components](const void* bytes, size_t size) {
        std::array<unsigned char, CC_SHA256_DIGEST_LENGTH> digest;
        CC_SHA256(bytes, static_cast<CC_LONG>(size), digest.data());
        [components appendBytes:digest.data() length:digest.size()];
    };
    add(&example, sizeof(example));
    const auto& volume = scan.volume();
    const auto count = size_t(volume.dimensions[0]) * volume.dimensions[1] * volume.dimensions[2];
    add(volume.dimensions, sizeof(volume.dimensions));
    add(volume.spacing_mm, sizeof(volume.spacing_mm));
    add(volume.ras_origin_mm, sizeof(volume.ras_origin_mm));
    add(volume.finding_voxel, sizeof(volume.finding_voxel));
    add(&volume.finding_volume_ml, sizeof(volume.finding_volume_ml));
    add(volume.signal, count);
    add(volume.brain, count);
    add(volume.finding, count);
    for (bool finding : {false, true}) {
        const auto mesh = scan.mesh(finding);
        add(mesh.positions, mesh.vertex_count * sizeof(*mesh.positions));
        add(mesh.indices, mesh.index_count * sizeof(*mesh.indices));
    }
    const auto notes = scan.notes();
    for (const auto field : {notes.overview, notes.collection, notes.licence, notes.sourceUrl,
                             notes.sequence, notes.segmentation, notes.preparation, notes.caseLabel,
                             notes.clinicCaseId, notes.mriDate, notes.seriesUid, notes.findingLabel,
                             notes.sourceMriHash, notes.sourceContourHash}) {
        add(field.data, field.len);
    }
    if (const auto roster = scan.targetRoster(); roster.len) {
        const auto target = scan.targetID(scan.selectedTarget());
        add(roster.data, roster.len);
        add(target.data, target.len);
    }
    if (scan.requiresLumbarNumbering()) {
        const char lumbar[] = "Lumbar numbering required";
        const auto reference = scan.numberingSource().fingerprint;
        add(lumbar, sizeof(lumbar));
        add(reference.data, reference.len);
    }
    std::array<unsigned char, CC_SHA256_DIGEST_LENGTH> digest;
    CC_SHA256(components.bytes, static_cast<CC_LONG>(components.length), digest.data());
    constexpr auto alphabet = "0123456789abcdef";
    char hex[2 * CC_SHA256_DIGEST_LENGTH + 1]{};
    for (size_t i = 0; i < digest.size(); ++i) {
        hex[2 * i] = alphabet[digest[i] >> 4];
        hex[2 * i + 1] = alphabet[digest[i] & 15];
    }
    return [NSString stringWithUTF8String:hex];
}

namespace {
NSString* trimmed(NSString* value) {
    return [value stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet] ?: @"";
}

NSString* nonempty(id value) {
    return [value isKindOfClass:NSString.class] ? trimmed(value) : @"";
}

bool validDate(NSString* value) {
    auto* format = [NSDateFormatter new];
    format.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
    format.calendar = [[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian];
    format.timeZone = [NSTimeZone timeZoneForSecondsFromGMT:0];
    format.dateFormat = @"yyyy-MM-dd";
    NSDate* date = [format dateFromString:value];
    return date && [[format stringFromDate:date] isEqualToString:value];
}

NSArray<NSString*>* reviewedLocations(BOOL lumbar) {
    return lumbar ? @[@"Left", @"Right", @"Midline", @"Bilateral"] : @[@"Left", @"Right", @"Midline"];
}

NSString* const uncertainLevel = @"Uncertain";

NSArray<NSString*>* lumbarLevels() {
    return @[uncertainLevel, @"T12–L1", @"L1–L2", @"L2–L3", @"L3–L4", @"L4–L5",
             @"L4–S1", @"L5–L6", @"L5–S1", @"L6–S1"];
}

NSString* readerKey(NSString* value) {
    NSString* input = [trimmed(value) precomposedStringWithCompatibilityMapping];
    auto* parts = [input componentsSeparatedByCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    auto* words = [parts filteredArrayUsingPredicate:[NSPredicate predicateWithFormat:@"length > 0"]];
    return [[words componentsJoinedByString:@" "] lowercaseStringWithLocale:[NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"]];
}

NSMutableSet<NSString*>* inMemoryRejections() {
    static NSMutableSet<NSString*>* entries = [NSMutableSet new];
    return entries;
}

NSMutableSet<NSString*>* unsavedNumberingReviews() {
    static NSMutableSet<NSString*>* entries = [NSMutableSet new];
    return entries;
}

class NumberingFileLock {
public:
    explicit NumberingFileLock(NSURL* file) {
        descriptor_ = open(file.fileSystemRepresentation, O_CREAT | O_RDWR | O_CLOEXEC | O_NOFOLLOW, 0600);
        if (descriptor_ != -1 && flock(descriptor_, LOCK_EX) != 0) {
            close(descriptor_);
            descriptor_ = -1;
        }
    }
    ~NumberingFileLock() { if (descriptor_ != -1) close(descriptor_); }
    explicit operator bool() const { return descriptor_ != -1; }
    NumberingFileLock(const NumberingFileLock&) = delete;
    NumberingFileLock& operator=(const NumberingFileLock&) = delete;
private:
    int descriptor_;
};

struct DropMRI {
    void operator()(LfMriPreview* image) const { lf_mri_preview_drop(image); }
};

void addField(NSView* form, NSString* label, NSControl* field, NSInteger row) {
    const CGFloat y = NSHeight(form.bounds) - (row + 1) * 32;
    NSTextField* title = [NSTextField labelWithString:label];
    title.frame = NSMakeRect(0, y + 4, 210, 19);
    field.frame = NSMakeRect(217, y, 218, 25);
    [field setAccessibilityLabel:label];
    [form addSubview:title];
    [form addSubview:field];
}
}

@interface LFNumberingReferenceView : NSView
@property(nonatomic, readonly) NSInteger sagittalIndex;
- (instancetype)initWithFrame:(NSRect)frame image:(const LfMriPreview*)image;
@end

@implementation LFNumberingReferenceView {
    const LfMriPreview* _mri;
    LfMriGeometry _geometry;
    NSScrollView* _imageScroll;
    NSImageView* _image;
    NSSlider* _slider;
    NSTextField* _position;
}

- (instancetype)initWithFrame:(NSRect)frame image:(const LfMriPreview*)image {
    if ((self = [super initWithFrame:frame])) {
        _mri = image;
        _geometry = lf_mri_preview_geometry(image);
        const CGFloat width = NSWidth(frame);
        _imageScroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(19, 49, width - 38, NSHeight(frame) - 54)];
        _imageScroll.hasVerticalScroller = YES;
        _imageScroll.hasHorizontalScroller = YES;
        _imageScroll.scrollerStyle = NSScrollerStyleOverlay;
        _imageScroll.autohidesScrollers = YES;
        _imageScroll.drawsBackground = NO;
        _imageScroll.minMagnification = 1;
        _imageScroll.maxMagnification = 4;
        const NSSize fitSize = _imageScroll.contentSize;
        _image = [[NSImageView alloc] initWithFrame:NSMakeRect(0, 0, fitSize.width, fitSize.height)];
        _image.imageScaling = NSImageScaleProportionallyUpOrDown;
        _imageScroll.documentView = _image;

        _slider = [NSSlider sliderWithValue:_geometry.dimensions[0] / 2 minValue:0
                                   maxValue:_geometry.dimensions[0] - 1 target:self action:@selector(changeSlice:)];
        _slider.accessibilityLabel = @"Numbering reference sagittal slice";
        _slider.frame = NSMakeRect(0, 26, width, 18);
        _position = [NSTextField labelWithString:@""];
        _position.font = [NSFont systemFontOfSize:11];
        _position.frame = NSMakeRect(0, 2, width - 79, 19);
        auto* zoom = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(width - 75, 0, 75, 24) pullsDown:NO];
        zoom.controlSize = NSControlSizeSmall;
        zoom.accessibilityLabel = @"Numbering MRI zoom";
        [zoom addItemsWithTitles:@[@"Fit", @"2×", @"4×"]];
        zoom.target = self;
        zoom.action = @selector(changeZoom:);

        auto* anterior = [NSTextField labelWithString:@"A"];
        auto* posterior = [NSTextField labelWithString:@"P"];
        const CGFloat markerY = NSMidY(_imageScroll.frame) - 9;
        anterior.frame = NSMakeRect(0, markerY, 16, 19);
        posterior.frame = NSMakeRect(width - 16, markerY, 16, 19);
        for (NSView* item in @[_imageScroll, _slider, _position, zoom, anterior, posterior]) [self addSubview:item];
        [self changeSlice:nil];
    }
    return self;
}

- (NSInteger)sagittalIndex { return _slider.integerValue; }

- (void)changeZoom:(NSPopUpButton*)sender {
    constexpr std::array<CGFloat, 3> magnification{1, 2, 4};
    const NSInteger index = sender.indexOfSelectedItem;
    if (index < 0 || index >= static_cast<NSInteger>(magnification.size())) return;
    const NSRect bounds = _imageScroll.contentView.bounds;
    [_imageScroll setMagnification:magnification[index] centeredAtPoint:NSMakePoint(NSMidX(bounds), NSMidY(bounds))];
}

- (void)changeSlice:(id)sender {
    (void)sender;
    const unsigned index = static_cast<unsigned>(self.sagittalIndex);
    const auto slice = lf_mri_preview_slice(_mri, static_cast<uint32_t>(Plane::Sagittal), index);
    _image.image = caseMRIImage(slice);
    lf_bytes_drop(slice.rgba);
    _position.stringValue = [NSString stringWithFormat:@"Sagittal %u of %u · R %.2f mm", index + 1,
        _geometry.dimensions[0], _geometry.ras_origin_mm[0] + index * _geometry.spacing_mm[0]];
    _image.accessibilityLabel = [@"Numbering MRI · " stringByAppendingString:_position.stringValue];
    _slider.accessibilityValueDescription = _position.stringValue;
}
@end

@implementation LFContourReview {
    BOOL _example;
    NSURL* _directory;
    NSString* _fingerprint;
    NSString* _sourceID;
    NSString* _fileCaseID;
    NSString* _fileDate;
    NSString* _series;
    NSString* _seriesUID;
    BOOL _requiresLumbarNumbering;
    std::unique_ptr<LfMriPreview, DropMRI> _numberingImage;
    LfMriGeometry _numberingGeometry;
    NSString* _numberingStudyUID;
    NSString* _numberingSeriesUID;
    NSString* _numberingSequence;
    NSString* _numberingDate;
    NSString* _findingLabel;
    NSString* _targetID;
    NSString* _targetRoster;
    NSArray<NSNumber*>* _targetBookmark;
    NSString* _matchedCaseID;
    NSString* _matchedDate;
    NSString* _matchError;
    NSString* _reviewError;
    NSDictionary* _record;
    NSDictionary* _numberingRecord;
    NSString* _numberingError;
    unsigned _planesInspected;
}

- (instancetype)initWithScan:(const CaseData&)scan example:(BOOL)example {
    return [self initWithScan:scan example:example directory:reviewDirectory()];
}

- (instancetype)initWithScan:(const CaseData&)scan example:(BOOL)example directory:(NSURL*)directory {
    if ((self = [super init])) {
        const auto notes = scan.notes();
        _requiresLumbarNumbering = scan.requiresLumbarNumbering();
        _example = example && !_requiresLumbarNumbering;
        _directory = directory;
        _fingerprint = contourReviewFingerprint(scan, _example);
        _sourceID = trimmed(reviewText(notes.caseLabel));
        if ([_sourceID isEqualToString:@"Imported scan"]) _sourceID = @"";
        _fileCaseID = trimmed(reviewText(notes.clinicCaseId));
        _fileDate = trimmed(reviewText(notes.mriDate));
        _series = trimmed(reviewText(notes.sequence));
        _seriesUID = trimmed(reviewText(notes.seriesUid));
        _findingLabel = trimmed(reviewText(notes.findingLabel));
        if (!_findingLabel.length) _findingLabel = trimmed(reviewText(notes.segmentation));
        _targetRoster = reviewText(scan.targetRoster());
        _targetID = reviewText(scan.targetID(scan.selectedTarget()));
        if (_requiresLumbarNumbering) {
            const auto source = scan.numberingSource();
            _numberingStudyUID = reviewText(source.studyUid);
            _numberingSeriesUID = reviewText(source.seriesUid);
            _numberingSequence = reviewText(source.sequence);
            _numberingDate = reviewText(source.mriDate);
            _numberingImage.reset(scan.cloneNumberingImage());
            if (_numberingImage) _numberingGeometry = lf_mri_preview_geometry(_numberingImage.get());
        }
        if (_targetID.length) {
            const auto& voxel = scan.volume().finding_voxel;
            _targetBookmark = @[@(scan.rasPosition(Plane::Sagittal, voxel[0])),
                                @(scan.rasPosition(Plane::Coronal, voxel[1])),
                                @(scan.rasPosition(Plane::Axial, voxel[2]))];
        }
        [self refresh];
    }
    return self;
}

- (LFContourReview*)reviewForSelectedTarget:(const CaseData&)scan {
    auto* next = [[LFContourReview alloc] initWithScan:scan example:_example directory:_directory];
    if (_targetRoster.length && [_targetRoster isEqualToString:next->_targetRoster] && self.matchesAppointment) {
        next->_matchedCaseID = _matchedCaseID;
        next->_matchedDate = _matchedDate;
    }
    return next;
}

- (NSString*)findingLabel { return _findingLabel; }
- (BOOL)requiresLumbarNumbering { return _requiresLumbarNumbering; }
- (NSString*)boundCaseID { return _fileCaseID.length ? _fileCaseID : nonempty(_record[@"clinic_case_id"]); }
- (NSString*)boundDate { return _fileDate.length ? _fileDate : nonempty(_record[@"mri_date"]); }

- (NSURL*)numberingFile {
    return reviewFile(_directory, [_fingerprint stringByAppendingString:@"-numbering"]);
}

- (BOOL)validNumberingEvidence:(NSString*)level index:(NSInteger)index {
    if (!level.length || ![lumbarLevels() containsObject:level]) return NO;
    if (!_numberingImage) return index == -1 && [level isEqualToString:uncertainLevel];
    return index >= 0 && index < _numberingGeometry.dimensions[0];
}

- (NSArray<NSDictionary*>*)checkedReadings:(id)readings {
    if (![readings isKindOfClass:NSArray.class] || [readings count] > 2) return nil;
    auto* keys = [NSMutableSet set];
    for (id item in readings) {
        if (![item isKindOfClass:NSDictionary.class]) return nil;
        NSString* reader = nonempty(item[@"reader_id"]);
        NSString* key = readerKey(reader);
        NSNumber* index = item[@"reference_sagittal_index"];
        if (!key.length || [keys containsObject:key] || ![index isKindOfClass:NSNumber.class]
            || index.doubleValue != index.integerValue
            || ![self validNumberingEvidence:nonempty(item[@"level"]) index:index.integerValue]
            || ![nonempty(item[@"reference_series_uid"]) isEqualToString:_numberingSeriesUID]
            || !nonempty(item[@"reviewed_at"]).length)
            return nil;
        if (_numberingImage) {
            NSNumber* position = item[@"reference_ras_x_mm"];
            const float expected = _numberingGeometry.ras_origin_mm[0] + index.integerValue * _numberingGeometry.spacing_mm[0];
            if (![_numberingStudyUID isEqual:item[@"reference_study_uid"]]
                || ![position isKindOfClass:NSNumber.class] || position.floatValue != expected) return nil;
        }
        [keys addObject:key];
    }
    return readings;
}

- (NSDictionary*)readNumberingRecord {
    if (!_requiresLumbarNumbering || !_directory) return nil;
    NSData* data = [NSData dataWithContentsOfURL:self.numberingFile];
    id record = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nullptr] : nil;
    if (![record isKindOfClass:NSDictionary.class] || ![_fingerprint isEqual:record[@"case_sha256"]]
        || ![_seriesUID isEqual:record[@"diagnostic_series_uid"]]
        || !nonempty(record[@"clinic_case_id"]).length || !validDate(nonempty(record[@"mri_date"]))
        || ![self checkedReadings:record[@"readings"]])
        return nil;
    return record;
}

- (BOOL)refresh {
    NSDictionary* record = nil;
    NSData* data = _directory ? [NSData dataWithContentsOfURL:reviewFile(_directory, _fingerprint)] : nil;
    if (data && ![inMemoryRejections() containsObject:_fingerprint]) {
        id candidate = [NSJSONSerialization JSONObjectWithData:data options:0 error:nullptr];
        if ([candidate isKindOfClass:NSDictionary.class]) {
            NSString* decision = nonempty(candidate[@"decision"]);
            const BOOL rejected = [decision isEqualToString:@"rejected"];
            const BOOL approved = [decision isEqualToString:@"approved"] &&
                [reviewedLocations(_requiresLumbarNumbering) containsObject:nonempty(candidate[@"location"])];
            NSString* caseID = nonempty(candidate[@"clinic_case_id"]);
            NSString* date = nonempty(candidate[@"mri_date"]);
            const BOOL identity = _example || (caseID.length && validDate(date) &&
                (!_fileCaseID.length || [_fileCaseID isEqualToString:caseID]) &&
                (!_fileDate.length || [_fileDate isEqualToString:date]));
            const BOOL targetMatches = !_targetID.length || ([_targetID isEqual:candidate[@"target_id"]] &&
                [_targetBookmark isEqual:candidate[@"bookmark_ras_mm"]]);
            if (identity && targetMatches && (approved || rejected) && [_fingerprint isEqual:candidate[@"case_sha256"]] &&
                nonempty(candidate[@"reviewer"]).length && nonempty(candidate[@"reviewed_at"]).length)
                record = candidate;
        }
    }
    const BOOL contourChanged = _record != record && ![_record isEqualToDictionary:record];
    if (contourChanged) {
        _record = record;
        _planesInspected = 0;
    }
    NSDictionary* numbering = [unsavedNumberingReviews() containsObject:_fingerprint] ? nil : [self readNumberingRecord];
    const BOOL numberingChanged = _numberingRecord != numbering && ![_numberingRecord isEqualToDictionary:numbering];
    if (numberingChanged) _numberingRecord = numbering;
    return contourChanged || numberingChanged;
}

- (BOOL)matchesAppointment {
    if (_example) return YES;
    NSString* boundID = [self boundCaseID];
    NSString* boundDate = [self boundDate];
    return _matchedCaseID.length && _matchedDate.length &&
        (!boundID.length || [boundID isEqualToString:_matchedCaseID]) &&
        (!boundDate.length || [boundDate isEqualToString:_matchedDate]);
}

- (BOOL)canPresent {
    return self.matchesAppointment && [_record[@"decision"] isEqual:@"approved"]
        && (!_requiresLumbarNumbering || self.numberingLevel.length);
}

- (NSArray<NSDictionary*>*)matchedNumberingReadings {
    if (!self.matchesAppointment || ![_matchedCaseID isEqual:_numberingRecord[@"clinic_case_id"]]
        || ![_matchedDate isEqual:_numberingRecord[@"mri_date"]])
        return @[];
    return _numberingRecord[@"readings"];
}

- (NSString*)numberingLevel {
    if (!_numberingImage || [unsavedNumberingReviews() containsObject:_fingerprint]) return nil;
    NSArray<NSDictionary*>* readings = [self matchedNumberingReadings];
    if (readings.count != 2) return nil;
    NSString* level = readings[0][@"level"];
    return ![level isEqualToString:uncertainLevel] && [level isEqual:readings[1][@"level"]] ? level : nil;
}

- (BOOL)rejected {
    return [_record[@"decision"] isEqual:@"rejected"] || [inMemoryRejections() containsObject:_fingerprint];
}

- (NSString*)sourceSummary {
    NSString* caseID = _example ? _sourceID : [self boundCaseID];
    if (!caseID.length && self.matchesAppointment) caseID = _matchedCaseID;
    NSString* date = [self boundDate];
    if (!date.length && self.matchesAppointment) date = _matchedDate;
    NSString* kind = _example ? @"Example" : @"Clinic case";
    NSString* caseLine = [NSString stringWithFormat:@"%@ %@ · MRI %@", kind,
                          caseID.length ? caseID : @"pending match", date.length ? date : @"date unavailable"];
    NSString* seriesLine = _series.length ? _series : @"Series description unavailable";
    NSString* findingLine = _targetID.length
        ? [NSString stringWithFormat:@"Target %@ · %@", _targetID, _findingLabel]
        : [NSString stringWithFormat:@"Contour %@", _findingLabel.length ? _findingLabel : @"unidentified"];
    if (!_example && !caseID.length && _sourceID.length)
        caseLine = [caseLine stringByAppendingFormat:@" · Source ID %@", _sourceID];
    return [@[caseLine, seriesLine, findingLine] componentsJoinedByString:@"\n"];
}

- (NSString*)status {
    if (!self.matchesAppointment) return _matchError ?: @"Match this case to the clinic chart.";
    if (_numberingError) return _numberingError;
    if (_reviewError) return _reviewError;
    NSString* reviewer = _record[@"reviewer"];
    if (_requiresLumbarNumbering) {
        if (!_numberingImage) return @"Numbering reference missing · Level-specific 3D held";
        NSString* level = self.numberingLevel;
        if (!level) {
            NSArray<NSDictionary*>* readings = [self matchedNumberingReadings];
            for (NSDictionary* reading in readings)
                if ([reading[@"level"] isEqual:uncertainLevel]) return @"Numbering uncertain · Level-specific 3D held";
            if (readings.count == 2) return @"Readers disagree on level · Level-specific 3D held";
            return [NSString stringWithFormat:@"%lu of 2 level readings · 3D held", (unsigned long)readings.count];
        }
        if (self.canPresent)
            return [NSString stringWithFormat:@"%@ · %@ · Approved by %@", level, _record[@"location"], reviewer];
        if (!self.rejected) return [NSString stringWithFormat:@"%@ agreed by both readers · Contour review required", level];
    }
    if (self.canPresent) return [NSString stringWithFormat:@"%@ · Approved by %@", _record[@"location"], reviewer];
    if (self.rejected)
        return reviewer ? [NSString stringWithFormat:@"Contour rejected by %@", reviewer] : @"Contour rejected";
    return @"Contour review required";
}

- (void)clearAppointment {
    _matchedCaseID = nil;
    _matchedDate = nil;
    _matchError = nil;
    _reviewError = nil;
    _numberingError = nil;
    _planesInspected = 0;
}

- (BOOL)matchCaseID:(NSString*)caseID date:(NSString*)date sourceID:(NSString*)sourceID {
    [self clearAppointment];
    [self refresh];
    caseID = trimmed(caseID);
    date = trimmed(date);
    NSString* boundID = [self boundCaseID];
    NSString* boundDate = [self boundDate];
    if (!caseID.length || !validDate(date)) {
        _matchError = @"Enter the clinic case ID and MRI date from the chart.";
        return NO;
    }
    if ((boundID.length && ![boundID isEqualToString:caseID]) ||
        (!boundID.length && (!_sourceID.length || ![_sourceID isEqualToString:trimmed(sourceID)])) ||
        (boundDate.length && ![boundDate isEqualToString:date])) {
        _matchError = @"Case or MRI date mismatch. Recheck the chart.";
        return NO;
    }
    _matchedCaseID = caseID;
    _matchedDate = date;
    return YES;
}

- (void)inspectPlane:(Plane)plane {
    if (self.matchesAppointment && ![_record[@"decision"] isEqual:@"approved"])
        _planesInspected |= 1U << static_cast<unsigned>(plane);
}

- (BOOL)recordApproval:(BOOL)approved reviewer:(NSString*)reviewer location:(NSString*)location {
    [self refresh];
    reviewer = trimmed(reviewer);
    if (!self.matchesAppointment || !reviewer.length) {
        _reviewError = @"Match the case and enter the reviewer’s name.";
        return NO;
    }
    if (approved && (_planesInspected != 0b111 || ![reviewedLocations(_requiresLumbarNumbering) containsObject:location])) {
        _reviewError = @"Check the contour in all three MRI planes and select the reviewed location.";
        return NO;
    }
    if (!approved) {
        _record = nil;
        [inMemoryRejections() addObject:_fingerprint];
    }
    NSMutableDictionary* record = [@{
        @"case_sha256": _fingerprint,
        @"decision": approved ? @"approved" : @"rejected",
        @"reviewer": reviewer,
        @"reviewed_at": [[NSISO8601DateFormatter new] stringFromDate:NSDate.date],
        @"clinic_case_id": _matchedCaseID ?: @"",
        @"mri_date": _matchedDate ?: _fileDate,
        @"location": approved ? location : @"",
        @"series": _series,
        @"series_uid": _seriesUID,
        @"contour": _findingLabel,
    } mutableCopy];
    if (_targetID.length) {
        record[@"target_id"] = _targetID;
        record[@"bookmark_ras_mm"] = _targetBookmark;
    }
    if (_directory && [NSFileManager.defaultManager createDirectoryAtURL:_directory
        withIntermediateDirectories:YES attributes:@{NSFilePosixPermissions: @0700} error:nullptr]) {
        NSData* data = [NSJSONSerialization dataWithJSONObject:record options:NSJSONWritingPrettyPrinted |
            NSJSONWritingSortedKeys error:nullptr];
        if ([data writeToURL:reviewFile(_directory, _fingerprint) options:NSDataWritingAtomic error:nullptr]) {
            [inMemoryRejections() removeObject:_fingerprint];
            _record = record;
            _planesInspected = 0;
            _reviewError = nil;
            return YES;
        }
    }
    _reviewError = approved ? @"Could not save the contour review." : @"Contour held. The rejection could not be saved.";
    return NO;
}

- (BOOL)recordNumbering:(NSString*)level reader:(NSString*)reader sagittalIndex:(NSInteger)index {
    [self refresh];
    reader = trimmed(reader);
    if (!_requiresLumbarNumbering || !self.matchesAppointment || !readerKey(reader).length
        || ![self validNumberingEvidence:level index:index]) {
        _numberingError = @"Match the chart, enter your reader ID and select a level or Uncertain.";
        return NO;
    }
    auto fail = [&]() {
        [unsavedNumberingReviews() addObject:_fingerprint];
        _numberingRecord = nil;
        _numberingError = @"Could not save the level reading. Level-specific 3D held.";
        return NO;
    };
    if (!_directory || ![NSFileManager.defaultManager createDirectoryAtURL:_directory
        withIntermediateDirectories:YES attributes:@{NSFilePosixPermissions: @0700} error:nullptr]) return fail();
    NSURL* destination = self.numberingFile;
    const NumberingFileLock lock([destination URLByAppendingPathExtension:@"lock"]);
    if (!lock) return fail();
    NSDictionary* stored = [self readNumberingRecord];
    BOOL sameAppointment = [_matchedCaseID isEqual:stored[@"clinic_case_id"]] && [_matchedDate isEqual:stored[@"mri_date"]];
    NSMutableArray<NSDictionary*>* readings = sameAppointment ? [stored[@"readings"] mutableCopy] : [NSMutableArray array];
    NSString* key = readerKey(reader);
    NSUInteger slot = [readings indexOfObjectPassingTest:^BOOL(NSDictionary* item, NSUInteger, BOOL*) {
        return [key isEqualToString:readerKey(item[@"reader_id"])];
    }];
    if (slot == NSNotFound && readings.count == 2) {
        _numberingError = @"Either of the two recorded readers can update their reading.";
        return NO;
    }
    NSMutableDictionary* reading = [@{
        @"reader_id": reader,
        @"level": level,
        @"reference_series_uid": _numberingSeriesUID,
        @"reference_sagittal_index": @(index),
        @"reviewed_at": [[NSISO8601DateFormatter new] stringFromDate:NSDate.date],
    } mutableCopy];
    if (_numberingImage) {
        reading[@"reference_ras_x_mm"] = @(_numberingGeometry.ras_origin_mm[0] + index * _numberingGeometry.spacing_mm[0]);
        reading[@"reference_study_uid"] = _numberingStudyUID;
    }
    if (slot == NSNotFound) [readings addObject:reading];
    else readings[slot] = reading;
    NSDictionary* record = @{
        @"case_sha256": _fingerprint,
        @"clinic_case_id": _matchedCaseID,
        @"mri_date": _matchedDate,
        @"diagnostic_series_uid": _seriesUID,
        @"readings": readings,
    };
    NSData* data = [NSJSONSerialization dataWithJSONObject:record options:NSJSONWritingPrettyPrinted |
        NSJSONWritingSortedKeys error:nullptr];
    if (![data writeToURL:destination options:NSDataWritingAtomic error:nullptr]) return fail();
    [unsavedNumberingReviews() removeObject:_fingerprint];
    _numberingRecord = record;
    _numberingError = nil;
    return YES;
}

- (void)promptForAppointmentInWindow:(NSWindow*)window completion:(void (^)(BOOL))completion {
    [self refresh];
    const BOOL needSourceID = ![self boundCaseID].length;
    auto* alert = [NSAlert new];
    alert.messageText = @"Match case to appointment";
    if (needSourceID && !_sourceID.length) {
        alert.informativeText = @"This file has no source case ID. Prepare it from the verified MRI with a clinic case ID.";
        [alert beginSheetModalForWindow:window completionHandler:^(NSModalResponse response) { completion(NO); }];
        return;
    }
    NSString* instructions = [self boundDate].length
        ? @"Compare the selected MRI series with the chart. Enter the clinic case ID and MRI date from the chart."
        : @"Verify the MRI date and series in the original imaging record before entering the date from the chart.";
    alert.informativeText = [@[self.sourceSummary, _seriesUID, instructions] componentsJoinedByString:@"\n\n"];
    auto* form = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 435, needSourceID ? 96 : 64)];
    auto* caseID = [NSTextField textFieldWithString:@""];
    auto* date = [NSTextField textFieldWithString:@""];
    date.placeholderString = @"YYYY-MM-DD";
    auto* sourceID = [NSTextField textFieldWithString:@""];
    addField(form, @"Clinic case ID from chart", caseID, 0);
    addField(form, @"MRI date from chart", date, 1);
    if (needSourceID) addField(form, @"Source patient or case ID from chart", sourceID, 2);
    alert.accessoryView = form;
    [alert addButtonWithTitle:@"Match"];
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    [alert.window setInitialFirstResponder:caseID];
    [alert beginSheetModalForWindow:window completionHandler:^(NSModalResponse response) {
        BOOL matched = response == NSAlertFirstButtonReturn &&
            [self matchCaseID:caseID.stringValue date:date.stringValue sourceID:sourceID.stringValue];
        completion(matched);
    }];
}

- (void)promptForDecisionInWindow:(NSWindow*)window completion:(void (^)(BOOL))completion {
    if (!self.matchesAppointment) return;
    auto* alert = [NSAlert new];
    alert.messageText = @"Record contour review";
    NSString* source = self.sourceSummary;
    if (_targetID.length) {
        NSDictionary* roster = [NSJSONSerialization JSONObjectWithData:[_targetRoster dataUsingEncoding:NSUTF8StringEncoding]
                                                               options:0 error:nullptr];
        source = [source stringByAppendingFormat:@"\nReviewed target list by %@\nBookmark RAS %.2f, %.2f, %.2f mm",
            roster[@"reviewed_by"], _targetBookmark[0].doubleValue, _targetBookmark[1].doubleValue,
            _targetBookmark[2].doubleValue];
    }
    alert.informativeText = [NSString stringWithFormat:@"%@\n\nReview the contour against the source MRI. "
        "Approval requires checking the saved finding in axial, coronal and sagittal views.", source];
    auto* form = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 435, 64)];
    auto* reviewer = [NSTextField textFieldWithString:_record[@"reviewer"] ?: @""];
    auto* location = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    [location addItemsWithTitles:[@[@"Select location"] arrayByAddingObjectsFromArray:reviewedLocations(_requiresLumbarNumbering)]];
    [location selectItemWithTitle:_record[@"location"] ?: @"Select location"];
    addField(form, @"Reviewer name", reviewer, 0);
    addField(form, _requiresLumbarNumbering ? @"Reviewed contour location" : @"Reviewed side or midline", location, 1);
    alert.accessoryView = form;
    auto* approve = [alert addButtonWithTitle:@"Approve contour"];
    approve.enabled = _planesInspected == 0b111 && ![_record[@"decision"] isEqual:@"approved"];
    approve.keyEquivalent = @"";
    auto* reject = [alert addButtonWithTitle:@"Reject contour"];
    reject.keyEquivalent = @"";
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    [alert.window setInitialFirstResponder:reviewer];
    [alert beginSheetModalForWindow:window completionHandler:^(NSModalResponse response) {
        if (response == NSAlertFirstButtonReturn || response == NSAlertSecondButtonReturn) {
            const BOOL approved = response == NSAlertFirstButtonReturn;
            completion([self recordApproval:approved reviewer:reviewer.stringValue location:location.titleOfSelectedItem]);
        }
    }];
}

- (void)promptForNumberingInWindow:(NSWindow*)window scan:(const CaseData&)scan completion:(void (^)(void))completion {
    [self refresh];
    if (!self.matchesAppointment || !_requiresLumbarNumbering || window.attachedSheet) return;
    auto* alert = [NSAlert new];
    alert.messageText = @"Independent vertebral level review";
    NSString* instructions = @"Compare the diagnostic contour and the numbering reference. Choose Uncertain whenever the images leave the level unclear.";
    if (_numberingImage) {
        alert.informativeText = [NSString stringWithFormat:@"%@\n\n%@ · MRI %@\nStudy %@\nSeries %@",
            instructions, _numberingSequence, _numberingDate.length ? _numberingDate : @"date unavailable",
            _numberingStudyUID, _numberingSeriesUID];
    } else {
        alert.informativeText = @"This case has no separate numbering MRI. Record Uncertain and use the clinic’s usual source review workflow.";
    }
    const CGFloat width = _numberingImage ? 628 : 435;
    const CGFloat paneWidth = _numberingImage ? (width - 24) / 2 : width;
    auto* form = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, width, _numberingImage ? 342 : 310)];
    auto* fields = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, width, 64)];
    auto* reader = [NSTextField textFieldWithString:@""];
    auto* level = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    [level addItemWithTitle:@"Select level"];
    [level addItemsWithTitles:_numberingImage ? lumbarLevels() : @[uncertainLevel]];
    addField(fields, @"Clinic reader ID", reader, 0);
    addField(fields, @"Level at the diagnostic contour", level, 1);
    [form addSubview:fields];

    const auto diagnostic = scan.findingSlice(Plane::Sagittal);
    auto* caption = [NSTextField labelWithString:[NSString stringWithFormat:@"Diagnostic MRI · Sagittal %u of %u · R %.2f mm",
        diagnostic + 1, scan.sliceCount(Plane::Sagittal), scan.rasPosition(Plane::Sagittal, diagnostic)]];
    caption.frame = NSMakeRect(0, NSHeight(form.bounds) - 23, paneWidth, 19);
    caption.font = [NSFont systemFontOfSize:11 weight:NSFontWeightMedium];
    [form addSubview:caption];
    const auto slice = scan.scanImage(Plane::Sagittal, diagnostic, !self.rejected);
    auto* diagnosticImage = [NSImageView new];
    diagnosticImage.image = caseMRIImage(slice);
    lf_bytes_drop(slice.rgba);
    diagnosticImage.imageScaling = NSImageScaleProportionallyUpOrDown;
    diagnosticImage.frame = NSMakeRect(19, 118, paneWidth - 38, NSHeight(form.bounds) - 148);
    diagnosticImage.accessibilityLabel = caption.stringValue;
    [form addSubview:diagnosticImage];
    auto* anterior = [NSTextField labelWithString:@"A"];
    auto* posterior = [NSTextField labelWithString:@"P"];
    anterior.frame = NSMakeRect(0, NSMidY(diagnosticImage.frame), 16, 19);
    posterior.frame = NSMakeRect(paneWidth - 16, NSMidY(diagnosticImage.frame), 16, 19);
    [form addSubview:anterior];
    [form addSubview:posterior];

    LFNumberingReferenceView* reference = nil;
    NSButton* verified = nil;
    if (_numberingImage) {
        const CGFloat right = paneWidth + 24;
        auto* title = [NSTextField labelWithString:@"Numbering MRI · Sagittal reformat"];
        title.font = caption.font;
        title.frame = NSMakeRect(right, NSHeight(form.bounds) - 23, paneWidth, 19);
        [form addSubview:title];
        reference = [[LFNumberingReferenceView alloc]
            initWithFrame:NSMakeRect(right, 82, paneWidth, NSHeight(form.bounds) - 112)
            image:_numberingImage.get()];
        [form addSubview:reference];
        verified = [NSButton checkboxWithTitle:@"I verified the numbering source against the chart and can assign this level"
            target:nil action:nullptr];
        verified.frame = NSMakeRect(0, 64, width, 21);
        [form addSubview:verified];
    }
    alert.accessoryView = form;
    [alert addButtonWithTitle:@"Save reading"].keyEquivalent = @"";
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    [alert.window setInitialFirstResponder:reader];
    [alert beginSheetModalForWindow:window completionHandler:^(NSModalResponse response) {
        if (response != NSAlertFirstButtonReturn) return;
        NSString* selected = level.titleOfSelectedItem;
        if ([lumbarLevels() containsObject:selected] && ![selected isEqualToString:uncertainLevel]
            && verified.state != NSControlStateValueOn) {
            self->_numberingError = @"Verify the numbering source and its coverage, or record Uncertain.";
        } else {
            [self recordNumbering:selected reader:reader.stringValue sagittalIndex:reference ? reference.sagittalIndex : -1];
        }
        completion();
    }];
}
@end

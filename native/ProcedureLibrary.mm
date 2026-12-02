#import "ProcedureLibrary.h"
#import <AVKit/AVKit.h>
#import <QuartzCore/CAMetalLayer.h>

#include "CaseData.h"
#include "ContourReview.h"
#include "Walkthrough.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <optional>

namespace {
NSColor* color(unsigned rgb) {
    return [NSColor colorWithSRGBRed:((rgb >> 16) & 255) / 255.0
                              green:((rgb >> 8) & 255) / 255.0 blue:(rgb & 255) / 255.0 alpha:1];
}

NSColor* ink() { return color(0xeff3f4); }
NSColor* muted() { return color(0xaebfc2); }
NSColor* accent() { return color(0x8adace); }
NSColor* workbenchInk() { return color(0x162927); }
NSColor* workbenchMuted() { return color(0x465e58); }
NSColor* workbenchAccent() { return color(0x005c50); }

void background(NSView* view, unsigned rgb, CGFloat radius = 0) {
    view.wantsLayer = YES;
    view.layer.backgroundColor = color(rgb).CGColor;
    view.layer.cornerRadius = radius;
}

NSTextField* label(NSString* title, CGFloat size, NSColor* tint, NSFontWeight weight = NSFontWeightRegular) {
    auto* field = [NSTextField labelWithString:title];
    field.font = [NSFont systemFontOfSize:size weight:weight];
    field.textColor = tint;
    return field;
}

NSString* nsString(LfText value) {
    return [[NSString alloc] initWithBytes:value.data length:value.len encoding:NSUTF8StringEncoding] ?: @"";
}

void paragraph(NSMutableAttributedString* output, NSString* value, CGFloat size, NSFontWeight weight,
               NSColor* tint, CGFloat spacing, NSURL* link = nil) {
    auto* style = [NSMutableParagraphStyle new];
    style.paragraphSpacing = spacing;
    style.lineSpacing = 3;
    NSMutableDictionary* attributes = [@{
        NSFontAttributeName: [NSFont systemFontOfSize:size weight:weight],
        NSForegroundColorAttributeName: tint,
        NSParagraphStyleAttributeName: style,
    } mutableCopy];
    if (link) attributes[NSLinkAttributeName] = link;
    [output appendAttributedString:[[NSAttributedString alloc] initWithString:[value stringByAppendingString:@"\n"]
                                                                   attributes:attributes]];
}

constexpr std::array planes{Plane::Axial, Plane::Coronal, Plane::Sagittal};
NSArray<NSString*>* planeLabels() { return @[@"Axial", @"Coronal", @"Sagittal"]; }

NSURL* scanTool(NSString* name) {
    return [NSBundle.mainBundle.executableURL.URLByDeletingLastPathComponent
        URLByAppendingPathComponent:name];
}

NSURL* referenceAsset(NSString* caseID, NSString* name, NSString* extension) {
    return [NSBundle.mainBundle URLForResource:name withExtension:extension
                                  subdirectory:[@"reference-cases" stringByAppendingPathComponent:caseID]];
}

NSURL* referenceReview(NSString* caseID) {
    return referenceAsset(caseID, @"review", @"mov") ?: referenceAsset(caseID, @"review", @"mp4");
}

NSArray<NSString*>* referenceCaseIDs() { return @[@"remind-017", @"sub-olf01"]; }
NSArray<NSString*>* referenceCaseTitles() { return @[@"ReMIND-017 · Left parietal", @"sub-olf01 · Olfactory groove"]; }

NSMenuItem* pacsSeriesItem(NSDictionary* row) {
    NSString* description = row[@"description"];
    auto* title = [NSMutableArray<NSString*> new];
    if ([row[@"number"] isKindOfClass:NSNumber.class]) [title addObject:[row[@"number"] stringValue]];
    if ([row[@"modality"] length]) [title addObject:row[@"modality"]];
    [title addObject:description.length ? description : @"Untitled series"];
    NSNumber* count = row[@"instances"];
    if ([count isKindOfClass:NSNumber.class])
        [title addObject:[NSString stringWithFormat:@"%@ %@", count, count.integerValue == 1 ? @"instance" : @"instances"]];
    auto* item = [[NSMenuItem alloc] initWithTitle:[title componentsJoinedByString:@" · "] action:nil keyEquivalent:@""];
    item.representedObject = row;
    item.toolTip = row[@"uid"];
    return item;
}

NSView* pacsStudyIdentity(NSDictionary<NSString*, NSString*>* study, CGFloat width) {
    auto* view = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, width, 88)];
    NSString* date = study[@"date"];
    if (date.length == 8 && [date rangeOfCharacterFromSet:
        [NSCharacterSet characterSetWithCharactersInString:@"0123456789"].invertedSet].location == NSNotFound) {
        date = [NSString stringWithFormat:@"%@-%@-%@", [date substringToIndex:4],
            [date substringWithRange:NSMakeRange(4, 2)], [date substringFromIndex:6]];
    }
    NSArray<NSString*>* fields = @[
        study[@"description"].length ? study[@"description"] : @"Study description unavailable",
        [NSString stringWithFormat:@"Patient ID %@ · Study date %@",
            study[@"patient_id"].length ? study[@"patient_id"] : @"unavailable",
            date.length ? date : @"unavailable"],
        [NSString stringWithFormat:@"Accession %@", study[@"accession"].length ? study[@"accession"] : @"unavailable"],
        [NSString stringWithFormat:@"Study UID %@", study[@"uid"]],
    ];
    for (NSUInteger index = 0; index < fields.count; ++index) {
        auto* field = [NSTextField labelWithString:fields[index]];
        field.font = [NSFont systemFontOfSize:index == 0 ? 13 : 11
                                     weight:index == 0 ? NSFontWeightSemibold : NSFontWeightRegular];
        field.frame = NSMakeRect(0, 69 - 20 * index, width, 18);
        field.lineBreakMode = NSLineBreakByTruncatingTail;
        field.selectable = YES;
        field.toolTip = fields[index];
        [view addSubview:field];
    }
    return view;
}

struct StudyDownload {
    explicit StudyDownload(NSURL* directory) : root(directory) {}
    ~StudyDownload() { [NSFileManager.defaultManager removeItemAtURL:root error:nullptr]; }
    NSURL* const root;
};

struct FollowupDrop {
    void operator()(LfFollowup* followup) const { lf_followup_drop(followup); }
};

struct MriPreviewDrop {
    void operator()(LfMriPreview* scan) const { lf_mri_preview_drop(scan); }
};

std::shared_ptr<StudyDownload> newStudyDownload() {
    NSString* path = [NSTemporaryDirectory() stringByAppendingPathComponent:@"lupaframe-study.XXXXXX"];
    std::string buffer(path.fileSystemRepresentation);
    if (!mkdtemp(buffer.data())) return {};
    NSURL* directory = [NSURL fileURLWithFileSystemRepresentation:buffer.c_str() isDirectory:YES relativeToURL:nil];
    return std::make_shared<StudyDownload>(directory);
}
}

@interface LibraryRow : NSTableRowView
@end

@implementation LibraryRow
- (void)drawSelectionInRect:(NSRect)dirtyRect {
    (void)dirtyRect;
    [color(0x233c3b) setFill];
    [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(self.bounds, 3, 2) xRadius:7 yRadius:7] fill];
    [accent() setFill];
    NSRectFill(NSMakeRect(3, NSMidY(self.bounds) - 11, 2, 22));
}
@end

@interface LibraryScanView : NSView
- (void)setScan:(LfScanImage)scan plane:(Plane)plane;
- (void)clearScan;
- (void)setFocused:(BOOL)focused animated:(BOOL)animated;
@end

@implementation LibraryScanView {
    NSImage* _image;
    NSSize _physicalSize;
    NSPoint _finding;
    Plane _plane;
    CGFloat _focus;
    NSTimer* _animation;
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self) {
        self.wantsLayer = YES;
        self.layer.masksToBounds = YES;
    }
    return self;
}

- (BOOL)isFlipped { return YES; }
- (BOOL)isOpaque { return YES; }

- (void)setScan:(LfScanImage)scan plane:(Plane)plane {
    _plane = plane;
    _image = nil;
    const auto [width, height] = scan.dimensions;
    auto* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nullptr
        pixelsWide:width pixelsHigh:height bitsPerSample:8 samplesPerPixel:4
        hasAlpha:YES isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace
        bytesPerRow:width * 4 bitsPerPixel:32];
    if (bitmap && scan.rgba.data) {
        std::memcpy(bitmap.bitmapData, scan.rgba.data, scan.rgba.len);
        _image = [[NSImage alloc] initWithSize:NSMakeSize(width, height)];
        [_image addRepresentation:bitmap];
        _physicalSize = NSMakeSize(width * scan.spacing_mm[0], height * scan.spacing_mm[1]);
        _finding = NSMakePoint((scan.finding_pixel[0] + 0.5) / width, (scan.finding_pixel[1] + 0.5) / height);
    }
    self.needsDisplay = YES;
}

- (void)clearScan {
    _image = nil;
    [self setFocused:NO animated:NO];
    self.accessibilityLabel = @"MRI held until the case is matched";
}

- (void)setFocused:(BOOL)focused animated:(BOOL)animated {
    [_animation invalidate];
    _animation = nil;
    const CGFloat target = focused ? 1.0 : 0.0;
    if (!animated || target == _focus) {
        _focus = target;
        self.needsDisplay = YES;
        return;
    }

    const CGFloat start = _focus;
    const CFTimeInterval started = CACurrentMediaTime();
    __weak LibraryScanView* weakSelf = self;
    _animation = [NSTimer timerWithTimeInterval:1.0 / 60.0 repeats:YES block:^(NSTimer* timer) {
        LibraryScanView* view = weakSelf;
        if (!view) {
            [timer invalidate];
            return;
        }
        const CGFloat t = std::min((CACurrentMediaTime() - started) / 0.9, 1.0);
        view->_focus = start + (target - start) * t * t * (3.0 - 2.0 * t);
        view.needsDisplay = YES;
        if (t == 1.0) {
            [timer invalidate];
            view->_animation = nil;
        }
    }];
    [NSRunLoop.mainRunLoop addTimer:_animation forMode:NSRunLoopCommonModes];
}

- (void)drawRect:(NSRect)dirtyRect {
    [color(0x080c0f) setFill];
    NSRectFill(NSIntersectionRect(dirtyRect, self.bounds));
    if (!_image) return;

    const NSRect bounds = self.bounds;
    const NSRect viewport = NSInsetRect(bounds, 20, 24);
    const CGFloat fit = std::min(NSWidth(viewport) / _physicalSize.width,
                                NSHeight(viewport) / _physicalSize.height);
    const CGFloat scale = fit * (1.0 + 1.6 * _focus);
    const CGFloat width = _physicalSize.width * scale;
    const CGFloat height = _physicalSize.height * scale;
    const CGFloat x = 0.5 + _focus * (_finding.x - 0.5);
    const CGFloat y = 0.5 + _focus * (_finding.y - 0.5);
    const NSRect placed = NSMakeRect(NSMidX(viewport) - width * x, NSMidY(viewport) - height * y, width, height);
    [NSGraphicsContext saveGraphicsState];
    NSRectClip(viewport);
    NSGraphicsContext.currentContext.imageInterpolation = NSImageInterpolationHigh;
    [_image drawInRect:placed fromRect:NSZeroRect operation:NSCompositingOperationSourceOver
              fraction:1.0 respectFlipped:YES hints:nil];
    [NSGraphicsContext restoreGraphicsState];

    const bool sagittal = _plane == Plane::Sagittal;
    const bool axial = _plane == Plane::Axial;
    auto* style = @{NSFontAttributeName: [NSFont monospacedSystemFontOfSize:11 weight:NSFontWeightMedium],
                    NSForegroundColorAttributeName: muted()};
    [(sagittal ? @"A" : @"R") drawAtPoint:NSMakePoint(8, NSMidY(bounds) - 7) withAttributes:style];
    [(sagittal ? @"P" : @"L") drawAtPoint:NSMakePoint(NSWidth(bounds) - 15, NSMidY(bounds) - 7) withAttributes:style];
    [(axial ? @"A" : @"S") drawAtPoint:NSMakePoint(NSMidX(bounds) - 4, 6) withAttributes:style];
    [(axial ? @"P" : @"I") drawAtPoint:NSMakePoint(NSMidX(bounds) - 4, NSHeight(bounds) - 19) withAttributes:style];
}
@end

@interface LibraryAnatomyView : NSView
- (void)showCase:(const CaseData&)data;
- (void)showReveal:(const CaseData&)data;
- (void)showSlice:(LfScanImage)image caseData:(const CaseData&)data plane:(Plane)plane index:(unsigned)index;
- (void)stop;
@end

@implementation LibraryAnatomyView {
    std::unique_ptr<AnatomyView> _renderer;
    Pose _pose;
    std::optional<Plane> _cutPlane;
    NSTimer* _refreshTimer;
    unsigned _framesToDraw;
    float _viewDistance;
    Pose _inspectionPose;
}

- (instancetype)initWithFrame:(NSRect)frame {
    self = [super initWithFrame:frame];
    if (self) self.wantsLayer = YES;
    return self;
}

- (CALayer*)makeBackingLayer {
    auto* layer = [CAMetalLayer layer];
    layer.backgroundColor = color(0x060a0c).CGColor;
    layer.framebufferOnly = YES;
    layer.presentsWithTransaction = NO;
    return layer;
}

- (void)showCase:(const CaseData&)data {
    _inspectionPose = caseShot(data, 0).pose;
    auto mesh = data.mesh(false);
    if (mesh.vertex_count) {
        std::array<float, 3> low, high;
        std::copy_n(mesh.positions[0], 3, low.begin());
        high = low;
        for (bool finding : {false, true}) {
            mesh = data.mesh(finding);
            for (size_t vertex = 0; vertex < mesh.vertex_count; ++vertex) {
                for (size_t axis = 0; axis < low.size(); ++axis) {
                    low[axis] = std::min(low[axis], mesh.positions[vertex][axis]);
                    high[axis] = std::max(high[axis], mesh.positions[vertex][axis]);
                }
            }
        }
        float span = 0.0f;
        for (size_t axis = 0; axis < low.size(); ++axis) {
            _inspectionPose.center[axis] = (low[axis] + high[axis]) * 0.0005f;
            span = std::max(span, high[axis] - low[axis]);
        }
        if (span > 0.0f) _inspectionPose.distance = span * 0.00160f;
    }
    const std::filesystem::path assets(NSBundle.mainBundle.resourcePath.fileSystemRepresentation);
    _renderer = std::make_unique<AnatomyView>(assets, (__bridge void*)self.layer);
    _renderer->showCase(data, {0.08f, 0.46f, 0.38f});
    [self showReveal:data];
}

- (void)showReveal:(const CaseData&)data {
    auto shot = caseShot(data, 1);
    for (size_t axis = 0; axis < shot.pose.center.size(); ++axis)
        shot.pose.center[axis] = std::lerp(_inspectionPose.center[axis], shot.pose.center[axis], 0.13f);
    shot.pose.distance = _inspectionPose.distance;
    _viewDistance = shot.pose.distance;
    _pose = shot.pose;
    _cutPlane.reset();
    _renderer->clearSection();
    _renderer->setBrainOpacity(shot.brainOpacity);
    [self refresh];
}

- (void)showSlice:(LfScanImage)image caseData:(const CaseData&)data plane:(Plane)plane index:(unsigned)index {
    const float position = data.slicePosition(plane, index);
    if (_cutPlane != plane) {
        constexpr std::array<float, 3> yaws{0.14f, 0.25f, 1.36f};
        constexpr std::array<float, 3> pitches{0.87f, 0.30f, 0.26f};
        const auto axis = static_cast<size_t>(plane);
        _pose = _inspectionPose;
        _pose.yaw = yaws[axis];
        _pose.pitch = pitches[axis];
        _viewDistance = _pose.distance;
        _cutPlane = plane;
        _renderer->setBrainOpacity(1.0f);
    }
    _pose.center[CaseData::normal(plane)] = position * 0.001f;

    auto section = data.section(plane, index);
    // The source raster reverses both screen axes. The mesh quad uses increasing world axes.
    for (size_t offset = 0; offset < image.rgba.len; offset += 4)
        std::memcpy(section.color.data() + offset, image.rgba.data + image.rgba.len - offset - 4, 3);
    _renderer->setSection(plane, position, section);
    [self refresh];
}

- (void)refresh {
    _framesToDraw = 16;
    if (_refreshTimer) return;
    __weak LibraryAnatomyView* weakSelf = self;
    _refreshTimer = [NSTimer timerWithTimeInterval:1.0 / 60.0 repeats:YES block:^(NSTimer* timer) {
        LibraryAnatomyView* view = weakSelf;
        if (!view) {
            [timer invalidate];
            return;
        }
        [view drawAnatomyFrame];
    }];
    [NSRunLoop.mainRunLoop addTimer:_refreshTimer forMode:NSRunLoopCommonModes];
}

- (void)drawAnatomyFrame {
    const NSSize backing = [self convertSizeToBacking:self.bounds.size];
    auto* layer = (CAMetalLayer*)self.layer;
    auto fitted = _pose;
    fitted.distance *= std::max(1.0, backing.height / std::max(backing.width, 1.0));
    layer.drawableSize = backing;
    _renderer->setPose(fitted);
    _renderer->render(backing.width, backing.height);
    if (--_framesToDraw == 0) {
        [_refreshTimer invalidate];
        _refreshTimer = nil;
    }
}

- (void)mouseDragged:(NSEvent*)event {
    _pose.yaw -= event.deltaX * 0.008f;
    _pose.pitch = std::clamp(_pose.pitch + float(event.deltaY) * 0.008f, -1.45f, 1.45f);
    [self refresh];
}

- (void)scrollWheel:(NSEvent*)event {
    _pose.distance = std::clamp(_pose.distance * std::exp(-float(event.scrollingDeltaY) * 0.008f),
                               _viewDistance * 0.30f, _viewDistance * 3.0f);
    [self refresh];
}

- (void)stop {
    [_refreshTimer invalidate];
    _refreshTimer = nil;
    _renderer.reset();
}
@end

@interface LupaProcedureLibrary : NSObject <NSApplicationDelegate, NSWindowDelegate,
    NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate>
@end

@implementation LupaProcedureLibrary {
    NSWindow* _window;
    NSView* _sidebar;
    NSView* _divider;
    NSView* _header;
    NSBox* _headerRule;
    NSTextField* _brand;
    NSTextField* _heading;
    NSTextField* _scope;
    NSButton* _pacsSearch;
    NSButton* _scanContinue;
    NSButton* _pacsMriPreview;
    NSArray<NSPopUpButton*>* _scanChoices;
    BOOL _requireDistinctSegments;
    NSString* _pacsEndpoint;
    NSPopUpButton* _scanSources;
    NSTask* _scanTask;
    NSTextField* _resultCount;
    NSSearchField* _search;
    NSPopUpButton* _category;
    NSScrollView* _listScroll;
    NSTableView* _list;
    NSScrollView* _detailScroll;
    NSTextView* _detail;
    NSView* _preview;
    LibraryScanView* _thumbnail;
    NSTextField* _previewTitle;
    NSPopUpButton* _casePicker;
    NSTextField* _previewMeasure;
    NSButton* _inspect;
    NSButton* _playResection;
    NSURL* _resectionURL;
    NSURL* _rimPassURL;
    NSURL* _firstRimURL;
    NSWindow* _resectionSheet;
    AVPlayer* _resectionPlayer;
    AVPlayerView* _reviewFilm;
    NSView* _reviewMRI;
    NSPopUpButton* _reviewChapters;
    NSDictionary* _catalog;
    NSDictionary<NSString*, NSString*>* _groupNames;
    NSArray<NSDictionary*>* _visible;
    NSDictionary* _selected;
    BOOL _hasReferenceCases;
    BOOL _updatingList;

    std::unique_ptr<CaseData> _scan;
    std::unique_ptr<LfMriPreview, MriPreviewDrop> _mriPreview;
    std::unique_ptr<CaseData> _savedReferenceScan;
    NSString* _localScanTitle;
    NSString* _loadedCase;
    NSWindow* _sheet;
    LibraryScanView* _slice;
    NSSegmentedControl* _planes;
    NSSlider* _slider;
    NSTextField* _sliceInfo;
    NSButton* _outline;
    NSButton* _focusButton;
    NSButton* _showAnatomy;
    NSButton* _reviewContour;
    NSButton* _reviewNumbering;
    NSButton* _matchCase;
    NSButton* _reviewResection;
    NSPopUpButton* _targetPicker;
    NSTextField* _caseSummary;
    NSTextField* _contourReviewStatus;
    NSTextField* _mriPaneTitle;
    NSView* _findingPane;
    NSTextField* _findingPaneTitle;
    NSView* _findingPlaceholder;
    NSTextField* _findingState;
    NSTextField* _findingGuidance;
    NSButton* _findingAction;
    LFContourReview* _caseReview;
    LFContourReview* _filmReview;
    NSTimer* _reviewPoll;
    NSButton* _compareFollowup;
    NSTextField* _followupLabel;
    LibraryScanView* _followupSlice;
    std::unique_ptr<LfFollowup, FollowupDrop> _followup;
    NSView* _anatomyPanel;
    LibraryAnatomyView* _anatomy;
    NSSegmentedControl* _anatomyMode;
    BOOL _focused;
}

- (void)applicationDidFinishLaunching:(NSNotification*)notification {
    (void)notification;
    _reviewPoll = [NSTimer timerWithTimeInterval:1.0 target:self selector:@selector(checkOpenReview:)
                                      userInfo:nil repeats:YES];
    [NSRunLoop.mainRunLoop addTimer:_reviewPoll forMode:NSRunLoopCommonModes];
    const LfText data = lf_procedure_catalog();
    _catalog = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:data.data length:data.len]
                                                options:0 error:nullptr];
    auto* groupNames = [NSMutableDictionary new];
    for (NSDictionary* group in _catalog[@"groups"]) groupNames[group[@"id"]] = group[@"name"];
    _groupNames = groupNames;

    const NSRect screen = NSScreen.mainScreen.visibleFrame;
    const CGFloat width = std::min(1160.0, NSWidth(screen) - 48);
    const CGFloat height = std::min(760.0, NSHeight(screen) - 40);
    _window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, width, height)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    _window.title = @"LupaFrame";
    _window.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    _window.contentMinSize = NSMakeSize(900, 575);
    _window.delegate = self;
    [_window center];

    auto* root = _window.contentView;
    background(root, 0x151c20);
    _header = [NSView new];
    _headerRule = [NSBox new];
    _headerRule.boxType = NSBoxSeparator;
    _brand = label(@"LupaFrame", 14, accent(), NSFontWeightSemibold);
    _heading = label(@"Case workspace", 22, ink(), NSFontWeightSemibold);
    _scope = label(@"Find it together.", 13, muted());
    _pacsSearch = [NSButton buttonWithTitle:@"Open from PACS…" target:self action:@selector(findPacsSeries:)];
    _pacsSearch.bezelColor = accent();
    _scanSources = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:YES];
    [_scanSources setAccessibilityLabel:@"Open local scan"];
    [_scanSources addItemWithTitle:@"Open local scan"];
    auto* openScan = [_scanSources.menu addItemWithTitle:@"Open prepared case…"
                                                 action:@selector(openLocalScan:) keyEquivalent:@""];
    openScan.target = self;
    auto* previewDicom = [_scanSources.menu addItemWithTitle:@"Open DICOM MRI…"
                                                 action:@selector(chooseMriFolder:) keyEquivalent:@""];
    previewDicom.target = self;
    auto* importDicom = [_scanSources.menu addItemWithTitle:@"Prepare DICOM scan…"
                                                    action:@selector(chooseDicomFolder:) keyEquivalent:@""];
    importDicom.target = self;
    for (NSView* view in @[_brand, _heading, _scope, _pacsSearch, _scanSources, _headerRule]) [_header addSubview:view];

    _sidebar = [NSView new];
    background(_sidebar, 0x12191d);
    _divider = [NSView new];
    background(_divider, 0x2c373b);
    _search = [NSSearchField new];
    _search.placeholderString = @"Search procedures";
    _search.sendsSearchStringImmediately = YES;
    [_search setAccessibilityLabel:@"Search procedures"];
    _search.delegate = self;

    _category = [NSPopUpButton new];
    [_category addItemWithTitle:@"All specialties"];
    _category.lastItem.representedObject = @"";
    for (NSDictionary* group in _catalog[@"groups"]) {
        [_category addItemWithTitle:group[@"name"]];
        _category.lastItem.representedObject = group[@"id"];
    }
    _category.target = self;
    _category.action = @selector(changeCategory:);
    [_category setAccessibilityLabel:@"Specialty filter"];
    _resultCount = label(@"", 12, muted(), NSFontWeightMedium);

    _list = [NSTableView new];
    auto* column = [[NSTableColumn alloc] initWithIdentifier:@"procedure"];
    column.resizingMask = NSTableColumnAutoresizingMask;
    [_list addTableColumn:column];
    _list.columnAutoresizingStyle = NSTableViewFirstColumnOnlyAutoresizingStyle;
    _list.headerView = nil;
    _list.rowHeight = 52;
    _list.intercellSpacing = NSMakeSize(0, 2);
    _list.backgroundColor = color(0x12191d);
    _list.selectionHighlightStyle = NSTableViewSelectionHighlightStyleRegular;
    _list.dataSource = self;
    _list.delegate = self;
    [_list setAccessibilityLabel:@"Procedures"];
    _listScroll = [NSScrollView new];
    _listScroll.hasVerticalScroller = YES;
    _listScroll.drawsBackground = NO;
    _listScroll.documentView = _list;
    for (NSView* view in @[_search, _category, _resultCount, _listScroll]) [_sidebar addSubview:view];

    _detailScroll = [NSScrollView new];
    _detailScroll.hasVerticalScroller = YES;
    _detailScroll.autohidesScrollers = YES;
    _detailScroll.drawsBackground = NO;
    _detail = [[NSTextView alloc] initWithFrame:NSMakeRect(0, 0, 400, 1)];
    _detail.editable = NO;
    _detail.selectable = YES;
    _detail.drawsBackground = NO;
    _detail.verticallyResizable = YES;
    _detail.autoresizingMask = NSViewWidthSizable;
    _detail.textContainer.widthTracksTextView = YES;
    _detail.textContainer.lineFragmentPadding = 0;
    _detail.textContainerInset = NSMakeSize(0, 0);
    _detail.linkTextAttributes = @{NSForegroundColorAttributeName: accent(),
                                   NSUnderlineStyleAttributeName: @(NSUnderlineStyleSingle)};
    [_detail setAccessibilityLabel:@"Procedure details"];
    _detailScroll.documentView = _detail;

    _preview = [NSView new];
    background(_preview, 0x1c282c, 11);
    _previewTitle = label(@"Example MRI", 16, ink(), NSFontWeightSemibold);
    _casePicker = [NSPopUpButton new];
    for (NSUInteger i = 0; i < referenceCaseIDs().count; ++i) {
        [_casePicker addItemWithTitle:referenceCaseTitles()[i]];
        _casePicker.lastItem.representedObject = referenceCaseIDs()[i];
    }
    _casePicker.target = self;
    _casePicker.action = @selector(changeExampleCase:);
    [_casePicker setAccessibilityLabel:@"Meningioma case"];
#ifdef LUPA_BUNDLED_REFERENCE_CASES
    _hasReferenceCases = YES;
    for (NSString* caseID in referenceCaseIDs()) {
        _hasReferenceCases &= referenceAsset(caseID, @"case", @"lfcase") != nil && referenceReview(caseID) != nil;
    }
#endif
    _previewMeasure = label(@"", 12, muted(), NSFontWeightMedium);
    _thumbnail = [[LibraryScanView alloc] initWithFrame:NSZeroRect];
    [_thumbnail setAccessibilityElement:YES];
    [_thumbnail setAccessibilityRole:NSAccessibilityImageRole];
    [_thumbnail setAccessibilityLabel:@"Axial source MRI"];
    _inspect = [NSButton buttonWithTitle:@"Inspect MRI" target:self action:@selector(inspectSelectedExample:)];
    _inspect.contentTintColor = accent();
    _playResection = [NSButton buttonWithTitle:@"Play 3D resection" target:self action:@selector(playResection:)];
    _playResection.bezelColor = accent();
    for (NSView* view in @[_previewTitle, _casePicker, _thumbnail, _previewMeasure, _inspect, _playResection]) [_preview addSubview:view];

    for (NSView* view in @[_sidebar, _divider, _detailScroll, _preview, _header]) [root addSubview:view];
    auto* fileItem = [NSMenuItem new];
    fileItem.submenu = [[NSMenu alloc] initWithTitle:@"File"];
    auto* openPacs = [fileItem.submenu addItemWithTitle:@"Open from PACS…"
                                                 action:@selector(findPacsSeries:) keyEquivalent:@"O"];
    openPacs.target = self;
    auto* openFile = [fileItem.submenu addItemWithTitle:@"Open prepared case…"
                                                action:@selector(openLocalScan:) keyEquivalent:@"o"];
    openFile.target = self;
    [NSApp.mainMenu addItem:fileItem];
    auto* editItem = [NSMenuItem new];
    editItem.submenu = [[NSMenu alloc] initWithTitle:@"Edit"];
    [editItem.submenu addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [editItem.submenu addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [editItem.submenu addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [editItem.submenu addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    [editItem.submenu addItem:NSMenuItem.separatorItem];
    auto* find = [editItem.submenu addItemWithTitle:@"Find Procedure" action:@selector(focusSearch:) keyEquivalent:@"f"];
    find.target = self;
    [NSApp.mainMenu addItem:editItem];

    [self updateListKeeping:_catalog[@"lead"]];
    [_window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
    if ([NSProcessInfo.processInfo.arguments containsObject:@"--meningioma"]) [self playResection:nil];
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)sender { (void)sender; return YES; }
- (void)windowDidResize:(NSNotification*)notification { (void)notification; [self layoutViews]; }

- (void)layoutViews {
    const NSRect rect = _window.contentView.bounds;
    const CGFloat width = NSWidth(rect), height = NSHeight(rect);
    constexpr CGFloat sidebarWidth = 296, headerHeight = 62, gap = 26;
    const CGFloat contentHeight = height - headerHeight;
    _header.frame = NSMakeRect(0, contentHeight, width, headerHeight);
    _headerRule.frame = NSMakeRect(0, 0, width, 1);
    _brand.frame = NSMakeRect(22, 31, 150, 21);
    _heading.frame = NSMakeRect(sidebarWidth + gap, 15, 200, 30);
    _scope.frame = NSMakeRect(22, 12, 220, 19);
    _pacsSearch.frame = NSMakeRect(width - 371, 15, 180, 31);
    _scanSources.frame = NSMakeRect(width - 183, 15, 161, 31);

    _sidebar.frame = NSMakeRect(0, 0, sidebarWidth, contentHeight);
    _divider.frame = NSMakeRect(sidebarWidth, 0, 1, contentHeight);
    _search.frame = NSMakeRect(16, contentHeight - 44, sidebarWidth - 32, 28);
    _category.frame = NSMakeRect(15, contentHeight - 82, sidebarWidth - 30, 27);
    _resultCount.frame = NSMakeRect(18, contentHeight - 111, sidebarWidth - 36, 18);
    _listScroll.frame = NSMakeRect(8, 11, sidebarWidth - 16, contentHeight - 128);
    [_list sizeLastColumnToFit];

    const CGFloat detailsX = sidebarWidth + gap;
    const CGFloat available = width - detailsX - gap;
    const CGFloat previewWidth = std::clamp(available * 0.39, 220.0, 310.0);
    const CGFloat textWidth = _preview.hidden ? std::min(available, 775.0) : available - previewWidth - gap;
    _detailScroll.frame = NSMakeRect(detailsX, 19, textWidth, contentHeight - 46);
    if (!_preview.hidden) {
        const CGFloat imageHeight = previewWidth - 20;
        const CGFloat extra = _playResection.hidden ? 0 : 35;
        const CGFloat cardHeight = imageHeight + 117 + extra;
        _preview.frame = NSMakeRect(detailsX + textWidth + gap, contentHeight - 27 - cardHeight, previewWidth, cardHeight);
        _previewTitle.frame = NSMakeRect(15, cardHeight - 33, previewWidth - 30, 22);
        _casePicker.frame = NSMakeRect(12, cardHeight - 35, previewWidth - 24, 26);
        _thumbnail.frame = NSMakeRect(10, 72 + extra, previewWidth - 20, imageHeight);
        _previewMeasure.frame = NSMakeRect(15, 44 + extra, previewWidth - 30, 19);
        _inspect.frame = NSMakeRect(12, 10 + extra, previewWidth - 24, 29);
        _playResection.frame = NSMakeRect(12, 10, previewWidth - 24, 29);
    }
}

- (void)focusSearch:(id)sender { (void)sender; [_window makeFirstResponder:_search]; }

- (void)controlTextDidChange:(NSNotification*)notification {
    if (notification.object == _search) [self updateListKeeping:_selected[@"id"]];
}

- (void)changeCategory:(id)sender { (void)sender; [self updateListKeeping:_selected[@"id"]]; }

- (void)updateListKeeping:(NSString*)identifier {
    auto* matches = [NSMutableArray new];
    NSString* group = _category.selectedItem.representedObject;
    auto* terms = [_search.stringValue componentsSeparatedByCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    NSUInteger selectedRow = NSNotFound;
    for (NSDictionary* procedure in _catalog[@"procedures"]) {
        if (group.length && ![group isEqualToString:procedure[@"group"]]) continue;
        auto* description = [NSString stringWithFormat:@"%@ %@ %@", procedure[@"name"], procedure[@"keywords"], _groupNames[procedure[@"group"]]];
        BOOL matched = YES;
        for (NSString* term in terms) {
            if (term.length && ![description localizedStandardContainsString:term]) {
                matched = NO;
                break;
            }
        }
        if (!matched) continue;
        if ([identifier isEqualToString:procedure[@"id"]]) selectedRow = matches.count;
        [matches addObject:procedure];
    }
    _visible = matches;
    _resultCount.stringValue = [NSString stringWithFormat:@"%lu of %lu procedures",
        (unsigned long)_visible.count, (unsigned long)[_catalog[@"procedures"] count]];
    _updatingList = YES;
    [_list reloadData];
    if (_visible.count) {
        if (selectedRow == NSNotFound) selectedRow = 0;
        [_list selectRowIndexes:[NSIndexSet indexSetWithIndex:selectedRow] byExtendingSelection:NO];
        [_list scrollRowToVisible:selectedRow];
    }
    _updatingList = NO;
    [self showSelectedProcedure];
}

- (NSInteger)numberOfRowsInTableView:(NSTableView*)tableView { (void)tableView; return _visible.count; }

- (NSTableRowView*)tableView:(NSTableView*)tableView rowViewForRow:(NSInteger)row {
    (void)tableView; (void)row;
    return [LibraryRow new];
}

- (NSView*)tableView:(NSTableView*)tableView viewForTableColumn:(NSTableColumn*)column row:(NSInteger)row {
    (void)column;
    NSString* identifier = @"procedure-cell";
    auto* cell = (NSTableCellView*)[tableView makeViewWithIdentifier:identifier owner:self];
    if (!cell) {
        cell = [[NSTableCellView alloc] initWithFrame:NSMakeRect(0, 0, 280, 52)];
        cell.identifier = identifier;
        auto* title = label(@"", 13, ink(), NSFontWeightMedium);
        title.frame = NSMakeRect(14, 7, 245, 38);
        title.autoresizingMask = NSViewWidthSizable;
        title.maximumNumberOfLines = 2;
        title.lineBreakMode = NSLineBreakByWordWrapping;
        title.cell.usesSingleLineMode = NO;
        title.cell.wraps = YES;
        [cell addSubview:title];
        cell.textField = title;
    }
    cell.textField.stringValue = _visible[row][@"name"];
    return cell;
}

- (void)tableViewSelectionDidChange:(NSNotification*)notification {
    (void)notification;
    if (!_updatingList) [self showSelectedProcedure];
}

- (void)changeExampleCase:(id)sender {
    (void)sender;
    [self showSelectedProcedure];
}

- (NSDictionary*)selectedProcedure {
    const NSInteger row = _list.selectedRow;
    return row >= 0 && static_cast<NSUInteger>(row) < _visible.count ? _visible[row] : nil;
}

- (NSString*)exampleIDForProcedure:(NSDictionary*)procedure {
    NSString* exampleID = procedure[@"case"];
    if (_hasReferenceCases && [exampleID isEqualToString:@"meningioma"])
        return _casePicker.selectedItem.representedObject;
    return exampleID;
}

- (void)refreshLibrarySelection {
    NSDictionary* procedure = [self selectedProcedure];
    NSString* exampleID = [self exampleIDForProcedure:procedure];
    if (procedure != _selected || (exampleID != _loadedCase && ![exampleID isEqualToString:_loadedCase]))
        [self showSelectedProcedure];
}

- (BOOL)prepareSelectedExample {
    if (_window.attachedSheet || _sheet || _resectionSheet || _scanTask || _localScanTitle) return NO;
    // The control's selection can change before AppKit delivers its change action.
    [self refreshLibrarySelection];
    return _scan && _loadedCase.length;
}

- (NSString*)loadedExampleTitle {
    const NSUInteger index = _loadedCase ? [referenceCaseIDs() indexOfObject:_loadedCase] : NSNotFound;
    return index == NSNotFound ? _selected[@"name"] : referenceCaseTitles()[index];
}

- (void)showSelectedProcedure {
    if (_sheet || _resectionSheet) return;
    _selected = [self selectedProcedure];
    NSString* exampleID = [self exampleIDForProcedure:_selected];
    const BOOL meningioma = [_selected[@"case"] isEqualToString:@"meningioma"];
    const BOOL useReference = meningioma && _hasReferenceCases;
    _casePicker.hidden = !useReference;
    _previewTitle.hidden = useReference;
    _resectionURL = nil;
    _rimPassURL = nil;
    _firstRimURL = nil;
    if (useReference && exampleID) {
        _resectionURL = referenceReview(exampleID);
        _rimPassURL = referenceAsset(exampleID, @"rim-4k", @"mp4");
        _firstRimURL = referenceAsset(exampleID, @"rim-first-4k", @"mp4");
    } else if (meningioma && !useReference) {
        _resectionURL = [NSBundle.mainBundle URLForResource:@"meningioma-resection" withExtension:@"mp4"];
    }
    _playResection.title = useReference ? @"Review resection" : @"Play 3D resection";
    _preview.hidden = exampleID == nil;
    _playResection.hidden = _resectionURL == nil;
    [self loadExample:exampleID];
    _playResection.enabled = _scan && _resectionURL;

    auto* content = [NSMutableAttributedString new];
    if (_selected) {
        paragraph(content, _groupNames[_selected[@"group"]], 13, NSFontWeightSemibold, accent(), 8);
        paragraph(content, _selected[@"name"], 31, NSFontWeightSemibold, ink(), 13);
        paragraph(content, _selected[@"purpose"], 16, NSFontWeightRegular, ink(), 23);
        NSArray* headings = @[@"Before", @"What the procedure changes", @"What to review"];
        NSArray* fields = @[@"before", @"change", @"review"];
        for (NSUInteger i = 0; i < fields.count; ++i) {
            NSString* value = _selected[fields[i]];
            if (useReference && i == 0) {
                value = _scan ? nsString(_scan->notes().overview) : @"The preoperative MRI is unavailable.";
            }
            paragraph(content, headings[i], 14, NSFontWeightSemibold, ink(), 3);
            paragraph(content, value, 14, NSFontWeightRegular, muted(), 16);
        }
    } else {
        paragraph(content, @"No matching procedures", 26, NSFontWeightSemibold, ink(), 10);
        paragraph(content, @"Try another name or abbreviation, or choose a different specialty.", 14, NSFontWeightRegular, muted(), 12);
    }
    [self layoutViews];
    [_detail.textStorage setAttributedString:content];
    [_detail.layoutManager ensureLayoutForTextContainer:_detail.textContainer];
    [_detailScroll.contentView scrollToPoint:NSZeroPoint];
    [_detailScroll reflectScrolledClipView:_detailScroll.contentView];
}

- (void)loadExample:(NSString*)caseID {
    if ([_loadedCase isEqualToString:caseID]) return;
    _thumbnail.hidden = YES;
    [_thumbnail clearScan];
    _inspect.enabled = NO;
    _playResection.enabled = NO;
    _scan.reset();
    _loadedCase = nil;
    if (!caseID.length) {
        _previewMeasure.stringValue = @"";
        return;
    }
    _previewMeasure.stringValue = @"Loading MRI…";
    const auto* resources = NSBundle.mainBundle.resourcePath.fileSystemRepresentation;
    std::filesystem::path directory = std::filesystem::path(resources) / "case";
    if ([caseID isEqualToString:@"schwannoma"]) directory /= "schwannoma";
    if ([referenceCaseIDs() containsObject:caseID]) {
        directory = std::filesystem::path(resources) / "reference-cases" / caseID.UTF8String / "case.lfcase";
    }
    try {
        _scan = std::make_unique<CaseData>(directory);
        const auto preview = _scan->scanImage(Plane::Axial, _scan->findingSlice(Plane::Axial), false);
        [_thumbnail setScan:preview plane:Plane::Axial];
        _thumbnail.accessibilityLabel = @"Axial source MRI";
        lf_bytes_drop(preview.rgba);
        _loadedCase = caseID;
        _previewMeasure.stringValue = [NSString stringWithFormat:@"Tumor label · %.2f mL", _scan->volume().finding_volume_ml];
        _inspect.enabled = YES;
        _thumbnail.hidden = NO;
    } catch (const std::exception& error) {
        NSLog(@"LupaFrame example scan: %s", error.what());
        _scan.reset();
        _previewMeasure.stringValue = @"Example MRI unavailable";
    }
}

- (void)playResection:(id)sender {
    (void)sender;
    if ([self prepareSelectedExample]) [self openResectionWithPlane:-1 slice:0 outline:YES];
}

- (void)reviewResectionFromMRI:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_caseReview.canPresent) return;
    const NSInteger plane = _planes.selectedSegment;
    const NSInteger slice = _slider.integerValue;
    const BOOL outline = _outline.state == NSControlStateValueOn;
    [self dismissMRIWithResponse:NSModalResponseOK];
    [self openResectionWithPlane:plane slice:slice outline:outline];
}

- (void)restoreScanPlane:(NSInteger)plane slice:(NSInteger)slice outline:(BOOL)outline {
    _planes.selectedSegment = plane;
    [self changePlane:nil];
    _slider.integerValue = slice;
    _outline.state = outline ? NSControlStateValueOn : NSControlStateValueOff;
    [self updateSlice:nil];
}

- (void)openResectionWithPlane:(NSInteger)plane slice:(NSInteger)slice outline:(BOOL)outline {
    if (!_resectionURL || !_scan || _resectionSheet || _sheet || _scanTask) return;
    auto* review = [[LFContourReview alloc] initWithScan:*_scan example:YES];
    if (!review.canPresent) {
        [self inspectMRI:nil];
        return;
    }
    _filmReview = review;
    const NSSize available = _window.contentView.bounds.size;
    const CGFloat width = std::min({1024.0, available.width - 34.0, (available.height - 42.0) * 16.0 / 9.0});
    const CGFloat height = width * 9.0 / 16.0 + 48.0;
    _resectionSheet = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, width, height)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    _resectionSheet.releasedWhenClosed = NO;
    _resectionSheet.appearance = _window.appearance;
    const BOOL registered = _loadedCase && [referenceCaseIDs() containsObject:_loadedCase];
    _resectionSheet.title = [self loadedExampleTitle];
    auto* content = _resectionSheet.contentView;
    background(content, 0x151c20);

    _resectionPlayer = [AVPlayer playerWithURL:_resectionURL];
    _reviewFilm = [[AVPlayerView alloc] initWithFrame:NSMakeRect(0, 48, width, height - 48)];
    _reviewFilm.player = _resectionPlayer;
    _reviewFilm.controlsStyle = AVPlayerViewControlsStyleInline;
    _reviewFilm.accessibilityLabel = @"Meningioma resection video";
    [content addSubview:_reviewFilm];

    NSString* description = registered ? @"Registered MRI · Modeled procedure"
                                       : @"Published MRI anatomy · Illustrative tumor debulking";
    auto* scope = label(description, 12, muted());
    const BOOL fromMRI = plane >= 0;
    const CGFloat closeWidth = fromMRI ? 108 : 76;
    const CGFloat closeX = width - closeWidth - 15;
    const CGFloat mriButtonWidth = _scan ? 106 : 0;
    const CGFloat mriButtonX = closeX - 16 - mriButtonWidth;
    const CGFloat clipsWidth = 185;
    const CGFloat clipsRight = mriButtonX - 12;
    const BOOL hasAlternateClips = _firstRimURL || _rimPassURL;
    const CGFloat chaptersRight = clipsRight - (hasAlternateClips ? clipsWidth + 12 : 0);
    const CGFloat chaptersX = chaptersRight - 120;
    scope.frame = NSMakeRect(17, 14, chaptersX - 31, 20);
    [content addSubview:scope];
    _reviewChapters = [[NSPopUpButton alloc] initWithFrame:
        NSMakeRect(chaptersX, 9, 120, 29) pullsDown:YES];
    [_reviewChapters setAccessibilityLabel:@"Chapters"];
    [content addSubview:_reviewChapters];
    if (hasAlternateClips) {
        auto* clips = [[NSPopUpButton alloc] initWithFrame:
            NSMakeRect(clipsRight - clipsWidth, 9, clipsWidth, 29) pullsDown:NO];
        [clips setAccessibilityLabel:@"ReMIND-017 review clips"];
        void (^addClip)(NSString*, NSURL*) = ^(NSString* title, NSURL* url) {
            if (!url) return;
            NSMenuItem* choice = [clips.menu addItemWithTitle:title action:@selector(changeReviewClip:) keyEquivalent:@""];
            choice.target = self;
            choice.representedObject = url;
        };
        addClip(@"Full review", _resectionURL);
        addClip(@"First rim lift (4K)", _firstRimURL);
        addClip(@"Extended rim pass (4K)", _rimPassURL);
        [clips selectItemAtIndex:0];
        [content addSubview:clips];
    }
    NSButton* showMRI = nil;
    if (_scan) {
        showMRI = [NSButton buttonWithTitle:@"Show MRI" target:self action:@selector(toggleReviewMRI:)];
        showMRI.frame = NSMakeRect(mriButtonX, 9, mriButtonWidth, 29);
        showMRI.accessibilityLabel = @"Show preoperative MRI";
        [content addSubview:showMRI];
    }
    auto* close = [NSButton buttonWithTitle:(fromMRI ? @"Back to MRI" : @"Done") target:self
        action:(fromMRI ? @selector(returnToMRI:) : @selector(closeResection:))];
    close.keyEquivalent = @"\e";
    close.frame = NSMakeRect(closeX, 9, closeWidth, 28);
    [content addSubview:close];
    [_window beginSheet:_resectionSheet completionHandler:nil];
    if (showMRI && fromMRI) {
        [self toggleReviewMRI:showMRI];
        [self restoreScanPlane:plane slice:slice outline:outline];
    }
    NSString* openingChapter = nil;
    if (fromMRI && [_loadedCase isEqualToString:@"remind-017"]) openingChapter = @"Internal debulking";
    if (fromMRI && [_loadedCase isEqualToString:@"sub-olf01"]) openingChapter = @"Modeled exposure and debulking";
    [self loadReviewChapters:(registered ? _resectionPlayer.currentItem : nil)
                      startingAt:openingChapter];
    if (!openingChapter) [_resectionPlayer play];
}

- (void)toggleReviewMRI:(NSButton*)sender {
    auto* content = _resectionSheet.contentView;
    const CGFloat width = NSWidth(content.bounds);
    const CGFloat stageHeight = NSHeight(content.bounds) - 48;
    const CGFloat panelWidth = std::min(346.0, width * 0.39);
    if (!_reviewMRI) {
        _reviewMRI = [[NSView alloc] initWithFrame:NSMakeRect(width - panelWidth, 48, panelWidth, stageHeight)];
        background(_reviewMRI, 0x192226);
        auto* title = label(@"Preoperative MRI", 17, ink(), NSFontWeightSemibold);
        title.frame = NSMakeRect(14, stageHeight - 37, panelWidth - 28, 25);
        [_reviewMRI addSubview:title];
        [self addScanControlsTo:_reviewMRI compact:YES];
        [content addSubview:_reviewMRI];
        [self changePlane:nil];
    } else {
        _reviewMRI.hidden = !_reviewMRI.hidden;
    }
    const BOOL visible = !_reviewMRI.hidden;
    _reviewFilm.frame = NSMakeRect(0, 48, width - (visible ? panelWidth : 0), stageHeight);
    sender.title = visible ? @"Hide MRI" : @"Show MRI";
    sender.accessibilityLabel = visible ? @"Hide preoperative MRI" : @"Show preoperative MRI";
}

- (void)loadReviewChapters:(AVPlayerItem*)item startingAt:(NSString*)openingChapter {
    [_reviewChapters removeAllItems];
    [_reviewChapters addItemWithTitle:@"Chapters"];
    _reviewChapters.hidden = YES;
    if (!item) return;

    __weak LupaProcedureLibrary* weakSelf = self;
    void (^showChapters)(NSArray<AVTimedMetadataGroup*>*) = ^(NSArray<AVTimedMetadataGroup*>* groups) {
        dispatch_async(dispatch_get_main_queue(), ^{
            LupaProcedureLibrary* owner = weakSelf;
            if (!owner || owner->_resectionPlayer.currentItem != item) return;
            NSPopUpButton* control = owner->_reviewChapters;
            NSMenuItem* opening = nil;
            for (AVTimedMetadataGroup* group in groups) {
                NSArray<AVMetadataItem*>* titles = [AVMetadataItem metadataItemsFromArray:group.items
                    filteredByIdentifier:AVMetadataCommonIdentifierTitle];
                NSString* title = titles.firstObject.stringValue;
                const CMTime start = group.timeRange.start;
                if (!title.length || !CMTIME_IS_NUMERIC(start)) continue;
                const double seconds = CMTimeGetSeconds(start);
                if (!std::isfinite(seconds) || seconds < 0) continue;
                const long long wholeSeconds = static_cast<long long>(seconds);
                NSString* label = [NSString stringWithFormat:@"%@ · %02lld:%02lld",
                    title, wholeSeconds / 60, wholeSeconds % 60];
                NSMenuItem* chapter = [control.menu addItemWithTitle:label
                                                            action:@selector(jumpToReviewChapter:) keyEquivalent:@""];
                chapter.target = owner;
                chapter.representedObject = [NSValue valueWithCMTime:start];
                if ([title isEqualToString:openingChapter]) opening = chapter;
            }
            control.hidden = control.numberOfItems <= 1;
            if (opening) [owner jumpToReviewChapter:opening];
            else if (openingChapter) [owner->_resectionPlayer play];
        });
    };

    if (@available(macOS 12.0, *)) {
        [item.asset loadChapterMetadataGroupsBestMatchingPreferredLanguages:@[@"en"]
            completionHandler:^(NSArray<AVTimedMetadataGroup*>* groups, NSError*) {
                showChapters(groups);
            }];
    } else {
        // The async chapter API is unavailable on macOS 11.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            showChapters([item.asset chapterMetadataGroupsBestMatchingPreferredLanguages:@[@"en"]]);
        });
#pragma clang diagnostic pop
    }
}

- (void)jumpToReviewChapter:(NSMenuItem*)sender {
    const CMTime start = [sender.representedObject CMTimeValue];
    [_resectionPlayer.currentItem cancelPendingSeeks];
    [_resectionPlayer seekToTime:start toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero];
    [_resectionPlayer play];
}

- (void)changeReviewClip:(NSMenuItem*)sender {
    NSURL* clip = sender.representedObject;
    if (!clip || !_resectionPlayer) return;
    AVPlayerItem* item = [AVPlayerItem playerItemWithURL:clip];
    [_resectionPlayer replaceCurrentItemWithPlayerItem:item];
    [self loadReviewChapters:([clip isEqual:_resectionURL] ? item : nil) startingAt:nil];
    [_resectionPlayer play];
}

- (void)returnToMRI:(id)sender {
    (void)sender;
    const NSInteger plane = _planes.selectedSegment;
    const NSInteger slice = _slider.integerValue;
    const BOOL outline = _outline.state == NSControlStateValueOn;
    [self dismissResection];
    [self inspectMRI:nil];
    if (_sheet) [self restoreScanPlane:plane slice:slice outline:outline];
}

- (void)closeResection:(id)sender {
    (void)sender;
    [self dismissResection];
    [self refreshLibrarySelection];
}

- (void)dismissResection {
    [_resectionPlayer pause];
    [_window endSheet:_resectionSheet];
    if (_reviewMRI) [self clearScanControls];
    _reviewMRI = nil;
    _reviewFilm = nil;
    _reviewChapters = nil;
    _resectionPlayer = nil;
    _resectionSheet = nil;
    _filmReview = nil;
}

- (void)showScanMessage:(NSString*)heading details:(NSString*)details {
    auto* alert = [NSAlert new];
    alert.messageText = heading;
    alert.informativeText = details;
    [alert beginSheetModalForWindow:_window completionHandler:nil];
}

- (void)showStudyError:(NSString*)heading details:(NSString*)details retry:(void (^)(void))retry {
    if (!retry) {
        [self showScanMessage:heading details:details];
        return;
    }
    auto* alert = [NSAlert new];
    alert.messageText = heading;
    alert.informativeText = details;
    [alert addButtonWithTitle:@"Choose series again"];
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    [alert beginSheetModalForWindow:_window completionHandler:^(NSModalResponse choice) {
        if (choice == NSAlertFirstButtonReturn) retry();
    }];
}

- (void)openLocalScan:(id)sender {
    (void)sender;
    if (_window.attachedSheet || _scanTask) return;
    auto* panel = [NSOpenPanel openPanel];
    panel.title = @"Inspect a prepared case";
    panel.message = @"Choose a .lfcase file containing a prepared scan and its matching label.";
    panel.allowsMultipleSelection = NO;
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
        if (response != NSModalResponseOK) return;
        const auto url = panel.URL;
        if (![url.pathExtension.lowercaseString isEqualToString:@"lfcase"]) {
            [self showScanMessage:@"Choose a prepared case" details:@"Select a file ending in .lfcase."];
            return;
        }
        [self inspectCaseFile:url];
    }];
}

- (void)inspectCaseFile:(NSURL*)url {
    try {
        auto local = std::make_unique<CaseData>(url.fileSystemRepresentation);
        if (!local->checkAlignment()) {
            [self showScanMessage:@"Case could not be opened" details:@"The scan and label do not align."];
            return;
        }
        _savedReferenceScan = std::move(_scan);
        _scan = std::move(local);
        _localScanTitle = url.URLByDeletingPathExtension.lastPathComponent;
        [self inspectMRI:nil];
    } catch (const std::exception& error) {
        [self showScanMessage:@"Case could not be opened"
            details:[NSString stringWithUTF8String:error.what()] ?: @"Check that the selected file is a complete LupaFrame case."];
    }
}

- (void)findPacsSeries:(id)sender {
    (void)sender;
    if (_window.attachedSheet || _scanTask) return;
    NSURL* helper = scanTool(@"lupa-check-pacs");
    if (![NSFileManager.defaultManager isExecutableFileAtPath:helper.path]) {
        [self showScanMessage:@"PACS access unavailable" details:@"This build does not include the DICOMweb connection tool."];
        return;
    }
    [self showPacsSearch:helper base:_pacsEndpoint ?: @"" identifier:@"" byAccession:YES];
}

- (void)showPacsSearch:(NSURL*)helper base:(NSString*)previousBase
          identifier:(NSString*)previousIdentifier byAccession:(BOOL)previousAccession {
    auto* alert = [NSAlert new];
    alert.messageText = @"Open a study from PACS";
    alert.informativeText = @"Use the accession number from the imaging order or the Study Instance UID from PACS.";
    [alert addButtonWithTitle:@"Find study"];
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    constexpr CGFloat formWidth = 390;
    auto* form = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, formWidth, 201)];
    auto* endpoint = [NSTextField textFieldWithString:previousBase];
    auto* identifier = [NSTextField textFieldWithString:previousIdentifier];
    auto* token = [NSSecureTextField new];
    identifier.placeholderString = @"From the imaging order or study details";
    auto* searchBy = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 97, formWidth, 25) pullsDown:NO];
    [searchBy addItemsWithTitles:@[@"Accession number", @"Study Instance UID"]];
    [searchBy selectItemAtIndex:previousAccession ? 0 : 1];
    searchBy.accessibilityLabel = @"Search by";
    auto* method = [NSTextField labelWithString:@"Search by"];
    method.frame = NSMakeRect(0, 123, formWidth, 18);
    [form addSubview:method];
    [form addSubview:searchBy];
    NSArray<NSTextField*>* inputs = @[endpoint, identifier, token];
    NSArray<NSString*>* labels = @[@"DICOMweb base URL", @"Study identifier", @"Bearer token (if required by PACS)"];
    constexpr std::array<CGFloat, 3> positions{151, 51, 2};
    endpoint.placeholderString = @"https://pacs.example.org/dicomweb";
    for (NSUInteger row = 0; row < inputs.count; ++row) {
        const CGFloat y = positions[row];
        auto* caption = [NSTextField labelWithString:labels[row]];
        caption.frame = NSMakeRect(0, y + 26, formWidth, 18);
        inputs[row].frame = NSMakeRect(0, y, formWidth, 23);
        inputs[row].accessibilityLabel = labels[row];
        [form addSubview:caption];
        [form addSubview:inputs[row]];
    }
    endpoint.nextKeyView = searchBy;
    searchBy.nextKeyView = identifier;
    identifier.nextKeyView = token;
    alert.accessoryView = form;
    alert.window.initialFirstResponder = previousBase.length ? identifier : endpoint;
    [alert beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
        if (response != NSAlertFirstButtonReturn) return;
        NSCharacterSet* spaces = NSCharacterSet.whitespaceAndNewlineCharacterSet;
        NSString* base = [endpoint.stringValue stringByTrimmingCharactersInSet:spaces];
        NSString* value = [identifier.stringValue stringByTrimmingCharactersInSet:spaces];
        const BOOL accession = searchBy.indexOfSelectedItem == 0;
        NSString* credential = token.stringValue;
        token.stringValue = @"";
        [self runScanTool:helper arguments:@[@"find-study", base, accession ? @"accession" : @"uid", value]
          token:credential activity:@"Finding study…"
          completion:^(BOOL success, NSData* data) {
            id result = success ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nullptr] : nil;
            NSDictionary* match = [result isKindOfClass:NSDictionary.class] ? result : nil;
            NSArray* list = match[@"series"];
            NSDictionary* study = match[@"study"];
            if (![list isKindOfClass:NSArray.class] || ![study isKindOfClass:NSDictionary.class] ||
                ![study[@"uid"] isKindOfClass:NSString.class] || !list.count) {
                auto* retry = [NSAlert new];
                retry.messageText = @"Study could not be opened";
                if (!success) retry.informativeText = [self scanToolDetails:data];
                else if ([list isKindOfClass:NSArray.class] && !list.count)
                    retry.informativeText = @"The PACS returned no series. Check the study and your access permissions.";
                else retry.informativeText = @"The connection tool returned an unreadable series list.";
                [retry addButtonWithTitle:@"Edit search…"];
                [retry addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
                [retry beginSheetModalForWindow:self->_window completionHandler:^(NSModalResponse choice) {
                    if (choice == NSAlertFirstButtonReturn)
                        [self showPacsSearch:helper base:base identifier:value byAccession:accession];
                }];
                return;
            }
            self->_pacsEndpoint = base;
            [self choosePacsSeries:list helper:helper base:base study:study token:credential preferred:nil];
        }];
    }];
}

- (NSString*)scanToolDetails:(NSData*)data {
    NSString* details = [[[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding]
        stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return details.length ? details : @"The scan tool ended without a result.";
}

- (void)runScanTool:(NSURL*)helper arguments:(NSArray<NSString*>*)arguments token:(NSString*)credential
       activity:(NSString*)activity completion:(void (^)(BOOL, NSData*))completion {
    if (_scanTask) return;
    auto* task = [NSTask new];
    task.executableURL = helper;
    task.arguments = arguments;
    NSMutableDictionary<NSString*, NSString*>* environment =
        [NSProcessInfo.processInfo.environment mutableCopy];
    if (credential) environment[@"LUPAFRAME_DICOMWEB_TOKEN"] = credential;
    else [environment removeObjectForKey:@"LUPAFRAME_DICOMWEB_TOKEN"];
    task.environment = environment;
    auto* output = [NSPipe pipe];
    task.standardOutput = output;
    task.standardError = output;
    if (![task launchAndReturnError:nullptr]) {
        completion(NO, [@"The scan tool could not start. Check the LupaFrame installation." dataUsingEncoding:NSUTF8StringEncoding]);
        return;
    }
    _scanTask = task;
    _pacsSearch.enabled = NO;
    _scanSources.enabled = NO;
    if (credential) _pacsSearch.title = activity;
    else [_scanSources itemAtIndex:0].title = activity;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        NSData* data = [output.fileHandleForReading readDataToEndOfFile];
        [task waitUntilExit];
        const BOOL success = task.terminationReason == NSTaskTerminationReasonExit && task.terminationStatus == 0;
        dispatch_async(dispatch_get_main_queue(), ^{
            self->_scanTask = nil;
            self->_pacsSearch.enabled = YES;
            self->_pacsSearch.title = @"Open from PACS…";
            self->_scanSources.enabled = YES;
            [self->_scanSources itemAtIndex:0].title = @"Open local scan";
            completion(success, data);
        });
    });
}

- (void)choosePacsStudy:(NSArray*)series helper:(NSURL*)helper base:(NSString*)base
                   study:(NSDictionary<NSString*, NSString*>*)study token:(NSString*)credential preferred:(NSString*)preferred {
    auto* images = [NSMutableArray<NSDictionary*> new];
    auto* masks = [NSMutableArray<NSDictionary*> new];
    for (NSDictionary* row in series) {
        if (![row isKindOfClass:NSDictionary.class] || ![row[@"uid"] isKindOfClass:NSString.class]) continue;
        if ([row[@"modality"] isEqual:@"MR"]) [images addObject:row];
        if ([row[@"modality"] isEqual:@"SEG"]) [masks addObject:row];
    }
    if (!images.count || !masks.count) {
        [self choosePacsSeries:series helper:helper base:base study:study token:credential preferred:nil];
        return;
    }
    auto* alert = [NSAlert new];
    alert.messageText = @"Choose series for the 3D case";
    alert.informativeText = @"Check the study against the imaging order. Select the MRI and both masks to review their alignment.";
    _scanContinue = [alert addButtonWithTitle:@"Retrieve and check"];
    [alert addButtonWithTitle:@"Back to study"].keyEquivalent = @"\e";
    constexpr CGFloat width = 510;
    auto* form = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, width, 267)];
    auto* identity = pacsStudyIdentity(study, width);
    identity.frameOrigin = NSMakePoint(0, 173);
    [form addSubview:identity];
    NSArray* captions = @[@"MRI series", @"Tumor DICOM SEG", @"Brain DICOM SEG"];
    auto* pickers = [NSMutableArray<NSPopUpButton*> new];
    for (NSUInteger index = 0; index < captions.count; ++index) {
        const CGFloat y = 112 - 55 * index;
        auto* caption = [NSTextField labelWithString:captions[index]];
        caption.frame = NSMakeRect(0, y + 27, width, 19);
        auto* picker = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, y, width, 26) pullsDown:NO];
        picker.accessibilityLabel = captions[index];
        NSArray<NSDictionary*>* rows = index == 0 ? images : masks;
        if (rows.count > 1) [picker addItemWithTitle:@"Select a series"];
        NSMenuItem* preferredItem = nil;
        for (NSDictionary* row in rows) {
            NSMenuItem* item = pacsSeriesItem(row);
            [picker.menu addItem:item];
            if (index == 0 && [row[@"uid"] isEqualToString:preferred]) preferredItem = item;
        }
        [picker selectItem:preferredItem ?: picker.itemArray.firstObject];
        picker.target = self;
        picker.action = @selector(updateScanSelection:);
        [pickers addObject:picker];
        [form addSubview:caption];
        [form addSubview:picker];
    }
    _scanChoices = pickers;
    [self updateScanSelection:pickers[0]];
    alert.accessoryView = form;
    [alert beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
        self->_scanChoices = nil;
        self->_scanContinue = nil;
        if (response == NSAlertSecondButtonReturn) {
            NSDictionary* mri = pickers[0].selectedItem.representedObject;
            [self choosePacsSeries:series helper:helper base:base study:study token:credential preferred:mri[@"uid"] ?: preferred];
            return;
        }
        if (response != NSAlertFirstButtonReturn) return;
        NSDictionary* mri = pickers[0].selectedItem.representedObject;
        NSDictionary* lesion = pickers[1].selectedItem.representedObject;
        NSDictionary* brain = pickers[2].selectedItem.representedObject;
        if (!(mri && lesion && brain)) return;
        NSURL* prepare = scanTool(@"lupa-prepare");
        if (![NSFileManager.defaultManager isExecutableFileAtPath:prepare.path]) {
            [self showScanMessage:@"Case preparation unavailable" details:@"This build does not include the scan preparation tool."];
            return;
        }
        auto download = newStudyDownload();
        if (!download) {
            [self showScanMessage:@"Temporary folder unavailable" details:@"Check local storage and permissions."];
            return;
        }
        NSURL* destination = [download->root URLByAppendingPathComponent:@"Study" isDirectory:YES];
        void (^retry)(void) = ^{
            [self choosePacsStudy:series helper:helper base:base study:study token:credential preferred:mri[@"uid"]];
        };
        [self runScanTool:helper arguments:@[@"retrieve-case", base, study[@"uid"], mri[@"uid"], lesion[@"uid"], brain[@"uid"], destination.path]
                    token:credential activity:@"Retrieving study…" completion:^(BOOL success, NSData* data) {
            if (!success) {
                [self showStudyError:@"Study could not be retrieved" details:[self scanToolDetails:data] retry:retry];
                return;
            }
            NSURL* objects = [destination URLByAppendingPathComponent:@"DICOM" isDirectory:YES];
            NSURL* scan = [objects URLByAppendingPathComponent:@"MRI" isDirectory:YES];
            NSURL* tumor = [objects URLByAppendingPathComponent:@"Tumor" isDirectory:YES];
            NSURL* cortex = [brain[@"uid"] isEqual:lesion[@"uid"]] ? tumor :
                [objects URLByAppendingPathComponent:@"Brain" isDirectory:YES];
            [self checkDicomSegments:scan lesion:tumor brain:cortex helper:prepare retaining:download retry:retry];
        }];
    }];
}

- (void)choosePacsSeries:(NSArray*)series helper:(NSURL*)helper base:(NSString*)base
                   study:(NSDictionary<NSString*, NSString*>*)study token:(NSString*)credential preferred:(NSString*)preferred {
    if (!series.count) {
        [self showScanMessage:@"No series found" details:@"Check the Study Instance UID and PACS permissions."];
        return;
    }
    auto* alert = [NSAlert new];
    const BOOL hasMRI = [series indexOfObjectPassingTest:^BOOL(id row, NSUInteger, BOOL*) {
        return [row isKindOfClass:NSDictionary.class] && [row[@"modality"] isEqual:@"MR"];
    }] != NSNotFound;
    const BOOL canPrepare = hasMRI && [series indexOfObjectPassingTest:^BOOL(id row, NSUInteger, BOOL*) {
        return [row isKindOfClass:NSDictionary.class] && [row[@"modality"] isEqual:@"SEG"];
    }] != NSNotFound;
    alert.messageText = @"Review PACS study";
    alert.informativeText = canPrepare ?
        @"Check the study against the imaging order. Review the MRI slices or prepare a 3D case from the supplied masks." : hasMRI ?
        @"Check the study against the imaging order. Open an MRI to review its slices." :
        @"Check the study against the imaging order before saving the selected series.";
    auto* mriPreview = hasMRI ? [alert addButtonWithTitle:@"Open MRI"] : nil;
    auto* confirm = [alert addButtonWithTitle:@"Save series…"];
    if (hasMRI) confirm.keyEquivalent = @"";
    if (canPrepare) [alert addButtonWithTitle:@"Prepare 3D case…"].keyEquivalent = @"";
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    constexpr CGFloat width = 510;
    auto* picker = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, width, 30) pullsDown:NO];
    picker.accessibilityLabel = @"DICOM series";
    NSMenuItem* preferredItem = nil;
    NSMenuItem* onlyMri = nil;
    NSUInteger mriCount = 0;
    for (NSDictionary* row in series) {
        if (![row isKindOfClass:NSDictionary.class] || ![row[@"uid"] isKindOfClass:NSString.class]) continue;
        NSMenuItem* item = pacsSeriesItem(row);
        [picker.menu addItem:item];
        if ([row[@"uid"] isEqualToString:preferred]) preferredItem = item;
        if ([row[@"modality"] isEqual:@"MR"]) {
            onlyMri = item;
            ++mriCount;
        }
    }
    if (!picker.numberOfItems) {
        [self showScanMessage:@"Series could not be displayed" details:@"The series list contains no identifiable series."];
        return;
    }
    if (picker.numberOfItems > 1) {
        [picker insertItemWithTitle:@"Select a series" atIndex:0];
    }
    [picker selectItem:preferredItem ?: (mriCount == 1 ? onlyMri : picker.itemArray.firstObject)];
    _scanContinue = confirm;
    _pacsMriPreview = mriPreview;
    picker.target = self;
    picker.action = @selector(updateScanSelection:);
    [self updateScanSelection:picker];
    auto* form = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, width, 131)];
    auto* identity = pacsStudyIdentity(study, width);
    identity.frameOrigin = NSMakePoint(0, 38);
    [form addSubview:identity];
    [form addSubview:picker];
    alert.accessoryView = form;
    [alert beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
        self->_scanContinue = nil;
        self->_pacsMriPreview = nil;
        NSDictionary* row = picker.selectedItem.representedObject;
        NSString* selected = row[@"uid"];
        const BOOL isMRI = [row[@"modality"] isEqual:@"MR"];
        if (canPrepare && response == NSAlertThirdButtonReturn) {
            [self choosePacsStudy:series helper:helper base:base study:study token:credential preferred:isMRI ? selected : nil];
            return;
        }
        if (!selected.length) return;
        if (hasMRI && response == NSAlertFirstButtonReturn && isMRI) {
            [self retrieveMri:row helper:helper base:base study:study token:credential retry:^{
                [self choosePacsSeries:series helper:helper base:base study:study token:credential preferred:selected];
            }];
            return;
        }
        if (response != (hasMRI ? NSAlertSecondButtonReturn : NSAlertFirstButtonReturn)) return;
        auto* destination = [NSSavePanel savePanel];
        destination.title = @"Save DICOM series";
        destination.message = @"Choose a new folder for the selected series.";
        destination.nameFieldStringValue = @"DICOM Series";
        destination.prompt = @"Save series";
        destination.canCreateDirectories = YES;
        [destination beginSheetModalForWindow:self->_window completionHandler:^(NSModalResponse choice) {
            if (choice != NSModalResponseOK) {
                [self choosePacsSeries:series helper:helper base:base study:study token:credential preferred:selected];
                return;
            }
            NSURL* folder = destination.URL;
            [self runScanTool:helper arguments:@[@"retrieve", base, study[@"uid"], selected, folder.path]
                  token:credential activity:@"Retrieving series…" completion:^(BOOL success, NSData* data) {
                if (!success) {
                    [self showScanMessage:@"Series could not be saved" details:[self scanToolDetails:data]];
                    return;
                }
                auto* finished = [NSAlert new];
                finished.messageText = @"DICOM series saved";
                finished.informativeText = [self scanToolDetails:data];
                [finished addButtonWithTitle:isMRI ? @"Prepare case…" : @"Choose another series…"];
                [finished addButtonWithTitle:@"Show in Finder"].keyEquivalent = @"";
                [finished addButtonWithTitle:@"Done"];
                [finished beginSheetModalForWindow:self->_window completionHandler:^(NSModalResponse result) {
                    if (result == NSAlertFirstButtonReturn) {
                        if (isMRI) [self chooseLabelsFor:[folder URLByAppendingPathComponent:@"DICOM" isDirectory:YES]];
                        else [self choosePacsSeries:series helper:helper base:base study:study token:credential preferred:nil];
                    }
                    if (result == NSAlertSecondButtonReturn)
                        [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[folder]];
                }];
            }];
        }];
    }];
}

- (void)updateScanSelection:(NSPopUpButton*)sender {
    if (_pacsMriPreview) {
        NSDictionary* row = sender.selectedItem.representedObject;
        _pacsMriPreview.enabled = [row[@"modality"] isEqual:@"MR"];
    }
    for (NSPopUpButton* picker in _scanChoices ?: @[sender]) {
        if (!picker.selectedItem.representedObject) {
            _scanContinue.enabled = NO;
            return;
        }
    }
    _scanContinue.enabled = !_requireDistinctSegments ||
        ![_scanChoices[0].selectedItem.representedObject isEqual:_scanChoices[1].selectedItem.representedObject];
}

- (void)retrieveMri:(NSDictionary*)row helper:(NSURL*)helper base:(NSString*)base
              study:(NSDictionary*)study token:(NSString*)credential retry:(void (^)(void))retry {
    auto download = newStudyDownload();
    if (!download) {
        [self showScanMessage:@"Temporary folder unavailable" details:@"Check local storage and permissions."];
        return;
    }
    NSURL* destination = [download->root URLByAppendingPathComponent:@"Study" isDirectory:YES];
    [self runScanTool:helper arguments:@[@"retrieve", base, study[@"uid"], row[@"uid"], destination.path]
          token:credential activity:@"Retrieving MRI…" completion:^(BOOL success, NSData* data) {
        if (!success) {
            [self showStudyError:@"MRI could not be retrieved" details:[self scanToolDetails:data] retry:retry];
            return;
        }
        NSURL* images = [destination URLByAppendingPathComponent:@"DICOM" isDirectory:YES];
        NSString* title = [row[@"description"] length] ? row[@"description"] : @"PACS MRI";
        auto* source = [NSMutableArray arrayWithObject:@"PACS DICOMweb"];
        if ([study[@"patient_id"] length]) [source addObject:[@"Patient ID " stringByAppendingString:study[@"patient_id"]]];
        if ([study[@"accession"] length]) [source addObject:[@"Accession " stringByAppendingString:study[@"accession"]]];
        [self prepareMriPreview:images title:title source:[source componentsJoinedByString:@" · "] retaining:download retry:retry];
    }];
}

- (void)chooseMriFolder:(id)sender {
    (void)sender;
    if (_window.attachedSheet || _scanTask) return;
    auto* panel = [NSOpenPanel openPanel];
    panel.title = @"Open DICOM MRI";
    panel.message = @"Choose a folder or ZIP containing one complete MRI series.";
    panel.canChooseFiles = YES;
    panel.canChooseDirectories = YES;
    panel.prompt = @"Open MRI";
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result != NSModalResponseOK) return;
        [self prepareMriPreview:panel.URL title:panel.URL.URLByDeletingPathExtension.lastPathComponent
                         source:@"Local DICOM" retaining:nullptr retry:^{ [self chooseMriFolder:nil]; }];
    }];
}

- (void)prepareMriPreview:(NSURL*)images title:(NSString*)title source:(NSString*)source
                retaining:(std::shared_ptr<StudyDownload>)download retry:(void (^)(void))retry {
    NSURL* helper = scanTool(@"lupa-prepare");
    if (![NSFileManager.defaultManager isExecutableFileAtPath:helper.path]) {
        [self showScanMessage:@"MRI preview unavailable" details:@"This build does not include the scan preparation tool."];
        return;
    }
    auto scratch = download ? download : newStudyDownload();
    if (!scratch) {
        [self showScanMessage:@"Temporary folder unavailable" details:@"Check local storage and permissions."];
        return;
    }
    NSURL* volume = [scratch->root URLByAppendingPathComponent:@"preview.lfmri.gz"];
    [self runScanTool:helper arguments:@[@"preview-mri", images.path, volume.path]
          token:nil activity:@"Opening MRI…" completion:^(BOOL success, NSData* data) {
        if (success) self->_mriPreview.reset(lf_mri_preview_open(volume.fileSystemRepresentation));
        (void)scratch; // Keep the retrieved DICOM and preview volume until the native reader opens it.
        if (!self->_mriPreview) {
            NSString* details = success ? @"The preview file could not be read." : [self scanToolDetails:data];
            [self showStudyError:@"MRI could not be opened" details:details retry:retry];
            return;
        }
        void (^backToStudy)(void) = download ? retry : (void (^)(void))nil;
        [self inspectMriWithTitle:title source:source backToStudy:backToStudy];
    }];
}

- (void)chooseDicomFolder:(id)sender {
    (void)sender;
    if (_window.attachedSheet || _scanTask) return;
    auto* panel = [NSOpenPanel openPanel];
    panel.title = @"Choose the MRI series";
    panel.message = @"Choose a DICOM folder or ZIP containing one complete MRI series.";
    panel.canChooseFiles = YES;
    panel.canChooseDirectories = YES;
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result == NSModalResponseOK) [self chooseLabelsFor:panel.URL];
    }];
}

- (void)chooseLabelsFor:(NSURL*)series {
    NSURL* helper = scanTool(@"lupa-prepare");
    if (![NSFileManager.defaultManager isExecutableFileAtPath:helper.path]) {
        [self showScanMessage:@"Case preparation unavailable" details:@"This build does not include the scan preparation tool."];
        return;
    }
    auto* alert = [NSAlert new];
    alert.messageText = @"Choose the scan labels";
    alert.informativeText = @"Use DICOM SEG for brain and tumor masks, or an RT Structure Set with a NIfTI brain mask.";
    [alert addButtonWithTitle:@"DICOM SEG…"];
    [alert addButtonWithTitle:@"RT Structure Set…"];
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    [alert beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result == NSAlertFirstButtonReturn) [self chooseDicomSegFor:series helper:helper];
        if (result == NSAlertSecondButtonReturn) [self chooseStructureSetFor:series helper:helper];
    }];
}

- (void)chooseSegFileNear:(NSURL*)source title:(NSString*)title completion:(void (^)(NSURL*))completion {
    auto* panel = [NSOpenPanel openPanel];
    panel.title = title;
    panel.message = @"Choose the file, folder, or ZIP containing one binary DICOM segmentation.";
    panel.directoryURL = source.URLByDeletingLastPathComponent;
    panel.canChooseDirectories = YES;
    panel.prompt = @"Use segmentation";
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result == NSModalResponseOK) completion(panel.URL);
    }];
}

- (void)chooseDicomSegFor:(NSURL*)series helper:(NSURL*)helper {
    [self chooseSegFileNear:series title:@"Choose the tumor DICOM SEG" completion:^(NSURL* lesion) {
        [self chooseSegFileNear:lesion title:@"Choose the brain DICOM SEG" completion:^(NSURL* brain) {
            [self checkDicomSegments:series lesion:lesion brain:brain helper:helper retaining:nullptr retry:nil];
        }];
    }];
}

- (void)checkDicomSegments:(NSURL*)series lesion:(NSURL*)lesion brain:(NSURL*)brain helper:(NSURL*)helper
                 retaining:(std::shared_ptr<StudyDownload>)download retry:(void (^)(void))retry {
    [self runScanTool:helper arguments:@[@"list-dicom-seg", series.path, lesion.path, brain.path]
                token:nil activity:@"Checking DICOM labels…" completion:^(BOOL success, NSData* data) {
        if (!success) {
            [self showStudyError:@"Segmentations could not be matched" details:[self scanToolDetails:data] retry:retry];
            return;
        }
        id result = [NSJSONSerialization JSONObjectWithData:data options:0 error:nullptr];
        if (![result isKindOfClass:NSDictionary.class] || ![result[@"lesion"] isKindOfClass:NSArray.class]
            || ![result[@"brain"] isKindOfClass:NSArray.class]) {
            [self showStudyError:@"Segmentations could not be read" details:@"The tool returned an unreadable segment list." retry:retry];
            return;
        }
        if ([lesion isEqual:brain] && [result[@"lesion"] count] == 1) {
            [self showStudyError:@"Choose two distinct segments"
                         details:@"This source contains one segment. Choose a separate source for the brain or tumor." retry:retry];
            return;
        }
        [self chooseSegments:result series:series lesion:lesion brain:brain helper:helper retaining:download];
    }];
}

- (void)chooseSegments:(NSDictionary*)segments series:(NSURL*)series
                 lesion:(NSURL*)lesion brain:(NSURL*)brain helper:(NSURL*)helper retaining:(std::shared_ptr<StudyDownload>)download {
    auto* alert = [NSAlert new];
    alert.messageText = @"Confirm the source segments";
    const BOOL sameSeg = [lesion isEqual:brain];
    alert.informativeText = sameSeg ?
        @"Choose two different segments from this DICOM segmentation, one for each role." :
        @"Choose the supplied segment for each role. The names shown come from the DICOM files.";
    _scanContinue = [alert addButtonWithTitle:@"Choose destination…"];
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    auto* form = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 425, 113)];
    auto* pickers = [NSMutableArray<NSPopUpButton*> new];
    NSArray* keys = @[@"lesion", @"brain"];
    NSArray* labels = @[@"Tumor segment", @"Brain segment"];
    for (NSUInteger i = 0; i < keys.count; ++i) {
        NSArray* rows = segments[keys[i]];
        const CGFloat y = 60 - i * 55;
        auto* caption = [NSTextField labelWithString:labels[i]];
        caption.frame = NSMakeRect(0, y + 26, 425, 19);
        auto* picker = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, y, 425, 25) pullsDown:NO];
        picker.accessibilityLabel = labels[i];
        picker.target = self;
        picker.action = @selector(updateScanSelection:);
        if (rows.count != 1) [picker addItemWithTitle:@"Choose a segment"];
        for (NSDictionary* row in rows) {
            [picker addItemWithTitle:[NSString stringWithFormat:@"%@ · Segment %@", row[@"name"], row[@"number"]]];
            picker.lastItem.representedObject = row[@"number"];
        }
        [form addSubview:caption];
        [form addSubview:picker];
        [pickers addObject:picker];
    }
    _scanChoices = pickers;
    _requireDistinctSegments = sameSeg;
    [self updateScanSelection:pickers[0]];
    alert.accessoryView = form;
    [alert beginSheetModalForWindow:_window completionHandler:^(NSModalResponse response) {
        self->_scanContinue = nil;
        self->_scanChoices = nil;
        self->_requireDistinctSegments = NO;
        if (response != NSAlertFirstButtonReturn) return;
        NSString* target = pickers[0].selectedItem.representedObject;
        NSString* cortex = pickers[1].selectedItem.representedObject;
        if (!target || !cortex || (sameSeg && [target isEqual:cortex])) return;
        [self saveImportedCaseNear:lesion helper:helper retaining:download arguments:^NSArray<NSString*>*(NSURL* output) {
            auto* args = @[@"import-dicom-seg", series.path, lesion.path, target, brain.path, cortex, output.path];
            return download ? [args arrayByAddingObject:@"--from-pacs"] : args;
        }];
    }];
}

- (void)chooseStructureSetFor:(NSURL*)series helper:(NSURL*)helper {
    auto* panel = [NSOpenPanel openPanel];
    panel.title = @"Choose the matching RT Structure Set";
    panel.message = @"Select the RTSTRUCT file exported with this MRI series.";
    panel.directoryURL = series.URLByDeletingLastPathComponent;
    panel.prompt = @"Check contours";
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result != NSModalResponseOK) return;
        NSURL* structure = panel.URL;
        [self runScanTool:helper arguments:@[@"list-rtstruct", series.path, structure.path]
                    token:nil activity:@"Checking scan and contours…" completion:^(BOOL success, NSData* data) {
            if (!success) {
                [self showScanMessage:@"Contours could not be matched" details:[self scanToolDetails:data]];
                return;
            }
            id regions = [NSJSONSerialization JSONObjectWithData:data options:0 error:nullptr];
            if (![regions isKindOfClass:NSArray.class] || ![regions count]) {
                [self showScanMessage:@"Contours could not be read" details:@"No matching regions were returned."];
                return;
            }
            [self chooseRegion:regions series:series structure:structure helper:helper];
        }];
    }];
}

- (void)chooseRegion:(NSArray<NSDictionary*>*)regions series:(NSURL*)series
            structure:(NSURL*)structure helper:(NSURL*)helper {
    auto* alert = [NSAlert new];
    alert.messageText = @"Select the tumor contour";
    alert.informativeText = @"The structure set refers to this MRI series. After choosing the tumor contour, select a brain mask aligned to the original MRI.";
    [alert addButtonWithTitle:@"Choose brain mask…"];
    [alert addButtonWithTitle:@"Cancel"].keyEquivalent = @"\e";
    auto* picker = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(0, 0, 440, 30) pullsDown:NO];
    picker.accessibilityLabel = @"Tumor contour";
    [picker addItemWithTitle:@"Choose a contour"];
    for (NSDictionary* region in regions) {
        NSString* title = [NSString stringWithFormat:@"%@ · ROI %@", region[@"name"], region[@"number"]];
        [picker addItemWithTitle:title];
        picker.itemArray.lastObject.representedObject = region[@"number"];
    }
    // A single matching contour still needs an explicit selection.
    alert.accessoryView = picker;
    [alert beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result != NSAlertFirstButtonReturn) return;
        NSString* region = picker.selectedItem.representedObject;
        if (!region) {
            [self chooseRegion:regions series:series structure:structure helper:helper];
            return;
        }
        auto* panel = [NSOpenPanel openPanel];
        panel.title = @"Choose a brain mask";
        panel.message = @"Select a NIfTI brain mask on the original MRI grid (.nii or .nii.gz).";
        panel.directoryURL = structure.URLByDeletingLastPathComponent;
        panel.prompt = @"Use brain mask";
        [panel beginSheetModalForWindow:self->_window completionHandler:^(NSModalResponse choice) {
            if (choice != NSModalResponseOK) {
                [self chooseRegion:regions series:series structure:structure helper:helper];
                return;
            }
            NSURL* brain = panel.URL;
            [self saveImportedCaseNear:structure helper:helper retaining:nullptr arguments:^NSArray<NSString*>*(NSURL* output) {
                return @[@"import-rtstruct", series.path, structure.path, region, output.path, brain.path];
            }];
        }];
    }];
}

- (void)saveImportedCaseNear:(NSURL*)source helper:(NSURL*)helper
                   retaining:(std::shared_ptr<StudyDownload>)download
                   arguments:(NSArray<NSString*>* (^)(NSURL*))arguments {
    auto* panel = [NSSavePanel savePanel];
    panel.title = @"Save and inspect the case";
    panel.message = @"Save the prepared case to an approved local folder. It contains the MRI and tumor outline.";
    panel.directoryURL = download ? [NSFileManager.defaultManager URLsForDirectory:NSDocumentDirectory
                                                                        inDomains:NSUserDomainMask].firstObject
                                  : source.URLByDeletingLastPathComponent;
    panel.nameFieldStringValue = @"MRI case.lfcase";
    panel.prompt = @"Save and inspect";
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result != NSModalResponseOK) return;
        NSURL* output = panel.URL;
        if (![output.pathExtension isEqualToString:@"lfcase"]) output = [output URLByAppendingPathExtension:@"lfcase"];
        [self runScanTool:helper arguments:arguments(output)
             token:nil activity:@"Preparing MRI case…" completion:^(BOOL success, NSData* data) {
            (void)download; // Retain the DICOM files through the import process.
            if (success) [self inspectCaseFile:output];
            else [self showScanMessage:@"Case could not be prepared" details:[self scanToolDetails:data]];
        }];
    }];
}

- (void)inspectSelectedExample:(id)sender {
    (void)sender;
    if ([self prepareSelectedExample]) [self inspectMRI:nil];
}

- (void)inspectMRI:(id)sender {
    (void)sender;
    if (!_scan || _sheet || _resectionSheet || _scanTask) return;
    NSString* caseTitle = _localScanTitle ?: [self loadedExampleTitle];
    [self inspectMriWithTitle:caseTitle source:nil backToStudy:nil];
}

- (void)addWorkbenchPanesTo:(NSView*)content {
    constexpr CGFloat margin = 22, gap = 14, bottom = 55, top = 151;
    const CGFloat width = NSWidth(content.bounds) - 2 * margin - gap;
    const CGFloat height = NSHeight(content.bounds) - top - bottom;
    const CGFloat mriWidth = std::floor(width * 0.54);
    const CGFloat findingWidth = width - mriWidth;
    auto* mriPane = [[NSView alloc] initWithFrame:NSMakeRect(margin, bottom, mriWidth, height)];
    _findingPane = [[NSView alloc] initWithFrame:NSMakeRect(margin + mriWidth + gap, bottom, findingWidth, height)];
    for (NSView* pane in @[mriPane, _findingPane]) {
        background(pane, 0xffffff, 9);
        pane.layer.borderWidth = 1;
        pane.layer.borderColor = color(0xd5dfd9).CGColor;
        [content addSubview:pane];
    }

    _mriPaneTitle = label(@"Source MRI", 16, workbenchInk(), NSFontWeightSemibold);
    _mriPaneTitle.frame = NSMakeRect(12, height - 35, mriWidth - 230, 22);
    _planes.frame = NSMakeRect(mriWidth - 214, height - 37, 203, 28);
    _slice.frame = NSMakeRect(1, 68, mriWidth - 2, height - 110);
    _outline.frame = NSMakeRect(11, 41, 131, 22);
    _slider.frame = NSMakeRect(145, 41, mriWidth - 157, 22);
    _sliceInfo.frame = NSMakeRect(12, 13, mriWidth - 166, 18);
    _sliceInfo.font = [NSFont monospacedDigitSystemFontOfSize:12 weight:NSFontWeightMedium];
    _sliceInfo.textColor = workbenchAccent();
    _focusButton.frame = NSMakeRect(mriWidth - 147, 7, 135, 29);
    for (NSView* view in @[_mriPaneTitle, _planes, _slice, _outline, _slider, _sliceInfo, _focusButton]) {
        [view removeFromSuperview];
        [mriPane addSubview:view];
    }

    _findingPaneTitle = label(@"3D finding", 16, workbenchInk(), NSFontWeightSemibold);
    _findingPaneTitle.frame = NSMakeRect(12, height - 35, findingWidth - 216, 22);
    [_findingPane addSubview:_findingPaneTitle];
    _findingPlaceholder = [[NSView alloc] initWithFrame:NSMakeRect(1, 1, findingWidth - 2, height - 43)];
    background(_findingPlaceholder, 0xf0f4ee, 7);
    const CGFloat bodyWidth = std::min(findingWidth - 38, 319.0);
    const CGFloat center = NSMidY(_findingPlaceholder.bounds);
    const CGFloat inset = (NSWidth(_findingPlaceholder.bounds) - bodyWidth) * 0.5;
    _findingState = label(@"", 21, workbenchInk(), NSFontWeightSemibold);
    _findingState.alignment = NSTextAlignmentCenter;
    _findingState.frame = NSMakeRect(inset, center + 35, bodyWidth, 29);
    _findingGuidance = [NSTextField wrappingLabelWithString:@""];
    _findingGuidance.textColor = workbenchMuted();
    _findingGuidance.font = [NSFont systemFontOfSize:14];
    _findingGuidance.alignment = NSTextAlignmentCenter;
    _findingGuidance.frame = NSMakeRect(inset, center - 17, bodyWidth, 49);
    _findingAction = [NSButton buttonWithTitle:@"" target:self action:nil];
    _findingAction.frame = NSMakeRect((findingWidth - 190) * 0.5, center - 58, 188, 31);
    _findingAction.bezelColor = workbenchAccent();
    for (NSView* view in @[_findingState, _findingGuidance, _findingAction]) [_findingPlaceholder addSubview:view];
    [_findingPane addSubview:_findingPlaceholder];
}

- (void)inspectMriWithTitle:(NSString*)caseTitle source:(NSString*)sourceDescription
                backToStudy:(void (^)(void))backToStudy {
    const BOOL preview = _mriPreview != nullptr;
    const CGFloat width = std::min(1050.0, _window.contentView.bounds.size.width - 40);
    const CGFloat height = std::min(720.0, _window.contentView.bounds.size.height + 20);
    _sheet = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, width, height)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    _sheet.releasedWhenClosed = NO;
    _sheet.title = caseTitle;
    _sheet.appearance = preview ? _window.appearance : [NSAppearance appearanceNamed:NSAppearanceNameAqua];
    auto* content = _sheet.contentView;
    background(content, preview ? 0x151c20 : 0xf8faf7);

    const BOOL hasTargets = !preview && _scan->targetCount() > 1;
    const BOOL lumbar = !preview && _scan->requiresLumbarNumbering();
    if (!preview) _caseReview = [[LFContourReview alloc] initWithScan:*_scan example:_localScanTitle == nil];
    NSURL* followupURL = !preview && !_localScanTitle && _loadedCase ?
        referenceAsset(_loadedCase, @"followup", @"lfmri.gz") : nil;
    auto* title = label(caseTitle, preview ? 23 : 29, preview ? ink() : workbenchInk(), NSFontWeightSemibold);
    title.frame = NSMakeRect(22, height - (preview ? 48 : 54), width - 44, preview ? 31 : 38);
    title.lineBreakMode = NSLineBreakByTruncatingTail;
    title.toolTip = caseTitle;
    [self addScanControlsTo:content compact:NO];
    auto* close = [NSButton buttonWithTitle:@"Done" target:self action:@selector(closeMRI:)];
    close.frame = NSMakeRect(width - 107, 15, 85, 30);
    close.keyEquivalent = @"\e";
    [content addSubview:title];
    [content addSubview:close];
    if (preview) {
        auto* source = label(sourceDescription, 12, accent(), NSFontWeightMedium);
        source.frame = NSMakeRect(22, height - 72, width - 44, 21);
        source.lineBreakMode = NSLineBreakByTruncatingTail;
        source.toolTip = sourceDescription;
        auto* info = label(@"MRI preview · Automatic contrast · No segmentation loaded", 12, muted());
        info.frame = NSMakeRect(22, 20, width - (backToStudy ? 275 : 142), 21);
        if (backToStudy) {
            auto* back = [NSButton buttonWithTitle:@"Back to study" target:self action:@selector(backFromMRI:)];
            back.frame = NSMakeRect(width - 244, 15, 128, 30);
            [content addSubview:back];
        }
        [content addSubview:source];
        [content addSubview:info];
        [self changePlane:nil];
        [_window beginSheet:_sheet completionHandler:^(NSModalResponse response) {
            if (response == NSModalResponseContinue && backToStudy) dispatch_async(dispatch_get_main_queue(), backToStudy);
        }];
        return;
    }
    [self addWorkbenchPanesTo:content];
    const auto notes = _scan->notes();
    _caseSummary = [NSTextField wrappingLabelWithString:@""];
    _caseSummary.font = [NSFont systemFontOfSize:13];
    _caseSummary.textColor = workbenchMuted();
    _caseSummary.maximumNumberOfLines = 3;
    _caseSummary.frame = NSMakeRect(22, height - 110, width - 369, 54);
    [content addSubview:_caseSummary];

    _showAnatomy = [NSButton buttonWithTitle:@"Show 3D" target:self action:@selector(toggleAnatomy:)];
    _showAnatomy.frame = NSMakeRect(width - 124, height - 142, 102, 29);
    _reviewContour = [NSButton buttonWithTitle:@"Review contour…" target:self action:@selector(reviewContour:)];
    _reviewContour.frame = NSMakeRect(width - 277, height - 142, 145, 29);
    [content addSubview:_showAnatomy];
    [content addSubview:_reviewContour];

    if (hasTargets) {
        _targetPicker = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(22, height - 142, 175, 29) pullsDown:NO];
        _targetPicker.target = self;
        _targetPicker.action = @selector(selectTarget:);
        populateTargetPicker(_targetPicker, *_scan);
        [content addSubview:_targetPicker];
    }
    if (lumbar) {
        _reviewNumbering = [NSButton buttonWithTitle:@"Review vertebral level…" target:self action:@selector(reviewNumbering:)];
        _reviewNumbering.frame = NSMakeRect(width - 630, height - 142, 176, 29);
        [content addSubview:_reviewNumbering];
    }
    if (_localScanTitle) {
        _matchCase = [NSButton buttonWithTitle:@"Match appointment…" target:self action:@selector(matchCase:)];
        _matchCase.frame = NSMakeRect(width - 446, height - 142, 161, 29);
        [content addSubview:_matchCase];
    }
    if (followupURL) {
        _compareFollowup = [NSButton buttonWithTitle:@"Compare follow-up" target:self action:@selector(toggleFollowup:)];
        _compareFollowup.frame = NSMakeRect(width - 446, height - 142, 161, 29);
        _compareFollowup.toolTip = @"Compare registered MRI at the same slice position";
        [content addSubview:_compareFollowup];
    }
    _contourReviewStatus = [NSTextField wrappingLabelWithString:@""];
    _contourReviewStatus.textColor = workbenchAccent();
    _contourReviewStatus.font = [NSFont systemFontOfSize:13 weight:NSFontWeightSemibold];
    _contourReviewStatus.alignment = NSTextAlignmentRight;
    _contourReviewStatus.frame = NSMakeRect(width - 320, height - 105, 298, 49);
    [content addSubview:_contourReviewStatus];

    const BOOL hasRegisteredReview = !_localScanTitle && _loadedCase && _resectionURL
        && [referenceCaseIDs() containsObject:_loadedCase];
    auto* attribution = [NSMutableAttributedString new];
    NSURL* sourceURL = notes.sourceUrl.len ? [NSURL URLWithString:nsString(notes.sourceUrl)] : nil;
    paragraph(attribution, nsString(notes.collection), 12, NSFontWeightMedium, workbenchAccent(), 0, sourceURL);
    auto* source = [[NSTextView alloc] initWithFrame:NSMakeRect(22, 20, width - (hasRegisteredReview ? 293 : 142), 19)];
    source.toolTip = nsString(notes.preparation);
    source.editable = NO;
    source.selectable = YES;
    source.drawsBackground = NO;
    source.textContainer.lineFragmentPadding = 0;
    source.textContainerInset = NSMakeSize(0, 0);
    source.linkTextAttributes = @{NSForegroundColorAttributeName: workbenchAccent(),
                                  NSUnderlineStyleAttributeName: @(NSUnderlineStyleSingle)};
    [source.textStorage setAttributedString:attribution];
    [content addSubview:source];

    if (hasRegisteredReview) {
        _reviewResection = [NSButton buttonWithTitle:@"Review resection" target:self action:@selector(reviewResectionFromMRI:)];
        _reviewResection.accessibilityLabel = @"Review resection with MRI";
        _reviewResection.frame = NSMakeRect(width - 265, 15, 145, 30);
        [content addSubview:_reviewResection];
    }
    if (_caseReview.rejected) _outline.state = NSControlStateValueOff;
    [self updateReviewControls];
    [self changePlane:nil];
    [_window beginSheet:_sheet completionHandler:nil];
}

- (void)selectTarget:(NSPopUpButton*)sender {
    if (!_scan || sender.indexOfSelectedItem < 0) return;
    const auto index = static_cast<unsigned>(sender.indexOfSelectedItem);
    if (index == _scan->selectedTarget()) return;
    if (_anatomyPanel) [self toggleAnatomy:nil];
    [_slice clearScan];
    _sliceInfo.stringValue = @"";
    try {
        if (!_scan->selectTarget(index) || !_scan->checkAlignment())
            throw std::runtime_error("The selected target could not be aligned to its source MRI.");
        _caseReview = [_caseReview reviewForSelectedTarget:*_scan];
        _outline.state = _caseReview.rejected ? NSControlStateValueOff : NSControlStateValueOn;
        _showAnatomy.title = @"Show 3D";
        [self updateReviewControls];
        [self changePlane:nil];
    } catch (const std::exception& error) {
        [self closeMRI:nil];
        [self showScanMessage:@"Target could not be opened" details:[NSString stringWithUTF8String:error.what()]];
    }
}

- (void)updateReviewControls {
    const BOOL matched = _caseReview.matchesAppointment;
    const BOOL approved = _caseReview.canPresent;
    if (_anatomyPanel && !approved) {
        [self closeAnatomy];
        _showAnatomy.title = @"Show 3D";
    }
    const BOOL rendererUnavailable = [_showAnatomy.title isEqual:@"3D unavailable"];
    _caseSummary.stringValue = _caseReview.sourceSummary;
    _caseSummary.toolTip = _caseSummary.stringValue;
    _contourReviewStatus.stringValue = _caseReview.status;
    _contourReviewStatus.toolTip = _contourReviewStatus.stringValue;
    _contourReviewStatus.textColor = approved ? workbenchAccent() : color(0x774308);
    _matchCase.title = matched ? @"Recheck appointment…" : @"Match appointment…";
    _matchCase.hidden = !matched;
    _showAnatomy.hidden = !_anatomyPanel;
    _showAnatomy.enabled = approved;
    _reviewResection.enabled = approved;
    _reviewContour.enabled = matched;
    _reviewContour.hidden = !matched || (!approved && !_followupSlice);
    _reviewNumbering.enabled = matched;
    _reviewNumbering.hidden = !matched;
    if (_anatomy && _caseReview.requiresLumbarNumbering)
        _anatomy.accessibilityLabel = [NSString stringWithFormat:@"Scan-derived lumbar spine and finding at %@",
            _caseReview.numberingLevel];
    _planes.enabled = _slider.enabled = _outline.enabled = _focusButton.enabled = matched;
    if (!matched) {
        [_slice clearScan];
        _sliceInfo.stringValue = @"";
    }
    _findingPlaceholder.hidden = _anatomyPanel || _followupSlice;
    if (_findingPlaceholder.hidden) return;
    _findingAction.hidden = NO;
    if (!matched) {
        _findingState.stringValue = @"Match this scan to the chart";
        _findingGuidance.stringValue = @"Confirm the case ID and MRI date to open the source MRI.";
        _findingAction.title = @"Match appointment…";
        _findingAction.action = @selector(matchCase:);
    } else if (!approved) {
        _findingState.stringValue = _caseReview.rejected ? @"Contour rejected" : @"Review required";
        if (_caseReview.rejected) {
            _findingGuidance.stringValue = @"For a new review, turn on Contour outline and check each MRI plane.";
        } else {
            _findingGuidance.stringValue = _caseReview.requiresLumbarNumbering
                ? @"Check the contour and confirm the vertebral level with two readers before opening 3D."
                : @"Check the outline in all three MRI planes and record the reviewed side to open 3D.";
        }
        _findingAction.title = @"Review contour…";
        _findingAction.action = @selector(reviewContour:);
    } else if (rendererUnavailable) {
        _findingState.stringValue = @"3D unavailable";
        _findingGuidance.stringValue = @"You can still inspect the source MRI.";
        _findingAction.hidden = YES;
    } else {
        _findingState.stringValue = @"Contour reviewed";
        _findingGuidance.stringValue = @"Open the finding in 3D. The source MRI stays in view.";
        _findingAction.title = @"Show 3D";
        _findingAction.action = @selector(toggleAnatomy:);
    }
}

- (void)refreshCaseReview {
    if (![_caseReview refresh]) return;
    if (_caseReview.rejected) _outline.state = NSControlStateValueOff;
    [self updateReviewControls];
    [self updateSlice:nil];
}

- (void)checkOpenReview:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if ([_filmReview refresh] && !_filmReview.canPresent) [self closeResection:nil];
}

- (void)applicationDidBecomeActive:(NSNotification*)notification {
    [self checkOpenReview:notification];
}

- (void)applicationWillTerminate:(NSNotification*)notification {
    (void)notification;
    [_reviewPoll invalidate];
}

- (void)matchCase:(id)sender {
    (void)sender;
    LFContourReview* review = _caseReview;
    [review clearAppointment];
    [self updateReviewControls];
    [review promptForAppointmentInWindow:_sheet completion:^(BOOL matched) {
        if (self->_caseReview != review) return;
        [self updateReviewControls];
        if (matched) {
            self->_outline.state = review.rejected ? NSControlStateValueOff : NSControlStateValueOn;
            [self changePlane:nil];
        }
    }];
}

- (void)reviewContour:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_caseReview.matchesAppointment) return;
    LFContourReview* review = _caseReview;
    [review promptForDecisionInWindow:_sheet completion:^(BOOL saved) {
        (void)saved;
        if (self->_caseReview != review) return;
        if (review.rejected) self->_outline.state = NSControlStateValueOff;
        [self updateReviewControls];
        [self updateSlice:nil];
    }];
}

- (void)reviewNumbering:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_scan || !_caseReview.matchesAppointment) return;
    LFContourReview* review = _caseReview;
    [review promptForNumberingInWindow:_sheet scan:*_scan completion:^{
        if (self->_caseReview != review) return;
        [self updateReviewControls];
        [self updateSlice:nil];
    }];
}

- (void)toggleAnatomy:(id)sender {
    (void)sender;
    (void)sender;
    if (!_anatomyPanel) {
        [self refreshCaseReview];
        if (!_caseReview.canPresent) return;
        [self changePlane:nil];
    }
    if (_followupSlice) [self closeFollowupComparison];
    const BOOL show = _anatomyPanel == nil;
    if (show) {
        const NSRect bounds = _findingPane.bounds;
        const CGFloat paneWidth = NSWidth(bounds);
        const CGFloat paneHeight = NSHeight(bounds);
        _anatomyPanel = [[NSView alloc] initWithFrame:bounds];
        _anatomyMode = [NSSegmentedControl segmentedControlWithLabels:@[@"Translucent", @"Linked slice"]
            trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(changeAnatomyMode:)];
        _anatomyMode.accessibilityLabel = @"3D anatomy mode";
        _anatomyMode.selectedSegment = 0;
        _anatomyMode.frame = NSMakeRect(paneWidth - 214, paneHeight - 37, 203, 28);
        auto* hint = label(@"Drag to rotate · Scroll to zoom", 12, workbenchMuted());
        hint.frame = NSMakeRect(12, 22, paneWidth - 168, 22);
        auto* scan = [NSButton buttonWithTitle:@"Finding → Scan" target:self action:@selector(findingToScan:)];
        scan.frame = NSMakeRect(paneWidth - 146, 16, 134, 31);
        scan.bezelColor = workbenchAccent();
        scan.accessibilityLabel = @"Finding to Scan";
        _anatomy = [[LibraryAnatomyView alloc] initWithFrame:NSMakeRect(1, 68, paneWidth - 2, paneHeight - 110)];
        _anatomy.accessibilityElement = YES;
        _anatomy.accessibilityRole = NSAccessibilityImageRole;
        _anatomy.accessibilityLabel = _caseReview.requiresLumbarNumbering
            ? [NSString stringWithFormat:@"Scan-derived lumbar spine and finding at %@", _caseReview.numberingLevel]
            : @"Translucent scan-derived brain and tumor";
        for (NSView* view in @[_anatomyMode, _anatomy, hint, scan]) [_anatomyPanel addSubview:view];
        [_findingPane addSubview:_anatomyPanel];
        try {
            [_anatomy showCase:*_scan];
        } catch (const std::exception&) {
            [self closeAnatomy];
            _showAnatomy.title = @"3D unavailable";
            [self updateReviewControls];
            return;
        }
    } else {
        [self closeAnatomy];
    }
    _showAnatomy.title = show ? @"Hide 3D" : @"Show 3D";
    [self updateReviewControls];
}

- (void)findingToScan:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_caseReview.canPresent || !_anatomyMode) return;
    _anatomyMode.selectedSegment = 1;
    [self changePlane:nil];
    [_sheet makeFirstResponder:_planes];
}

- (void)toggleFollowup:(id)sender {
    (void)sender;
    if (_followupSlice) {
        [self closeFollowupComparison];
        return;
    }
    if (!_followup) {
        NSURL* source = referenceAsset(_loadedCase, @"followup", @"lfmri.gz");
        if (source) _followup.reset(_scan->openFollowup(source.fileSystemRepresentation));
    }
    if (!_followup) {
        _compareFollowup.title = @"Follow-up unavailable";
        _compareFollowup.toolTip = @"The follow-up file could not be opened on this MRI grid.";
        _compareFollowup.enabled = NO;
        return;
    }
    if (_anatomyPanel) [self toggleAnatomy:nil];
    const NSRect bounds = _findingPane.bounds;
    NSRect frame = _slice.frame;
    frame.size.width = NSWidth(bounds) - 2;
    _followupSlice = [[LibraryScanView alloc] initWithFrame:frame];
    _followupSlice.accessibilityElement = YES;
    _followupSlice.accessibilityRole = NSAccessibilityImageRole;
    _mriPaneTitle.stringValue = @"Preoperative MRI";
    _findingPaneTitle.hidden = YES;
    NSString* timepoint = [NSString stringWithFormat:@"Follow-up MRI · %u days after surgery",
                           lf_followup_days(_followup.get())];
    _followupLabel = label(timepoint, 15, workbenchInk(), NSFontWeightSemibold);
    _followupLabel.frame = NSMakeRect(12, NSHeight(bounds) - 35, NSWidth(bounds) - 24, 22);
    _followupLabel.toolTip = @"Rigidly aligned to the preoperative MRI. Each scan uses its own display window.";
    for (NSView* view in @[_followupLabel, _followupSlice]) [_findingPane addSubview:view];
    [_followupSlice setFocused:_focused animated:NO];
    _compareFollowup.title = @"Hide follow-up";
    [self updateReviewControls];
    [self updateSlice:nil];
}

- (void)closeFollowupComparison {
    [_followupSlice setFocused:NO animated:NO];
    [_followupSlice removeFromSuperview];
    [_followupLabel removeFromSuperview];
    _followupSlice = nil;
    _followupLabel = nil;
    _mriPaneTitle.stringValue = @"Source MRI";
    _findingPaneTitle.hidden = NO;
    _compareFollowup.title = @"Compare follow-up";
    [self updateReviewControls];
    [self updateSlice:nil];
}

- (void)changeAnatomyMode:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_caseReview.canPresent) return;
    if (_anatomyMode.selectedSegment == 0) {
        [_anatomy showReveal:*_scan];
        _anatomy.accessibilityLabel = @"Translucent scan-derived brain and tumor";
    } else {
        [self updateSlice:nil];
    }
}

- (void)closeAnatomy {
    [_anatomy stop];
    [_anatomyPanel removeFromSuperview];
    _anatomyPanel = nil;
    _anatomy = nil;
    _anatomyMode = nil;
}

- (void)addScanControlsTo:(NSView*)content compact:(BOOL)compact {
    const CGFloat width = NSWidth(content.bounds);
    const CGFloat height = NSHeight(content.bounds);
    const CGFloat margin = compact ? 14 : 22;
    const CGFloat innerWidth = width - 2 * margin;
    const CGFloat identitySpace = _caseReview && !compact ? 38 : 0;
    _planes = [NSSegmentedControl segmentedControlWithLabels:planeLabels()
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(changePlane:)];
    _planes.frame = NSMakeRect(margin, height - (compact ? 72 : 109) - identitySpace, 245, 29);
    _planes.selectedSegment = 0;
    _planes.accessibilityLabel = @"Scan plane";

    _outline = [NSButton checkboxWithTitle:@"Contour outline" target:self action:@selector(updateSlice:)];
    _outline.frame = NSMakeRect(compact ? margin : 281, height - 106 - identitySpace, 155, 22);
    _outline.state = NSControlStateValueOn;
    _focusButton = [NSButton buttonWithTitle:compact ? @"Focus" : @"Focus on finding"
                                    target:self action:@selector(toggleFocus:)];
    _focusButton.frame = NSMakeRect(compact ? width - 107 : width - 321,
                                    height - 110 - identitySpace, compact ? 93 : 180, 29);
    _focusButton.accessibilityLabel = @"Focus on finding";
    _outline.hidden = _mriPreview != nullptr;
    _focusButton.hidden = _mriPreview != nullptr;
    _focused = NO;

    _slice = [[LibraryScanView alloc] initWithFrame:NSMakeRect(margin, compact ? 64 : 112,
                                                             innerWidth, height - (compact ? 182 : 230) - identitySpace)];
    _slice.accessibilityElement = YES;
    _slice.accessibilityRole = NSAccessibilityImageRole;
    _slider = [NSSlider sliderWithValue:0 minValue:0 maxValue:1 target:self action:@selector(updateSlice:)];
    _slider.continuous = YES;
    _slider.frame = NSMakeRect(margin, compact ? 36 : 82, innerWidth, 22);
    _slider.accessibilityLabel = @"MRI slice";
    _sliceInfo = label(@"", 12, accent(), NSFontWeightMedium);
    _sliceInfo.frame = NSMakeRect(margin, compact ? 12 : 58, innerWidth, 19);
    for (NSView* view in @[_planes, _outline, _focusButton, _slice, _slider, _sliceInfo])
        [content addSubview:view];
}

- (void)changePlane:(id)sender {
    (void)sender;
    const Plane plane = planes.at(_planes.selectedSegment);
    if (_mriPreview) {
        const auto geometry = lf_mri_preview_geometry(_mriPreview.get());
        const auto count = geometry.dimensions[CaseData::normal(plane)];
        _slider.maxValue = count - 1;
        _slider.integerValue = count / 2;
    } else {
        _slider.maxValue = _scan->sliceCount(plane) - 1;
        _slider.integerValue = _scan->findingSlice(plane);
    }
    [self updateSlice:nil];
}

- (void)updateSlice:(id)sender {
    (void)sender;
    if (_caseReview && !_caseReview.matchesAppointment) return;
    const NSInteger segment = _planes.selectedSegment;
    const Plane plane = planes.at(segment);
    const unsigned index = static_cast<unsigned>(_slider.integerValue);
    if (_mriPreview) {
        const auto image = lf_mri_preview_slice(_mriPreview.get(), static_cast<uint32_t>(plane), index);
        const auto geometry = lf_mri_preview_geometry(_mriPreview.get());
        [self displaySlice:image plane:plane index:index count:geometry.dimensions[CaseData::normal(plane)]
                           spacing:geometry.spacing_mm origin:geometry.ras_origin_mm];
        lf_bytes_drop(image.rgba);
        return;
    }
    const BOOL outline = _outline.state == NSControlStateValueOn;
    if (outline && index == _scan->findingSlice(plane) && !_followupSlice) [_caseReview inspectPlane:plane];
    const auto image = _followupSlice ? _scan->comparisonScan(_followup.get(), plane, index, true, outline)
                                       : _scan->scanImage(plane, index, outline);
    const auto& volume = _scan->volume();
    [self displaySlice:image plane:plane index:index count:_scan->sliceCount(plane)
                       spacing:volume.spacing_mm origin:volume.ras_origin_mm];
    if (_followupSlice) {
        const auto followup = _scan->comparisonScan(_followup.get(), plane, index, false, false);
        [_followupSlice setScan:followup plane:plane];
        lf_bytes_drop(followup.rgba);
        [_slice setAccessibilityLabel:[@"Preoperative MRI · " stringByAppendingString:_sliceInfo.stringValue]];
        [_followupSlice setAccessibilityLabel:[_followupLabel.stringValue stringByAppendingFormat:@" · %@", _sliceInfo.stringValue]];
    }
    if (_anatomyMode && _anatomyMode.selectedSegment == 1) {
        [_anatomy showSlice:image caseData:*_scan plane:plane index:index];
        _anatomy.accessibilityLabel = [@"3D cut at " stringByAppendingString:_sliceInfo.stringValue];
    }
    lf_bytes_drop(image.rgba);
}

- (void)displaySlice:(LfScanImage)image plane:(Plane)plane index:(unsigned)index count:(unsigned)count
             spacing:(const float*)spacing origin:(const float*)origin {
    [_slice setScan:image plane:plane];
    const int axis = CaseData::normal(plane);
    const char* orientation[] = {"R", "A", "S"};
    const auto coordinate = origin[axis] + index * spacing[axis];
    _sliceInfo.stringValue = [NSString stringWithFormat:@"%@ slice %u of %u · RAS %s %.2f mm",
        planeLabels()[static_cast<unsigned>(plane)], index + 1, count, orientation[axis], coordinate];
    [_slice setAccessibilityLabel:_sliceInfo.stringValue];
}

- (void)toggleFocus:(id)sender {
    (void)sender;
    _focused = !_focused;
    if (_focused) [self changePlane:nil];
    _focusButton.title = _reviewMRI ? (_focused ? @"Fit slice" : @"Focus")
                                   : (_focused ? @"Fit full slice" : @"Focus on finding");
    _focusButton.accessibilityLabel = _focused ? @"Fit full slice" : @"Focus on finding";
    const BOOL animate = !NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
    [_slice setFocused:_focused animated:animate];
    [_followupSlice setFocused:_focused animated:animate];
}

- (void)clearScanControls {
    [_slice setFocused:NO animated:NO];
    _slice = nil;
    _planes = nil;
    _slider = nil;
    _sliceInfo = nil;
    _outline = nil;
    _focusButton = nil;
}

- (void)closeMRI:(id)sender {
    (void)sender;
    [self dismissMRIWithResponse:NSModalResponseOK];
    [self refreshLibrarySelection];
}

- (void)backFromMRI:(id)sender {
    (void)sender;
    [self dismissMRIWithResponse:NSModalResponseContinue];
}

- (void)dismissMRIWithResponse:(NSModalResponse)response {
    if (_followupSlice) [self closeFollowupComparison];
    _compareFollowup = nil;
    _followup.reset();
    [self closeAnatomy];
    _showAnatomy = nil;
    _matchCase = nil;
    _reviewContour = nil;
    _reviewNumbering = nil;
    _reviewResection = nil;
    _targetPicker = nil;
    _caseSummary = nil;
    _contourReviewStatus = nil;
    _mriPaneTitle = nil;
    _findingPane = nil;
    _findingPaneTitle = nil;
    _findingPlaceholder = nil;
    _findingState = nil;
    _findingGuidance = nil;
    _findingAction = nil;
    _caseReview = nil;
    [_window endSheet:_sheet returnCode:response];
    _sheet = nil;
    [self clearScanControls];
    _mriPreview.reset();
    if (_localScanTitle) {
        _scan = std::move(_savedReferenceScan);
        _localScanTitle = nil;
    }
}
@end

id<NSApplicationDelegate> makeProcedureLibraryApp() { return [LupaProcedureLibrary new]; }

#import "ProcedureWindow.h"
#import <QuartzCore/CADisplayLink.h>
#import <QuartzCore/CAMetalLayer.h>

#include "ProcedureScene.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <numbers>
#include <optional>

namespace {
NSColor* tone(unsigned rgb) {
    return [NSColor colorWithSRGBRed:((rgb >> 16) & 255) / 255.0
        green:((rgb >> 8) & 255) / 255.0 blue:(rgb & 255) / 255.0 alpha:1];
}

NSTextField* caption(NSString* value, CGFloat size, unsigned rgb, NSFontWeight weight = NSFontWeightRegular) {
    auto* field = [NSTextField labelWithString:value];
    field.font = [NSFont systemFontOfSize:size weight:weight];
    field.textColor = tone(rgb);
    return field;
}

NSButton* control(NSString* title, id target, SEL selector) {
    auto* button = [NSButton buttonWithTitle:title target:target action:selector];
    button.bezelStyle = NSBezelStyleRounded;
    return button;
}

void fill(NSView* view, unsigned rgb, CGFloat radius = 0) {
    view.wantsLayer = YES;
    view.layer.backgroundColor = tone(rgb).CGColor;
    view.layer.cornerRadius = radius;
    view.layer.masksToBounds = radius > 0;
}

NSString* textFrom(LfText value) {
    return [[NSString alloc] initWithBytes:value.data length:value.len encoding:NSUTF8StringEncoding] ?: @"";
}

NSImage* imageFrom(LfProcedureSlice slice, Plane plane) {
    const auto [width, height] = slice.size;
    auto* bitmap = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nullptr pixelsWide:width
        pixelsHigh:height bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
        colorSpaceName:NSCalibratedRGBColorSpace bitmapFormat:NSBitmapFormatAlphaNonpremultiplied bytesPerRow:0 bitsPerPixel:0];
    if (bitmap && slice.rgba.len == size_t(width) * height * 4) {
        for (unsigned row = 0; row < height; ++row) {
            const auto* source = slice.rgba.data + size_t(height - 1 - row) * width * 4;
            auto* destination = bitmap.bitmapData + row * bitmap.bytesPerRow;
            if (plane == Plane::Sagittal) {
                memcpy(destination, source, size_t(width) * 4);
            } else {
                for (unsigned col = 0; col < width; ++col)
                    memcpy(destination + col * 4, source + (width - 1 - col) * 4, 4);
            }
        }
    }
    lf_bytes_drop(slice.rgba);
    if (!bitmap) return nil;
    auto* image = [[NSImage alloc] initWithSize:NSMakeSize(width * slice.spacingMm[0], height * slice.spacingMm[1])];
    [image addRepresentation:bitmap];
    return image;
}

Pose interpolate(Pose from, Pose to, float t) {
    const auto ease = t * t * (3.0f - 2.0f * t);
    for (size_t i = 0; i < from.center.size(); ++i)
        from.center[i] = std::lerp(from.center[i], to.center[i], ease);
    from.yaw += std::remainder(to.yaw - from.yaw, 2.0f * std::numbers::pi_v<float>) * ease;
    from.pitch = std::lerp(from.pitch, to.pitch, ease);
    from.distance = std::exp(std::lerp(std::log(from.distance), std::log(to.distance), ease));
    return from;
}

constexpr unsigned ink = 0xe6eceb, muted = 0xa8b7bb, accent = 0x83c2bb;
constexpr double approachSeconds = 4.6, removalSeconds = 4.0;
}

@interface LupaProcedureApp : NSObject <NSApplicationDelegate, NSWindowDelegate>
- (void)orbit:(CGFloat)x y:(CGFloat)y;
- (void)zoom:(CGFloat)offset;
@end

@interface LupaProcedureCanvas : NSView
@property(nonatomic, weak) LupaProcedureApp* app;
@end

@implementation LupaProcedureCanvas
- (CALayer*)makeBackingLayer {
    auto* layer = [CAMetalLayer layer];
    layer.framebufferOnly = YES;
    layer.presentsWithTransaction = NO;
    return layer;
}
- (BOOL)acceptsFirstResponder { return YES; }
- (void)mouseDown:(NSEvent*)event { (void)event; [self.window makeFirstResponder:self]; }
- (void)mouseDragged:(NSEvent*)event { [self.app orbit:event.deltaX y:event.deltaY]; }
- (void)scrollWheel:(NSEvent*)event { [self.app zoom:event.scrollingDeltaY]; }
- (void)keyDown:(NSEvent*)event {
    switch (event.keyCode) {
        case 123: [self.app orbit:-10 y:0]; break;
        case 124: [self.app orbit:10 y:0]; break;
        case 125: [self.app orbit:0 y:10]; break;
        case 126: [self.app orbit:0 y:-10]; break;
        default: [super keyDown:event];
    }
}
@end

@implementation LupaProcedureApp {
    NSWindow* _window;
    NSView* _root;
    NSView* _stage;
    NSView* _inspector;
    LupaProcedureCanvas* _canvas;
    NSTextField* _title;
    NSTextField* _appName;
    NSTextField* _source;
    NSTextField* _age;
    NSTextField* _viewHelp;
    NSTextField* _ctTitle;
    NSTextField* _planeLabel;
    NSTextField* _left;
    NSTextField* _right;
    NSTextField* _removed;
    NSTextField* _modelNotice;
    NSTextField* _travelLabel;
    NSPopUpButton* _preset;
    NSSegmentedControl* _viewChoice;
    NSSegmentedControl* _diameter;
    NSSegmentedControl* _compare;
    NSSegmentedControl* _plane;
    NSButton* _play;
    NSButton* _reset;
    NSButton* _provenance;
    NSSlider* _progress;
    NSSlider* _slice;
    NSImageView* _ct;
    CADisplayLink* _displayLink;
    NSTimer* _timer;

    std::filesystem::path _assets;
    std::unique_ptr<AnatomyView> _view;
    std::unique_ptr<ProcedureScene> _scene;
    Pose _pose;
    std::optional<double> _started, _pausedElapsed;
    float _progressValue;
    unsigned _selected, _sliceIndex;
    bool _context, _original;
    int _refresh;
}

- (void)applicationDidFinishLaunching:(NSNotification*)note {
    (void)note;
    NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    _assets = NSBundle.mainBundle.resourcePath.fileSystemRepresentation;
    const auto screen = NSScreen.mainScreen.visibleFrame;
    const auto rect = NSMakeRect(0, 0, std::min(CGFloat(1310), screen.size.width - 42),
        std::min(CGFloat(830), screen.size.height - 68));
    _window = [[NSWindow alloc] initWithContentRect:rect styleMask:NSWindowStyleMaskTitled |
        NSWindowStyleMaskClosable | NSWindowStyleMaskResizable | NSWindowStyleMaskMiniaturizable
        backing:NSBackingStoreBuffered defer:NO];
    _window.title = @"LupaFrame — Cranial exposure";
    _window.delegate = self;
    _window.minSize = NSMakeSize(930, 620);
    [_window center];
    _root = [[NSView alloc] initWithFrame:rect];
    fill(_root, 0x101819);
    _window.contentView = _root;
    _appName = caption(@"LupaFrame", 14, accent, NSFontWeightSemibold);
    _title = caption(@"Cranial exposure", 28, ink, NSFontWeightSemibold);
    _source = caption(@"Reference procedure", 12, muted);
    _preset = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    [_preset addItemsWithTitles:@[@"Woman · 59 years", @"Man · 39 years"]];
    _preset.target = self;
    _preset.action = @selector(choosePreset:);
    _preset.accessibilityLabel = @"Adult reference preset";
    _age = caption(@"Adult reference · ages 35–64", 11, muted);
    _age.alignment = NSTextAlignmentRight;
    _provenance = control(@"Source & model", self, @selector(showProvenance:));

    _stage = [NSView new];
    fill(_stage, 0x101820, 10);
    _canvas = [LupaProcedureCanvas new];
    _canvas.app = self;
    _canvas.wantsLayer = YES;
    _canvas.accessibilityLabel = @"Three-dimensional CT anatomy. Drag or use arrow keys to turn.";
    [_stage addSubview:_canvas];
    _viewChoice = [NSSegmentedControl segmentedControlWithLabels:@[@"Context", @"Exposure"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(chooseView:)];
    _viewChoice.accessibilityLabel = @"Camera view";
    _viewHelp = caption(@"Drag to turn  ·  Scroll to zoom", 11, muted);
    [_stage addSubview:_viewChoice];
    [_stage addSubview:_viewHelp];

    _inspector = [NSView new];
    fill(_inspector, 0x1a2425, 10);
    _ctTitle = caption(@"Reference CT", 17, ink, NSFontWeightSemibold);
    _plane = [NSSegmentedControl segmentedControlWithLabels:@[@"Axial", @"Coronal", @"Sagittal"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(choosePlane:)];
    _plane.selectedSegment = 0;
    _plane.accessibilityLabel = @"CT plane";
    _ct = [NSImageView new];
    _ct.imageScaling = NSImageScaleProportionallyUpOrDown;
    _ct.accessibilityLabel = @"CT section with simulated bone removal marked in teal";
    fill(_ct, 0x0e1617, 6);
    _slice = [NSSlider sliderWithValue:0 minValue:0 maxValue:1 target:self action:@selector(scrubCT:)];
    _slice.continuous = YES;
    _slice.accessibilityLabel = @"CT slice";
    _planeLabel = caption(@"", 11, muted);
    _left = caption(@"R", 11, muted, NSFontWeightSemibold);
    _right = caption(@"L", 11, muted, NSFontWeightSemibold);
    _right.alignment = NSTextAlignmentRight;
    _compare = [NSSegmentedControl segmentedControlWithLabels:@[@"Before", @"Simulation"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(chooseComparison:)];
    _compare.selectedSegment = 1;
    _compare.accessibilityLabel = @"Bone comparison";
    _removed = caption(@"", 17, ink, NSFontWeightMedium);
    _modelNotice = caption(@"Teal marks computed removal", 11, accent);
    for (NSView* item in @[_ctTitle, _plane, _ct, _slice, _planeLabel, _left, _right, _compare, _removed, _modelNotice])
        [_inspector addSubview:item];

    _play = control(@"Play demonstration", self, @selector(play:));
    _reset = control(@"Reset", self, @selector(reset:));
    _diameter = [NSSegmentedControl segmentedControlWithLabels:@[@"4 mm tip", @"6 mm tip"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(changeTip:)];
    _diameter.selectedSegment = 1;
    _diameter.accessibilityLabel = @"Virtual tip diameter";
    _travelLabel = caption(@"Tool travel", 12, muted);
    _progress = [NSSlider sliderWithValue:0 minValue:0 maxValue:1 target:self action:@selector(scrub:)];
    _progress.continuous = YES;
    _progress.accessibilityLabel = @"Tool travel";
    for (NSView* item in @[_appName, _title, _source, _age, _preset, _provenance,
        _stage, _inspector, _play, _reset, _diameter, _travelLabel, _progress])
        [_root addSubview:item];
    [self layout];
    [_window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];

    try {
        _view = std::make_unique<AnatomyView>(_assets, (__bridge void*)_canvas.layer);
        _view->setQuality(Quality::Detail);
        [self choosePreset:_preset];
    } catch (const std::exception& error) {
        [self report:error.what()];
    }
    if (@available(macOS 14.0, *)) {
        _displayLink = [_canvas displayLinkWithTarget:self selector:@selector(frame:)];
        _displayLink.preferredFrameRateRange = CAFrameRateRangeMake(30, 60, 60);
        [_displayLink addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    } else {
        _timer = [NSTimer timerWithTimeInterval:1.0 / 60.0 target:self selector:@selector(frame:) userInfo:nil repeats:YES];
        [NSRunLoop.mainRunLoop addTimer:_timer forMode:NSRunLoopCommonModes];
    }
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)app { (void)app; return YES; }
- (void)applicationWillTerminate:(NSNotification*)note {
    (void)note;
    if (@available(macOS 14.0, *)) [_displayLink invalidate];
    [_timer invalidate];
    _view.reset();
}

- (void)windowDidResize:(NSNotification*)note { (void)note; [self layout]; }

- (void)layout {
    const auto w = _root.bounds.size.width, h = _root.bounds.size.height;
    const auto inspectorW = std::clamp(w * 0.272, 280.0, 345.0);
    const auto shelfY = 60.0, shelfH = h - 171.0;
    const auto stageW = w - inspectorW - 54;
    _appName.frame = NSMakeRect(21, h - 28, 220, 18);
    _title.frame = NSMakeRect(20, h - 64, 350, 34);
    _source.frame = NSMakeRect(22, h - 86, 400, 17);
    _preset.frame = NSMakeRect(w - 193, h - 57, 173, 28);
    _age.frame = NSMakeRect(w - 241, h - 78, 218, 17);
    _provenance.frame = NSMakeRect(w - 331, h - 57, 123, 28);

    _stage.frame = NSMakeRect(20, shelfY, stageW, shelfH);
    _canvas.frame = _stage.bounds;
    _viewChoice.frame = NSMakeRect(12, shelfH - 40, 173, 27);
    _viewHelp.frame = NSMakeRect(14, 12, 190, 17);
    _inspector.frame = NSMakeRect(w - inspectorW - 20, shelfY, inspectorW, shelfH);
    const auto content = inspectorW - 32;
    _ctTitle.frame = NSMakeRect(16, shelfH - 39, content, 23);
    _plane.frame = NSMakeRect(15, shelfH - 73, content + 2, 28);
    _ct.frame = NSMakeRect(16, 151, content, shelfH - 236);
    _left.frame = NSMakeRect(23, shelfH - 106, 24, 16);
    _right.frame = NSMakeRect(inspectorW - 47, shelfH - 106, 24, 16);
    _slice.frame = NSMakeRect(16, 123, content, 23);
    _planeLabel.frame = NSMakeRect(16, 104, content, 17);
    _compare.frame = NSMakeRect(15, 62, content + 2, 28);
    _removed.frame = NSMakeRect(16, 31, content, 24);
    _modelNotice.frame = NSMakeRect(16, 11, content, 17);

    _play.frame = NSMakeRect(18, 15, 156, 30);
    _reset.frame = NSMakeRect(181, 15, 68, 30);
    _diameter.frame = NSMakeRect(265, 15, 160, 30);
    _travelLabel.frame = NSMakeRect(447, 20, 74, 19);
    _progress.frame = NSMakeRect(526, 16, std::max(106.0, stageW - 506), 26);
    _refresh = 8;
}

- (void)report:(const char*)message {
    auto* alert = [NSAlert new];
    alert.messageText = @"The reference procedure could not open";
    alert.informativeText = [NSString stringWithUTF8String:message] ?: @"An unexpected error occurred.";
    [alert beginSheetModalForWindow:_window completionHandler:nil];
}

- (float)tipDiameter { return _diameter.selectedSegment == 0 ? 4.0f : 6.0f; }

- (void)choosePreset:(id)sender {
    (void)sender;
    if (!_view) return;
    const unsigned selected = _preset.indexOfSelectedItem == 1 ? 1 : 0;
    try {
        auto next = std::make_unique<ProcedureScene>(_assets / "procedure" / (selected == 0 ? "woman" : "man"));
        next->show(*_view, [self tipDiameter]);
        _scene = std::move(next);
        _selected = selected;
        [self stopPlayback];
        _progressValue = 0;
        _progress.doubleValue = 0;
        _original = false;
        _compare.selectedSegment = 1;
        _source.stringValue = [NSString stringWithFormat:@"%@  ·  Geometry demonstration", textFrom(_scene->info().source)];
        [self setContext:NO];
        [self choosePlane:_plane];
    } catch (const std::exception& error) {
        [_preset selectItemAtIndex:_selected];
        [self report:error.what()];
    }
}

- (void)showProvenance:(id)sender {
    (void)sender;
    if (!_scene) return;
    const auto& info = _scene->info();
    auto* alert = [NSAlert new];
    alert.messageText = _preset.titleOfSelectedItem;
    alert.informativeText = [NSString stringWithFormat:
        @"%@\n%@\n\nSeries %@\nSpatial grid %.3f × %.3f × %.3f mm\n\nBody contour and bone are derived from the same CT. The virtual instrument removes intersected bone in a geometric model. Physical forces and tissue response require bench validation.",
        textFrom(info.source), textFrom(info.sourceUrl), textFrom(info.seriesUid),
        info.spacingMm[0], info.spacingMm[1], info.spacingMm[2]];
    [alert beginSheetModalForWindow:_window completionHandler:nil];
}

- (void)setContext:(BOOL)context {
    if (!_scene) return;
    _context = context;
    _viewChoice.selectedSegment = context ? 0 : 1;
    _pose = context ? _scene->contextPose() : _scene->exposurePose();
    _scene->setContext(*_view, context);
    _refresh = 8;
}

- (void)chooseView:(id)sender {
    (void)sender;
    [self stopPlayback];
    [self setContext:_viewChoice.selectedSegment == 0];
}

- (void)choosePlane:(id)sender {
    (void)sender;
    if (!_scene) return;
    const auto plane = static_cast<Plane>(_plane.selectedSegment);
    _slice.maxValue = _scene->info().dimensions[CaseData::normal(plane)] - 1;
    _sliceIndex = _scene->targetSlice(plane);
    _slice.integerValue = _sliceIndex;
    const bool side = plane == Plane::Sagittal;
    _left.stringValue = side ? @"P" : @"R";
    _right.stringValue = side ? @"A" : @"L";
    _left.accessibilityLabel = side ? @"Posterior" : @"Reference right";
    _right.accessibilityLabel = side ? @"Anterior" : @"Reference left";
    [self updateCT];
}

- (void)scrubCT:(id)sender {
    (void)sender;
    _sliceIndex = std::lround(_slice.doubleValue);
    [self updateCT];
}

- (void)updateCT {
    const auto plane = static_cast<Plane>(_plane.selectedSegment);
    _ct.image = imageFrom(_scene->section(plane, _sliceIndex, true), plane);
    _planeLabel.stringValue = [NSString stringWithFormat:@"Slice %u of %u", _sliceIndex + 1,
        _scene->info().dimensions[CaseData::normal(plane)]];
    _removed.stringValue = _original ? @"Original bone" :
        [NSString stringWithFormat:@"%.1f mm³ removed", _scene->removedMm3()];
    _modelNotice.hidden = _original;
}

- (void)seek:(float)progress {
    _progressValue = progress;
    _progress.doubleValue = progress;
    _scene->seek(*_view, progress, [self tipDiameter]);
    _scene->setContext(*_view, _context);
    [self updateCT];
    _refresh = 8;
}

- (void)chooseComparison:(id)sender {
    (void)sender;
    if (!_scene) return;
    [self stopPlayback];
    _original = _compare.selectedSegment == 0;
    _scene->compare(*_view, _original);
    _scene->setContext(*_view, _context);
    [self updateCT];
    _refresh = 8;
}

- (void)applySimulationView {
    if (_original) {
        _original = false;
        _compare.selectedSegment = 1;
        _scene->compare(*_view, false);
    }
}

- (void)changeTip:(id)sender {
    (void)sender;
    if (!_scene) return;
    [self stopPlayback];
    [self applySimulationView];
    [self seek:_progressValue];
}

- (void)scrub:(id)sender {
    (void)sender;
    if (!_scene) return;
    [self stopPlayback];
    [self applySimulationView];
    if (_context) [self setContext:NO];
    [self seek:float(_progress.doubleValue)];
}

- (void)reset:(id)sender {
    (void)sender;
    if (!_scene) return;
    [self stopPlayback];
    [self applySimulationView];
    [self setContext:NO];
    [self seek:0];
    [self choosePlane:_plane];
}

- (void)stopPlayback {
    _started.reset();
    _pausedElapsed.reset();
    _play.title = @"Play demonstration";
}

- (void)play:(id)sender {
    (void)sender;
    if (!_scene) return;
    if (_started) {
        _pausedElapsed = CACurrentMediaTime() - *_started;
        _started.reset();
        _play.title = @"Resume demonstration";
        return;
    }
    if (_pausedElapsed) {
        _started = CACurrentMediaTime() - *_pausedElapsed;
        _pausedElapsed.reset();
        _play.title = @"Pause";
        return;
    }
    [self applySimulationView];
    [self setContext:YES];
    [self seek:0];
    _started = CACurrentMediaTime();
    _play.title = @"Pause";
}

- (void)orbit:(CGFloat)x y:(CGFloat)y {
    [self stopPlayback];
    _pose.yaw -= float(x) * 0.009f;
    _pose.pitch = std::clamp(_pose.pitch + float(y) * 0.008f, -1.35f, 1.35f);
    _refresh = 8;
}

- (void)zoom:(CGFloat)offset {
    [self stopPlayback];
    _pose.distance = std::clamp(_pose.distance * std::exp(float(offset) * 0.014f), 0.075f, 3.5f);
    _refresh = 8;
}

- (void)frame:(id)sender {
    (void)sender;
    if (!_scene || (!_started && _refresh <= 0)) return;
    if (_started) {
        const double elapsed = CACurrentMediaTime() - *_started;
        if (elapsed < approachSeconds) {
            const auto fraction = float(elapsed / approachSeconds);
            _pose = interpolate(_scene->contextPose(), _scene->exposurePose(), fraction);
            _scene->reveal(*_view, std::clamp((1.0f - fraction) * 2.2f, 0.0f, 1.0f));
        } else {
            if (_context) [self setContext:NO];
            const auto fraction = std::clamp((elapsed - approachSeconds) / removalSeconds, 0.0, 1.0);
            const auto step = float(std::floor(fraction * 40.0)) / 40.0f;
            if (step != _progressValue) [self seek:step];
            if (fraction >= 1.0) [self stopPlayback];
        }
    }
    auto* layer = (CAMetalLayer*)_canvas.layer;
    const auto size = [_canvas convertSizeToBacking:_canvas.bounds.size];
    if (size.width < 1 || size.height < 1) return;
    layer.drawableSize = size;
    _view->setPose(_pose);
    if (_view->render(unsigned(size.width), unsigned(size.height))) --_refresh;
}
@end

id<NSApplicationDelegate> makeProcedureApp() { return [LupaProcedureApp new]; }

#import <Cocoa/Cocoa.h>
#import <QuartzCore/CADisplayLink.h>
#import <QuartzCore/CAMetalLayer.h>

#include "Benchmark.h"
#include "BodyAtlas.h"
#include "ContourReview.h"
#include "PhotoAtlas.h"
#include "Portrait.h"
#include "ProcedureLibrary.h"
#include "ProcedureWindow.h"
#include "ProcedureScene.h"
#include "Reference.h"
#include "Walkthrough.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <numbers>
#include <optional>

namespace {
NSColor* color(unsigned rgb) {
    return [NSColor colorWithSRGBRed:((rgb >> 16) & 255) / 255.0
                              green:((rgb >> 8) & 255) / 255.0 blue:(rgb & 255) / 255.0 alpha:1];
}

NSString* textFrom(std::string_view value) {
    return [[NSString alloc] initWithBytes:value.data() length:value.size() encoding:NSUTF8StringEncoding] ?: @"";
}

NSString* textFrom(LfText value) { return textFrom(std::string_view(reinterpret_cast<const char*>(value.data), value.len)); }

NSTextField* label(NSString* title, CGFloat size, unsigned rgb, NSFontWeight weight = NSFontWeightRegular) {
    auto* field = [NSTextField labelWithString:title];
    field.font = [NSFont systemFontOfSize:size weight:weight];
    field.textColor = color(rgb);
    return field;
}

NSTextField* paragraph(NSString* title, CGFloat size, unsigned rgb) {
    auto* field = [NSTextField wrappingLabelWithString:title];
    field.font = [NSFont systemFontOfSize:size];
    field.textColor = color(rgb);
    return field;
}

NSButton* button(NSString* title, id target, SEL action) {
    auto* value = [NSButton buttonWithTitle:title target:target action:action];
    value.bezelStyle = NSBezelStyleRounded;
    return value;
}

void surface(NSView* view, unsigned rgb, CGFloat radius = 0) {
    view.wantsLayer = YES;
    view.layer.backgroundColor = color(rgb).CGColor;
    view.layer.cornerRadius = radius;
    view.layer.masksToBounds = radius > 0;
}

struct ScanCrop {
    unsigned x, y, width, height;
};

std::array<ScanCrop, 3> caseCrops(const LfVolume& grid) {
    const auto [width, height, depth] = grid.dimensions;
    std::array<unsigned, 3> first{width, height, depth}, last{};
    for (unsigned z = 0; z < depth; ++z) {
        for (unsigned y = 0; y < height; ++y) {
            const size_t row = (size_t(z) * height + y) * width;
            for (unsigned x = 0; x < width; ++x) {
                if (!grid.brain[row + x] && !grid.finding[row + x]) continue;
                first[0] = std::min(first[0], x);
                first[1] = std::min(first[1], y);
                first[2] = std::min(first[2], z);
                last[0] = std::max(last[0], x + 1);
                last[1] = std::max(last[1], y + 1);
                last[2] = std::max(last[2], z + 1);
            }
        }
    }
    for (int axis = 0; axis < 3; ++axis) {
        const unsigned size = grid.dimensions[axis];
        const unsigned padding = 1 + size / 24;
        if (first[axis] >= last[axis]) {
            first[axis] = 0;
            last[axis] = size;
            continue;
        }
        first[axis] -= std::min(first[axis], padding);
        last[axis] = std::min(last[axis] + padding, size);
    }
    std::array<ScanCrop, 3> crops{};
    for (unsigned i = 0; i < crops.size(); ++i) {
        const auto [u, v] = CaseData::axes(static_cast<Plane>(i));
        crops[i] = {first[u], first[v], last[u] - first[u], last[v] - first[v]};
    }
    return crops;
}

NSImage* scanImage(const ScanSection& data, Plane plane, const ScanCrop* crop = nullptr) {
    if (!data.width || !data.height) return nil;
    const auto [x, y, width, height] = crop ? *crop : ScanCrop{0, 0, data.width, data.height};
    const bool grayscale = !crop;
    const unsigned channels = grayscale ? 1 : 4;
    NSBitmapImageRep* pixels = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:nullptr pixelsWide:width
        pixelsHigh:height bitsPerSample:8 samplesPerPixel:channels hasAlpha:!grayscale isPlanar:NO
        colorSpaceName:grayscale ? NSCalibratedWhiteColorSpace : NSCalibratedRGBColorSpace
        bitmapFormat:grayscale ? 0 : NSBitmapFormatAlphaNonpremultiplied bytesPerRow:0 bitsPerPixel:0];
    if (!pixels) return nil;
    const auto& source = grayscale ? data.grayscale : data.color;
    for (unsigned row = 0; row < height; ++row) {
        const auto* input = source.data() + (size_t(y + height - 1 - row) * data.width + x) * channels;
        auto* output = pixels.bitmapData + row * pixels.bytesPerRow;
        if (plane == Plane::Sagittal) {
            memcpy(output, input, size_t(width) * channels);
        } else {
            for (unsigned col = 0; col < width; ++col)
                memcpy(output + col * channels, input + (width - 1 - col) * channels, channels);
        }
    }
    const NSSize size = NSMakeSize(width * data.spacing[0], height * data.spacing[1]);
    auto* image = [[NSImage alloc] initWithSize:size];
    [image addRepresentation:pixels];
    return image;
}

void setOrientation(NSTextField* left, NSTextField* right, Plane plane, bool sourceRaster = false) {
    if (plane == Plane::Sagittal) {
        left.stringValue = sourceRaster ? @"A" : @"P";
        right.stringValue = sourceRaster ? @"P" : @"A";
        left.accessibilityLabel = sourceRaster ? @"Anterior" : @"Posterior";
        right.accessibilityLabel = sourceRaster ? @"Posterior" : @"Anterior";
    } else {
        left.stringValue = @"R";
        right.stringValue = @"L";
        left.accessibilityLabel = @"Patient right";
        right.accessibilityLabel = @"Patient left";
    }
}

constexpr unsigned ink = 0xf1eeeb, muted = 0xa7b3c3, accent = 0xf29680;
constexpr double walkthroughLeadIn = 1.15;
constexpr int bodyScene = 4, photoScene = 5, localCaseScene = 6;
}

@class LupaApp;
@interface LupaCanvas : NSView
@property(nonatomic, weak) LupaApp* owner;
@end

@interface LupaHandoff : NSView
@end

@implementation LupaHandoff
- (NSView*)hitTest:(NSPoint)point { (void)point; return nil; }
@end

@interface LupaApp : NSObject <NSApplicationDelegate, NSWindowDelegate>
- (void)orbit:(NSEvent*)event;
- (void)zoom:(NSEvent*)event;
@end

@implementation LupaCanvas
- (CALayer*)makeBackingLayer {
    auto* layer = [CAMetalLayer layer];
    layer.framebufferOnly = YES;
    layer.presentsWithTransaction = NO;
    return layer;
}
- (BOOL)acceptsFirstResponder { return YES; }
- (void)mouseDown:(NSEvent*)event { [self.window makeFirstResponder:self]; }
- (void)mouseDragged:(NSEvent*)event { [self.owner orbit:event]; }
- (void)scrollWheel:(NSEvent*)event { [self.owner zoom:event]; }
@end

@implementation LupaApp {
    NSWindow* _window;
    NSView* _root;
    NSView* _sidebar;
    NSView* _scanCard;
    NSView* _bodyCard;
    NSView* _stage;
    NSView* _handoff;
    NSView* _scanStage;
    NSImageView* _sourceImage;
    NSTextField* _sourceLeft;
    NSTextField* _sourceRight;
    NSTextField* _scanMessage;
    LupaCanvas* _canvas;
    NSPanel* _clinician;
    NSTimer* _timer;
    CADisplayLink* _displayLink;
    NSPopUpButton* _selector;
    NSPopUpButton* _targetPicker;
    NSButton* _open;
    NSButton* _clinical;
    NSButton* _play;
    NSButton* _fit;
    NSButton* _export;
    NSButton* _detail;
    NSButton* _cut;
    NSButton* _fullMap;
    NSButton* _matchCase;
    NSButton* _reviewContour;
    NSButton* _reviewNumbering;
    NSButton* _reviewOutline;
    NSTextField* _brand;
    NSTextField* _title;
    NSTextField* _heading;
    NSTextField* _body;
    NSTextField* _source;
    NSTextField* _sliceLabel;
    NSTextField* _sliceLeft;
    NSTextField* _sliceRight;
    NSTextField* _skinLabel;
    NSTextField* _nerveLegend;
    NSTextField* _canvasNote;
    NSTextField* _depth;
    NSImageView* _preview;
    NSSegmentedControl* _steps;
    NSSegmentedControl* _planes;
    NSSlider* _slider;
    NSSlider* _skin;

    std::filesystem::path _assets;
    std::filesystem::path _localPath;
    std::unique_ptr<AnatomyView> _view;
    std::unique_ptr<BodyAtlas> _bodyAtlas;
    std::unique_ptr<Portrait> _portrait;
    std::unique_ptr<CaseData> _case;
    LFContourReview* _caseReview;
    BOOL _rendererActive;
    std::unique_ptr<PhotoAtlas> _photos;
    ScanSection _pixels;
    std::array<ScanCrop, 3> _crops;
    Shot _shot, _from, _to;
    float _lastSlice;
    Plane _lastPlane;
    Plane _sourcePlane;
    bool _lastCut;
    bool _playing, _transition, _inBody, _bodyIsPortrait;
    bool _quality;
    std::optional<double> _pausedAt;
    std::optional<BodyRegion> _bodyRoute;
    BodyFrame _bodyFrom;
    float _mapOpacity;
    double _playStart, _transitionStart, _lastReviewCheck;
    int _stageNumber, _sceneNumber, _refreshFrames;
}

- (void)applicationDidFinishLaunching:(NSNotification*)notification {
    (void)notification;
    NSApp.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    _assets = NSBundle.mainBundle.resourcePath.fileSystemRepresentation;
    const NSRect display = NSScreen.mainScreen.visibleFrame;
    const NSRect initial = NSMakeRect(0, 0, std::min(1290.0, display.size.width - 42.0),
        std::min(850.0, display.size.height - 62.0));
    _window = [[NSWindow alloc] initWithContentRect:initial styleMask:NSWindowStyleMaskTitled |
        NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    _window.title = @"LupaFrame";
    _window.minSize = NSMakeSize(905, 630);
    _window.delegate = self;
    [_window center];
    _root = [[NSView alloc] initWithFrame:initial];
    surface(_root, 0x101722);
    _window.contentView = _root;
    _brand = label(@"LupaFrame", 23, ink, NSFontWeightSemibold);
    _selector = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    [_selector addItemsWithTitles:@[@"Meningioma demo", @"Vestibular schwannoma demo", @"Cortical folds", @"Cervical nerves", @"Whole body anatomy", @"Head and neck photographs"]];
    _selector.target = self;
    _selector.action = @selector(selectScene:);
    _selector.accessibilityLabel = @"Case or reference anatomy";
    _targetPicker = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
    _targetPicker.target = self;
    _targetPicker.action = @selector(selectTarget:);
    _targetPicker.hidden = YES;
    _open = button(@"Open case…", self, @selector(openCase:));
    _clinical = button(@"Clinician details", self, @selector(clinician:));
    _detail = button(@"Detail", self, @selector(toggleQuality:));
    [_detail setButtonType:NSButtonTypePushOnPushOff];
    _detail.state = NSControlStateValueOn;
    _detail.toolTip = @"Switch between detail and interactive rendering";
    _quality = true;

    _sidebar = [NSView new];
    surface(_sidebar, 0x192331, 13);
    _title = label(@"", 25, ink, NSFontWeightSemibold);
    _title.lineBreakMode = NSLineBreakByTruncatingTail;
    _heading = label(@"", 14, accent, NSFontWeightSemibold);
    _body = paragraph(@"", 14, ink);
    _source = paragraph(@"", 11, muted);
    _steps = [NSSegmentedControl segmentedControlWithLabels:@[@"Whole brain", @"Finding", @"Inside"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(chooseShot:)];
    _steps.accessibilityLabel = @"Walkthrough step";
    _play = button(@"Play walkthrough", self, @selector(play:));
    _matchCase = button(@"Match chart…", self, @selector(matchCase:));
    _reviewContour = button(@"Contour review…", self, @selector(reviewContour:));
    _reviewNumbering = button(@"Review vertebral level…", self, @selector(reviewNumbering:));
    _matchCase.hidden = _reviewContour.hidden = _reviewNumbering.hidden = YES;

    _scanCard = [NSView new];
    surface(_scanCard, 0x111a27, 10);
    _sliceLabel = label(@"Front section", 12, ink, NSFontWeightMedium);
    _sliceLeft = label(@"", 11, muted, NSFontWeightMedium);
    _sliceRight = label(@"", 11, muted, NSFontWeightMedium);
    _sliceRight.alignment = NSTextAlignmentRight;
    _preview = [NSImageView new];
    _preview.imageScaling = NSImageScaleProportionallyUpOrDown;
    _preview.accessibilityLabel = @"Color section from the same MRI";
    for (NSView* item in @[_sliceLabel, _preview, _sliceLeft, _sliceRight]) [_scanCard addSubview:item];

    _bodyCard = [NSView new];
    surface(_bodyCard, 0x111a27, 10);
    _skinLabel = label(@"Skin opacity", 12, ink, NSFontWeightMedium);
    _skin = [NSSlider sliderWithValue:bodySkinOpacity minValue:0 maxValue:0.88 target:self action:@selector(changeSkin:)];
    _skin.continuous = YES;
    _skin.accessibilityLabel = @"Skin opacity";
    _nerveLegend = label(@"Gold shows the nerve paths", 12, 0xe6af70);
    _fullMap = [NSButton checkboxWithTitle:@"Show all nerve paths" target:self action:@selector(changeMap:)];
    for (NSView* item in @[_skinLabel, _skin, _nerveLegend, _fullMap]) [_bodyCard addSubview:item];
    _bodyCard.hidden = YES;
    for (NSView* item in @[_title, _heading, _body, _source, _steps, _play, _matchCase, _reviewContour,
                           _reviewNumbering, _scanCard, _bodyCard])
        [_sidebar addSubview:item];

    _stage = [NSView new];
    surface(_stage, 0x0d1420, 13);
    _canvas = [LupaCanvas new];
    _canvas.owner = self;
    _canvas.wantsLayer = YES;
    _canvas.accessibilityLabel = @"3D anatomy. Drag to turn and scroll to zoom.";
    [_stage addSubview:_canvas];
    _canvasNote = label(@"Drag to turn  ·  Scroll to zoom", 11, 0x9eaebd, NSFontWeightMedium);
    [_stage addSubview:_canvasNote];
    _handoff = [LupaHandoff new];
    surface(_handoff, 0x080e18);
    _handoff.alphaValue = 0;
    [_stage addSubview:_handoff];

    _scanStage = [NSView new];
    surface(_scanStage, 0x0b1119, 13);
    _sourceImage = [NSImageView new];
    _sourceImage.imageScaling = NSImageScaleProportionallyUpOrDown;
    _sourceLeft = label(@"", 12, muted, NSFontWeightMedium);
    _sourceRight = label(@"", 12, muted, NSFontWeightMedium);
    _sourceRight.alignment = NSTextAlignmentRight;
    _scanMessage = paragraph(@"", 16, muted);
    _scanMessage.alignment = NSTextAlignmentCenter;
    for (NSView* item in @[_sourceImage, _sourceLeft, _sourceRight, _scanMessage]) [_scanStage addSubview:item];
    [_stage addSubview:_scanStage];

    _fit = button(@"Fit view", self, @selector(fit:));
    _cut = [NSButton checkboxWithTitle:@"Show cut" target:self action:@selector(toggleCut:)];
    _reviewOutline = [NSButton checkboxWithTitle:@"Contour outline" target:self action:@selector(updateReviewSlice:)];
    _reviewOutline.hidden = YES;
    _planes = [NSSegmentedControl segmentedControlWithLabels:@[@"Top", @"Front", @"Side"]
        trackingMode:NSSegmentSwitchTrackingSelectOne target:self action:@selector(changePlane:)];
    _planes.accessibilityLabel = @"Cut direction";
    _slider = [NSSlider sliderWithValue:0 minValue:0 maxValue:1 target:self action:@selector(scrollSection:)];
    _slider.continuous = YES;
    _slider.accessibilityLabel = @"Cross-section depth";
    _depth = label(@"", 11, muted, NSFontWeightMedium);
    _depth.alignment = NSTextAlignmentRight;
    _export = button(@"Export print STL…", self, @selector(exportSection:));
    for (NSView* item in @[_brand, _selector, _targetPicker, _open, _clinical, _detail, _sidebar, _stage,
                           _fit, _cut, _reviewOutline, _planes, _slider, _depth, _export]) [_root addSubview:item];
    [self layout];
    [_window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
    try {
        _view = std::make_unique<AnatomyView>(_assets, (__bridge void*)_canvas.layer);
        _view->setQuality(Quality::Detail);
        _bodyAtlas = std::make_unique<BodyAtlas>(_assets);
        if ([NSProcessInfo.processInfo.arguments containsObject:@"--cortex"]) [_selector selectItemAtIndex:2];
        [self selectScene:_selector];
    } catch (const std::exception& error) {
        [self report:textFrom(error.what())];
    }
    if (@available(macOS 14.0, *)) {
        _displayLink = [_canvas displayLinkWithTarget:self selector:@selector(frame:)];
        _displayLink.preferredFrameRateRange = CAFrameRateRangeMake(60, 60, 60);
        [_displayLink addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    } else {
        _timer = [NSTimer timerWithTimeInterval:1.0 / 60.0 target:self selector:@selector(frame:) userInfo:nil repeats:YES];
        [NSRunLoop.mainRunLoop addTimer:_timer forMode:NSRunLoopCommonModes];
    }
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)app { (void)app; return YES; }
- (void)applicationWillTerminate:(NSNotification*)notification {
    (void)notification;
    if (@available(macOS 14.0, *)) [_displayLink invalidate];
    [_timer invalidate];
    _view.reset();
}
- (void)windowDidResize:(NSNotification*)notification { (void)notification; [self layout]; _refreshFrames = 5; }

- (void)layout {
    const CGFloat w = _root.bounds.size.width, h = _root.bounds.size.height;
    const CGFloat left = std::clamp(w * 0.243, 260.0, 320.0);
    const CGFloat stageX = left + 31, stageW = w - stageX - 18;
    const CGFloat header = h - 58, bottom = 68, stageH = header - bottom;
    _brand.frame = NSMakeRect(19, h - 48, 165, 32);
    _selector.frame = NSMakeRect(166, h - 46, 230, 28);
    _targetPicker.frame = NSMakeRect(402, h - 46, std::min(184.0, w - 744), 28);
    _open.frame = NSMakeRect(w - 334, h - 46, 100, 28);
    _detail.frame = NSMakeRect(w - 229, h - 46, 100, 28);
    _clinical.frame = NSMakeRect(w - 126, h - 46, 116, 28);
    _sidebar.frame = NSMakeRect(17, bottom, left, stageH);
    _stage.frame = NSMakeRect(stageX, bottom, stageW, stageH);
    _canvas.frame = _stage.bounds;
    _handoff.frame = _stage.bounds;
    _scanStage.frame = _stage.bounds;
    _sourceImage.frame = NSInsetRect(_scanStage.bounds, 32, 28);
    _sourceLeft.frame = NSMakeRect(16, stageH / 2, 18, 21);
    _sourceRight.frame = NSMakeRect(stageW - 34, stageH / 2, 18, 21);
    _scanMessage.frame = NSMakeRect(38, stageH / 2 - 43, stageW - 76, 86);
    _canvasNote.frame = NSMakeRect(17, 14, 235, 17);
    _title.frame = NSMakeRect(18, stageH - 55, left - 30, 34);
    _heading.frame = NSMakeRect(19, stageH - 89, left - 32, 22);
    _body.frame = NSMakeRect(19, stageH - 182, left - 38, 84);
    _steps.frame = NSMakeRect(15, stageH - 215, left - 30, 29);
    _play.frame = NSMakeRect(15, stageH - 257, left - 30, 32);
    _matchCase.frame = NSMakeRect(14, stageH - 286, (left - 30) / 2, 27);
    _reviewContour.frame = NSMakeRect(_matchCase.hidden ? 14 : left / 2 + 1, stageH - 286,
                                     _matchCase.hidden ? left - 28 : (left - 30) / 2, 27);
    _reviewNumbering.frame = NSMakeRect(14, stageH - 317, left - 28, 27);
    const CGFloat sourceHeight = _caseReview ? 83 : 43;
    _source.frame = NSMakeRect(19, 8, left - 38, sourceHeight);
    const CGFloat scanBottom = sourceHeight + 9;
    const CGFloat scanTop = stageH - (_reviewNumbering.hidden ? (_caseReview ? 294 : 273) : 325);
    _scanCard.frame = NSMakeRect(14, scanBottom, left - 28, std::max(92.0, scanTop - scanBottom));
    const auto card = _scanCard.bounds;
    _sliceLabel.frame = NSMakeRect(11, card.size.height - 25, card.size.width - 20, 18);
    _preview.frame = NSMakeRect(8, 17, card.size.width - 16, card.size.height - 45);
    _sliceLeft.frame = NSMakeRect(12, 5, 20, 15);
    _sliceRight.frame = NSMakeRect(card.size.width - 32, 5, 20, 15);
    const CGFloat bodyCardHeight = _bodyIsPortrait ? 78 : 137;
    _bodyCard.frame = NSMakeRect(14, stageH - 281 - bodyCardHeight, left - 28, bodyCardHeight);
    _skinLabel.frame = NSMakeRect(13, bodyCardHeight - 30, left - 54, 19);
    _skin.frame = NSMakeRect(12, bodyCardHeight - 62, left - 52, 22);
    _fullMap.frame = NSMakeRect(13, 42, left - 54, 22);
    _nerveLegend.frame = NSMakeRect(13, 13, left - 54, 20);

    _fit.frame = NSMakeRect(10, 19, 83, 31);
    _cut.frame = NSMakeRect(100, 23, 102, 25);
    _reviewOutline.frame = NSMakeRect(19, 23, 183, 25);
    _planes.frame = NSMakeRect(204, 20, 173, 28);
    const bool photographs = _sceneNumber == photoScene;
    _slider.frame = NSMakeRect(photographs ? 215 : 386, 23, std::max(100.0, w - (photographs ? 332 : 752)), 25);
    _depth.frame = NSMakeRect(w - (photographs ? 96 : 350), 25, photographs ? 66 : 180, 19);
    _depth.alignment = photographs ? NSTextAlignmentRight : NSTextAlignmentLeft;
    _export.frame = NSMakeRect(w - 165, 18, 152, 33);
}

- (void)report:(NSString*)message {
    auto* alert = [NSAlert new];
    alert.messageText = @"LupaFrame";
    alert.informativeText = message;
    [alert beginSheetModalForWindow:_window completionHandler:nil];
}

- (void)selectScene:(id)sender {
    (void)sender;
    if (!_view) return;
    const NSInteger selected = _selector.indexOfSelectedItem;
    if (selected < 0) return;
    [self clearCasePresentation];
    _sceneNumber = int(selected);
    try {
        if (selected == 0 || selected == 1) {
            auto path = _assets / "case";
            if (selected == 1) path /= "schwannoma";
            [self loadCase:path name:selected == 0 ? @"Meningioma" : @"Vestibular schwannoma" scene:int(selected)];
        } else if (selected == 2) {
            [self cancelMotion];
            [self loadAnatomy:NO];
        } else if (selected == 3 || selected == bodyScene) {
            [self cancelMotion];
            _case.reset();
            _sceneNumber = int(selected);
            [self enterBody];
        } else if (selected == photoScene) {
            [self enterPhotographs];
        } else if (selected == localCaseScene && !_localPath.empty()) {
            [self loadCase:_localPath name:textFrom(_localPath.stem().string()) scene:localCaseScene];
        }
    } catch (const std::exception& error) {
        [self clearCasePresentation];
        _scanMessage.stringValue = @"This view could not be opened.";
        [self report:textFrom(error.what())];
    }
}

- (void)clearCasePresentation {
    [self cancelMotion];
    _rendererActive = NO;
    _inBody = NO;
    _targetPicker.hidden = YES;
    _caseReview = nil;
    _case.reset();
    _pixels = {};
    _shot = {};
    _sourcePlane = Plane::Coronal;
    _stageNumber = 0;
    _lastSlice = -1.0f;
    _preview.image = nil;
    _sourceImage.image = nil;
    _sourceImage.accessibilityLabel = nil;
    _sourceImage.hidden = _canvasNote.hidden = YES;
    _sourceLeft.stringValue = _sourceRight.stringValue = @"";
    _scanMessage.stringValue = @"";
    _scanStage.hidden = NO;
    _title.stringValue = _heading.stringValue = _body.stringValue = _source.stringValue = @"";
    _steps.hidden = _play.hidden = _bodyCard.hidden = YES;
    _matchCase.hidden = _reviewContour.hidden = _reviewNumbering.hidden = _reviewOutline.hidden = _fit.hidden = YES;
    [self setCaseControls:NO];
}

- (void)loadCase:(const std::filesystem::path&)path name:(NSString*)title scene:(int)scene {
    auto ready = std::make_unique<CaseData>(path);
    if (!ready->checkAlignment()) throw std::runtime_error("The scan and finding do not line up.");
    _crops = caseCrops(ready->volume());
    _case = std::move(ready);
    _sceneNumber = scene;
    populateTargetPicker(_targetPicker, *_case);
    _caseReview = [[LFContourReview alloc] initWithScan:*_case example:scene != localCaseScene];
    _title.stringValue = title;
    _reviewOutline.state = _caseReview.rejected ? NSControlStateValueOff : NSControlStateValueOn;
    [self showCaseReviewState];
}

- (void)selectTarget:(NSPopUpButton*)sender {
    if (!_case || sender.indexOfSelectedItem < 0) return;
    const auto index = static_cast<unsigned>(sender.indexOfSelectedItem);
    if (index == _case->selectedTarget()) return;
    [self cancelMotion];
    _rendererActive = _inBody = NO;
    _scanStage.hidden = NO;
    _preview.image = _sourceImage.image = nil;
    _sourceImage.accessibilityLabel = nil;
    _canvasNote.hidden = YES;
    _scanMessage.stringValue = @"";
    try {
        if (!_case->selectTarget(index) || !_case->checkAlignment())
            throw std::runtime_error("The selected target could not be aligned to its source MRI.");
        _crops = caseCrops(_case->volume());
        _caseReview = [_caseReview reviewForSelectedTarget:*_case];
        _reviewOutline.state = _caseReview.rejected ? NSControlStateValueOff : NSControlStateValueOn;
        [self showCaseReviewState];
    } catch (const std::exception& error) {
        [self clearCasePresentation];
        _scanMessage.stringValue = @"This target could not be opened.";
        [self report:textFrom(error.what())];
    }
}

- (void)showCaseReviewState {
    _matchCase.hidden = _sceneNumber != localCaseScene;
    _matchCase.title = _caseReview.matchesAppointment ? @"Recheck chart…" : @"Match chart…";
    _reviewContour.hidden = NO;
    _reviewContour.enabled = _caseReview.matchesAppointment;
    _reviewNumbering.hidden = !_caseReview.requiresLumbarNumbering;
    _reviewNumbering.enabled = _caseReview.matchesAppointment;
    _source.stringValue = _caseReview.matchesAppointment
        ? [NSString stringWithFormat:@"%@\n%@", _caseReview.sourceSummary, _caseReview.status]
        : _caseReview.sourceSummary;
    _source.toolTip = _source.stringValue;
    if (_caseReview.canPresent) {
        if (!_rendererActive) [self enterCase:2];
        else if (_caseReview.requiresLumbarNumbering && !_inBody) [self showStep:_stageNumber];
        [self layout];
        return;
    }

    [self cancelMotion];
    _rendererActive = NO;
    _inBody = NO;
    _scanStage.hidden = NO;
    _bodyCard.hidden = _steps.hidden = _play.hidden = YES;
    _preview.image = nil;
    _sourceImage.image = nil;
    _sourceImage.accessibilityLabel = nil;
    _canvasNote.hidden = YES;
    _scanMessage.stringValue = _caseReview.matchesAppointment ? @"" : _caseReview.status;
    _heading.stringValue = _caseReview.matchesAppointment ? @"Source MRI · Review" : @"Presentation held";
    _body.stringValue = _caseReview.matchesAppointment
        ? (_caseReview.requiresLumbarNumbering
            ? @"Review the contour in all three planes. Two readers independently confirm the vertebral level."
            : @"Check the contour in all three planes. Record the decision and reviewed location.")
        : @"";
    [self setCaseControls:NO];
    const BOOL matched = _caseReview.matchesAppointment;
    _reviewOutline.hidden = _planes.hidden = _slider.hidden = _depth.hidden = !matched;
    _sourceLeft.hidden = _sourceRight.hidden = _sourceImage.hidden = !matched;
    _clinical.enabled = NO;
    _fit.hidden = YES;
    if (matched) {
        _planes.selectedSegment = static_cast<int>(_sourcePlane);
        [self changePlane:nil];
    } else {
        _depth.stringValue = @"";
    }
    [self layout];
}

- (void)refreshCaseReview {
    if ([_caseReview refresh]) {
        if (_caseReview.rejected) _reviewOutline.state = NSControlStateValueOff;
        [self showCaseReviewState];
    }
}

- (void)applicationDidBecomeActive:(NSNotification*)notification {
    (void)notification;
    [self refreshCaseReview];
}

- (void)matchCase:(id)sender {
    (void)sender;
    LFContourReview* review = _caseReview;
    [review clearAppointment];
    [self showCaseReviewState];
    [review promptForAppointmentInWindow:_window completion:^(BOOL matched) {
        if (self->_caseReview != review) return;
        if (matched) self->_reviewOutline.state = review.rejected ? NSControlStateValueOff : NSControlStateValueOn;
        [self showCaseReviewState];
    }];
}

- (void)reviewContour:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    LFContourReview* review = _caseReview;
    [review promptForDecisionInWindow:_window completion:^(BOOL saved) {
        (void)saved;
        if (self->_caseReview != review) return;
        if (review.rejected) self->_reviewOutline.state = NSControlStateValueOff;
        [self showCaseReviewState];
    }];
}

- (void)reviewNumbering:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_case || !_caseReview.matchesAppointment) return;
    LFContourReview* review = _caseReview;
    [review promptForNumberingInWindow:_window scan:*_case completion:^{
        if (self->_caseReview == review) [self showCaseReviewState];
    }];
}

- (void)updateReviewSlice:(id)sender {
    (void)sender;
    if (!_caseReview.matchesAppointment || _caseReview.canPresent) return;
    const Plane plane = _shot.plane;
    const unsigned index = _slider.integerValue;
    const BOOL outline = _reviewOutline.state == NSControlStateValueOn;
    const auto data = _case->scanImage(plane, index, outline);
    _sourceImage.image = caseMRIImage(data);
    lf_bytes_drop(data.rgba);
    setOrientation(_sourceLeft, _sourceRight, plane, true);
    [self showSlicePosition:plane index:index];
    _sourceImage.accessibilityLabel = _depth.stringValue;
    if (outline && index == _case->findingSlice(plane)) [_caseReview inspectPlane:plane];
}

- (void)showSlicePosition:(Plane)plane index:(unsigned)index {
    const char* orientation[] = {"R", "A", "S"};
    _depth.stringValue = [NSString stringWithFormat:@"%u of %u · %s %.2f mm", index + 1, _case->sliceCount(plane),
        orientation[CaseData::normal(plane)], _case->rasPosition(plane, index)];
    _depth.toolTip = _depth.stringValue;
}

- (void)setStepLabels:(NSArray<NSString*>*)labels {
    _steps.segmentCount = labels.count;
    for (NSInteger i = 0; i < _steps.segmentCount; ++i) [_steps setLabel:labels[i] forSegment:i];
}

- (void)enterBody {
    if (_case && !_caseReview.canPresent) return;
    if (_case) {
        if (!_portrait) _portrait = std::make_unique<Portrait>(_assets);
        if (!_inBody || !_bodyIsPortrait) _portrait->show(*_view);
    } else if (!_inBody || _bodyIsPortrait) {
        _bodyAtlas->show(*_view);
    }
    _bodyIsPortrait = bool(_case);
    _inBody = true;
    _rendererActive = YES;
    _reviewOutline.hidden = YES;
    _steps.hidden = _play.hidden = _fit.hidden = NO;
    _shot = {};
    _shot.pose = _bodyIsPortrait ? _portrait->overview() : _bodyAtlas->overview();
    [self setCaseControls:NO];
    _clinical.enabled = bool(_case);
    _bodyCard.hidden = NO;
    _fullMap.hidden = _nerveLegend.hidden = _bodyIsPortrait;
    _skin.maxValue = _bodyIsPortrait ? Portrait::skinOpacity : 0.88;
    _skin.floatValue = _bodyIsPortrait ? Portrait::skinOpacity : bodySkinOpacity;
    _mapOpacity = 1.0f;
    _fullMap.state = NSControlStateValueOn;
    const BodyFrame opening{_shot.pose, _skin.floatValue};
    if (_bodyIsPortrait) _portrait->apply(*_view, opening);
    else _bodyAtlas->apply(*_view, opening);
    if (!_case) _source.stringValue = @"Reference anatomy · SPARC · CC BY 4.0";
    if (_case) {
        _heading.stringValue = @"Reference body · Visible Human Project";
        _body.stringValue = _sceneNumber == 1 ? @"Start with a reference body, then see where the growth sits near the inner ear in this case."
            : @"Start with a reference body, then see where the growth sits beside the brain in this case.";
        [self setStepLabels:@[@"Body", @"Brain", @"Finding", @"Scan"]];
    } else if (_sceneNumber == 3) {
        _title.stringValue = @"Cervical nerves";
        _heading.stringValue = @"From the body to the neck";
        _body.stringValue = @"Nerves branch from the spine to the rest of the body. Follow them up to the neck to see the small branches next to the spinal cord.";
        [self setStepLabels:@[@"Body", @"Neck", @"Rootlets", @"Cord"]];
    } else {
        _title.stringValue = @"Whole body anatomy";
        _heading.stringValue = @"Nerves and organs";
        _body.stringValue = @"Turn the body to see where the nerves run. Choose a region to move closer.";
        [self setStepLabels:@[@"Body", @"Head", @"Neck", @"Heart"]];
    }
    _steps.selectedSegment = 0;
    _steps.accessibilityLabel = @"Walkthrough step";
    _play.title = (_case || _sceneNumber == 3) ? @"Play walkthrough" : @"Play orbit";
    [self applyShot];
}

- (void)enterCase:(int)step {
    if (!_caseReview.canPresent) return;
    _view->showCase(*_case);
    _rendererActive = YES;
    _inBody = false;
    _bodyCard.hidden = _reviewOutline.hidden = YES;
    _steps.hidden = _play.hidden = _fit.hidden = NO;
    NSString* anatomy = _caseReview.requiresLumbarNumbering ? @"Lumbar spine" : @"Whole brain";
    [self setStepLabels:_sceneNumber == localCaseScene ? @[anatomy, @"Finding", @"Scan"]
        : @[@"Body", @"Brain", @"Finding", @"Scan"]];
    _lastSlice = -1.0f;
    _lastCut = false;
    _shot = caseShot(*_case, step);
    if (step == 2) [self focusSourceSlice:_shot];
    [self showStep:step];
    [self applyShot];
}

- (void)loadAnatomy:(BOOL)cervical {
    loadReference(*_view, _assets, cervical);
    _rendererActive = YES;
    _steps.hidden = _play.hidden = _fit.hidden = NO;
    _inBody = false;
    _bodyCard.hidden = YES;
    _case.reset();
    _sceneNumber = cervical ? 3 : 2;
    _title.stringValue = cervical ? @"Cervical nerves" : @"Cortical folds";
    _heading.stringValue = @"Reference anatomy";
    _body.stringValue = cervical ? @"These small nerve branches enter the back of the spinal cord. Turn the model to see them on both sides."
        : @"These folds give the brain’s outer layer more surface area. Turn the model to see the two halves and the deep grooves between folds.";
    _source.stringValue = cervical ? @"Spine Generic MRI, C2–C8  ·  CC BY 4.0" : @"Lüsebrink et al. 7 T MRI study  ·  CC0";
    [self setCaseControls:NO];
    [self setStepLabels:cervical ? @[@"Body", @"Neck", @"Rootlets", @"Cord"] : @[@"Both", @"Left", @"Right"]];
    _steps.selectedSegment = cervical ? 1 : 0;
    _play.title = cervical ? @"Play walkthrough" : @"Play orbit";
    _shot = {};
    _shot.pose = cervical ? Pose{{}, 3.2f, 0.10f, 0.49f} : Pose{{}, 0.90f, 0.54f, 0.30f};
    [self applyShot];
}

- (void)enterPhotographs {
    if (!_photos) _photos = std::make_unique<PhotoAtlas>(_assets);
    [self cancelMotion];
    _photos->show(*_view);
    _rendererActive = YES;
    _steps.hidden = _play.hidden = _fit.hidden = NO;
    _case.reset();
    _sceneNumber = photoScene;
    _inBody = false;
    _bodyCard.hidden = YES;
    [self setCaseControls:YES];
    _planes.hidden = YES;
    _export.hidden = YES;
    _title.stringValue = @"Head and neck";
    _source.stringValue = @"Visible Human Project · 1994 specimen\nCourtesy of the U.S. National Library of Medicine";
    [self setStepLabels:@[@"Brain", @"Skull base", @"Neck"]];
    [self showPhotographStep:0];
    _play.title = @"Play section tour";
    _lastSlice = -1.0f;
    _shot = _photos->shot(0);
    [self applyShot];
}

- (void)showPhotographStep:(int)stage {
    _stageNumber = stage;
    _steps.selectedSegment = stage;
}

- (void)describePhotograph {
    const auto stage = _photos->sectionLandmark(_shot.index);
    NSString* heading = @"Color cross-section";
    NSString* body = @"The photograph on the left shows the same level as the cut in the 3D view.";
    if (!_shot.cut) {
        heading = @"Whole specimen";
        body = @"Turn the model to see the outside, or turn on the cut to look inside.";
    } else if (stage >= 0) {
        heading = @[@"Brain and skull", @"Base of the skull", @"Spinal cord in the neck"][stage];
        body = @[
            @"This section shows the brain inside the skull. The color comes from photographs of a human specimen.",
            @"Here the back of the brain sits behind the air spaces near the base of the skull. Blue is material used to prepare the specimen.",
            @"The bony ring near the center surrounds the spinal cord. The dark red areas are neck muscles."
        ][stage];
    }
    if (![_heading.stringValue isEqualToString:heading]) {
        _heading.stringValue = heading;
        _body.stringValue = body;
    }
}

- (void)setCaseControls:(BOOL)visible {
    for (NSView* item in @[_scanCard, _cut, _planes, _slider, _depth, _export]) item.hidden = !visible;
    _steps.accessibilityLabel = visible || _case ? @"Walkthrough step" : @"Anatomy layers";
    _clinical.enabled = visible || _case;
    _preview.accessibilityLabel = _sceneNumber == photoScene ? @"Color photograph of the selected section"
        : @"Color section from the same MRI";
    [self layout];
}

- (void)openCase:(id)sender {
    (void)sender;
    auto* panel = [NSOpenPanel openPanel];
    panel.title = @"Open a prepared LupaFrame case";
    panel.allowsMultipleSelection = NO;
    panel.canChooseDirectories = NO;
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result != NSModalResponseOK) return;
        [self clearCasePresentation];
        self->_localPath.clear();
        self->_sceneNumber = localCaseScene;
        [self->_selector selectItemAtIndex:-1];
        if (![panel.URL.pathExtension.lowercaseString isEqualToString:@"lfcase"]) {
            self->_scanMessage.stringValue = @"Choose a prepared .lfcase file.";
            return;
        }
        try {
            std::filesystem::path path(panel.URL.fileSystemRepresentation);
            [self loadCase:path name:textFrom(path.stem().string()) scene:localCaseScene];
            self->_localPath = std::move(path);
            if ([self->_selector indexOfItemWithTag:42] < 0) {
                [self->_selector addItemWithTitle:@"Local case"];
                self->_selector.lastItem.tag = 42;
            }
            [self->_selector selectItemWithTag:42];
        } catch (const std::exception& error) {
            [self clearCasePresentation];
            self->_scanMessage.stringValue = @"This case could not be opened.";
            [self report:textFrom(error.what())];
        }
    }];
}

- (void)showStep:(int)step {
    if (!_case) return;
    _stageNumber = step;
    _steps.selectedSegment = step + (_sceneNumber == localCaseScene ? 0 : 1);
    [self setCaseControls:step == 2];
    NSString* anatomy = _caseReview.requiresLumbarNumbering ? @"The lumbar spine" : @"The whole brain";
    NSString* finding = _caseReview.requiresLumbarNumbering
        ? [NSString stringWithFormat:@"Finding at %@", _caseReview.numberingLevel] : @"Where the finding sits";
    _heading.stringValue = @[anatomy, finding, @"Source MRI"][step];
    _body.stringValue = step == 0 ? @"This 3D model comes from the scan for this case. Turn it to see both sides."
        : step == 1 ? textFrom(_case->notes().overview)
        : @"Move through the approved MRI. The red area marks where the finding crosses each slice.";
}

- (void)chooseShot:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_rendererActive) return;
    [self cancelMotion];
    const auto selected = _steps.selectedSegment;
    if (selected < 0) return;
    _from = _shot;
    if (_case) {
        const int step = int(selected) - (_sceneNumber == localCaseScene ? 0 : 1);
        if (step < 0) {
            [self enterBody];
            return;
        }
        if (_inBody) {
            [self enterCase:step];
            return;
        }
        _to = caseShot(*_case, step);
        [self showStep:step];
        if (step == 2) {
            // Keep the selected plane and start on its source slice before moving the camera.
            [self focusSourceSlice:_to];
            _from.plane = _to.plane;
            _from.index = _to.index;
            _from.cut = _to.cut;
            _shot = _from;
            [self applyShot];
        }
    } else if (_sceneNumber == photoScene) {
        _to = _photos->shot(int(selected));
        [self showPhotographStep:int(selected)];
    } else if (_sceneNumber == bodyScene) {
        if (selected == 0) {
            [self enterBody];
            return;
        }
        const std::array regions{BodyRegion::Head, BodyRegion::Neck, BodyRegion::Heart};
        _bodyRoute = regions[selected - 1];
        _bodyFrom = {_shot.pose, _skin.floatValue, _mapOpacity};
        _playing = true;
        _playStart = NSProcessInfo.processInfo.systemUptime;
        _play.title = @"Pause move";
        return;
    } else {
        const bool cervical = _sceneNumber == 3;
        if (cervical && selected == 0) {
            [self enterBody];
            return;
        }
        if (cervical && _inBody) {
            [self loadAnatomy:YES];
            _steps.selectedSegment = selected;
            _from = _shot;
        }
        for (unsigned layer = 0; layer < (cervical ? 8 : 2); ++layer) {
            const bool visible = cervical ? (selected == 1 || (selected == 2 ? layer > 0 : layer == 0))
                : (selected == 0 || layer == static_cast<unsigned>(selected - 1));
            _view->showLayer(layer, visible);
        }
        _to = _shot;
        _to.pose.center = {};
        if (cervical) {
            _to.pose.distance = selected == 2 ? 0.28f : 0.49f;
            if (selected == 2) {
                _to.pose.center[2] = 0.026f;
                _to.pose.yaw = 3.2f;
            }
        } else {
            _to.pose.distance = selected ? 0.23f : 0.30f;
            if (selected) _to.pose.center[0] = selected == 1 ? -0.038f : 0.038f;
        }
    }
    _transitionStart = NSProcessInfo.processInfo.systemUptime;
    _transition = true;
}

- (void)cancelMotion {
    _transition = _playing = false;
    _pausedAt.reset();
    _bodyRoute.reset();
    _handoff.alphaValue = 0.0;
    _play.title = (_case || _sceneNumber == 3) ? @"Play walkthrough"
        : _sceneNumber == photoScene ? @"Play section tour" : @"Play orbit";
}

- (void)play:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_rendererActive) return;
    const double now = NSProcessInfo.processInfo.systemUptime;
    const bool guided = _case || _sceneNumber == 3;
    if (_playing) {
        _pausedAt = now - _playStart;
        _playing = false;
        _play.title = guided ? @"Resume walkthrough" : _sceneNumber == photoScene ? @"Resume section tour"
            : _bodyRoute ? @"Resume move" : @"Resume orbit";
        return;
    }
    if (_pausedAt) {
        _playStart = now - *_pausedAt;
        _pausedAt.reset();
    } else {
        if (guided && _sceneNumber != localCaseScene) {
            [self enterBody];
            _bodyRoute = _case ? focusForDemo(*_case, _sceneNumber == 1) : BodyRegion::Neck;
            _bodyFrom = {_shot.pose, _skin.floatValue, _mapOpacity};
        }
        _from = _shot;
        _playStart = NSProcessInfo.processInfo.systemUptime;
    }
    _transition = false;
    _playing = true;
    _play.title = guided ? @"Pause walkthrough" : _sceneNumber == photoScene ? @"Pause section tour"
        : _bodyRoute ? @"Pause move" : @"Pause orbit";
}

- (void)toggleQuality:(id)sender {
    (void)sender;
    if (!_view) return;
    _quality = _detail.state == NSControlStateValueOn;
    _view->setQuality(_quality ? Quality::Detail : Quality::Interactive);
    _refreshFrames = 12;
}

- (void)fit:(id)sender {
    (void)sender;
    if (!_rendererActive) return;
    [self cancelMotion];
    if (_inBody) {
        [self enterBody];
        return;
    }
    if (_case) _shot.pose.distance = caseShot(*_case, _stageNumber).pose.distance;
    else if (_sceneNumber == photoScene)
        _shot.pose = _shot.cut ? _photos->sectionPose(_stageNumber, _shot.index) : PhotoAtlas::wholePose;
    else _shot.pose = _sceneNumber == 3 ? Pose{{}, 3.2f, 0.10f, 0.49f} : Pose{{}, 0.90f, 0.54f, 0.30f};
    [self applyShot];
}

- (void)orbit:(NSEvent*)event {
    if (!_rendererActive) return;
    [self cancelMotion];
    _shot.pose.yaw -= event.deltaX * 0.008f;
    _shot.pose.pitch = std::clamp(_shot.pose.pitch + float(event.deltaY) * 0.008f, -1.45f, 1.45f);
    _view->setPose(_shot.pose);
    _refreshFrames = 5;
}

- (void)zoom:(NSEvent*)event {
    if (!_rendererActive) return;
    [self cancelMotion];
    _shot.pose.distance = std::clamp(_shot.pose.distance * std::exp(-float(event.scrollingDeltaY) * 0.008f),
        0.075f, _inBody ? 4.5f : 0.90f);
    _view->setPose(_shot.pose);
    _refreshFrames = 5;
}

- (void)changeSkin:(id)sender {
    (void)sender;
    if (!_inBody) return;
    [self cancelMotion];
    _view->setLayerOpacity(0, _skin.floatValue);
    _refreshFrames = 7;
}

- (void)changeMap:(id)sender {
    (void)sender;
    if (!_inBody) return;
    [self cancelMotion];
    _mapOpacity = _fullMap.state == NSControlStateValueOn ? 1.0f : 0.13f;
    _bodyAtlas->apply(*_view, {_shot.pose, _skin.floatValue, _mapOpacity});
    _refreshFrames = 7;
}

- (void)toggleCut:(id)sender {
    (void)sender;
    if (!_case && _sceneNumber != photoScene) return;
    [self cancelMotion];
    _shot.cut = _cut.state == NSControlStateValueOn;
    if (_sceneNumber == photoScene)
        _shot.pose = _shot.cut ? _photos->sectionPose(_stageNumber, _shot.index) : PhotoAtlas::wholePose;
    [self applyShot];
}

- (void)focusSourceSlice:(Shot&)shot {
    shot.plane = _sourcePlane;
    shot.index = _case->findingSlice(shot.plane);
    shot.cut = true;
    const std::array<float, 3> yaws{0.02f, -0.13f, 1.38f};
    const std::array<float, 3> pitches{1.22f, 0.08f, 0.19f};
    const auto plane = static_cast<unsigned>(shot.plane);
    shot.pose.yaw = yaws.at(plane);
    shot.pose.pitch = pitches.at(plane);
}

- (void)changePlane:(id)sender {
    (void)sender;
    if (!_case) return;
    [self cancelMotion];
    _sourcePlane = static_cast<Plane>(_planes.selectedSegment);
    [self focusSourceSlice:_shot];
    if (!_rendererActive) {
        _slider.maxValue = _case->sliceCount(_shot.plane) - 1;
        _slider.integerValue = _shot.index;
        [self updateReviewSlice:nil];
        return;
    }
    [self applyShot];
}

- (void)scrollSection:(id)sender {
    (void)sender;
    if (!_case && _sceneNumber != photoScene) return;
    if (_case && !_rendererActive) {
        [self updateReviewSlice:nil];
        return;
    }
    [self cancelMotion];
    if (_sceneNumber == photoScene) {
        const auto landmark = _photos->sectionLandmark(_slider.intValue);
        if (landmark >= 0) [self showPhotographStep:landmark];
        else _steps.selectedSegment = -1;
        if (_shot.cut) {
            const auto delta = _photos->sectionPosition(_slider.intValue) - _photos->sectionPosition(_shot.index);
            _shot.pose.center[2] += delta * 0.001f;
        } else {
            _shot.pose = _photos->sectionPose(_stageNumber, _slider.intValue);
        }
    }
    _shot.index = _slider.intValue;
    _shot.cut = true;
    [self applyShot];
}

- (void)applyShot {
    if (!_rendererActive) return;
    _view->setPose(_shot.pose);
    _refreshFrames = 7;
    if (_sceneNumber == photoScene) {
        if (_lastSlice != _shot.index || _lastCut != _shot.cut) {
            _pixels = _photos->section(_shot.index);
            if (_shot.cut) _view->setSection(Plane::Axial, _photos->sectionPosition(_shot.index), _pixels);
            else _view->clearSection();
            const auto [left, top, width, height] = _photos->previewBounds();
            const ScanCrop crop{left, top, width, height};
            _preview.image = scanImage(_pixels, Plane::Axial, &crop);
            _sliceLabel.stringValue = @"Photograph from above";
            setOrientation(_sliceLeft, _sliceRight, Plane::Axial);
            _cut.state = _shot.cut ? NSControlStateValueOn : NSControlStateValueOff;
            _slider.maxValue = _photos->sliceCount() - 1;
            _slider.floatValue = _shot.index;
            _depth.stringValue = [NSString stringWithFormat:@"#%u", _photos->nearestSource(_shot.index)];
            [self describePhotograph];
            _lastSlice = _shot.index;
            _lastCut = _shot.cut;
        }
        return;
    }
    if (!_case || _inBody) return;
    _view->setBrainOpacity(_stageNumber == 2 ? 1.0f : _shot.brainOpacity);
    if (_stageNumber != 2) {
        if (_lastCut) _view->clearSection();
        _lastCut = false;
        return;
    }
    if (_lastSlice != _shot.index || _lastPlane != _shot.plane || _lastCut != _shot.cut) {
        _pixels = _case->section(_shot.plane, _shot.index);
        if (_shot.cut) _view->setSection(*_case, _shot.plane, _shot.index, _pixels);
        else _view->clearSection();
        const int plane = static_cast<int>(_shot.plane);
        _preview.image = scanImage(_pixels, _shot.plane, &_crops[plane]);
        _lastSlice = _shot.index;
        _lastPlane = _shot.plane;
        _lastCut = _shot.cut;
        _planes.selectedSegment = plane;
        _sliceLabel.stringValue = @[@"Top section", @"Front section", @"Side section"][plane];
        setOrientation(_sliceLeft, _sliceRight, _shot.plane);
        _cut.state = _shot.cut ? NSControlStateValueOn : NSControlStateValueOff;
        _slider.maxValue = _case->sliceCount(_shot.plane) - 1;
        _slider.floatValue = _shot.index;
        [self showSlicePosition:_shot.plane index:unsigned(std::lround(_shot.index))];
    }
}

- (void)frame:(id)callback {
    (void)callback;
    if (!_rendererActive && !_caseReview) return;
    try {
        const auto now = NSProcessInfo.processInfo.systemUptime;
        if (_caseReview && now - _lastReviewCheck >= 1.0) {
            _lastReviewCheck = now;
            [self refreshCaseReview];
        }
        if (!_rendererActive) return;
        if (_playing) [self advancePlayback:now - _playStart];
        else if (_transition) {
            const auto time = (now - _transitionStart) / 1.65;
            const auto last = _case ? _case->sliceCount(_to.plane) - 1
                : _sceneNumber == photoScene ? _photos->sliceCount() - 1 : 0;
            _shot = blendShot(_from, _to, time, last);
            [self applyShot];
            if (time >= 1.0) _transition = false;
        }
        if (_refreshFrames <= 0 || !_window.visible || _window.miniaturized) return;
        const auto size = _canvas.bounds.size;
        if (size.width <= 0 || size.height <= 0) return;
        const auto limit = _quality ? 1600.0 : 1280.0;
        const auto scale = std::min(_window.backingScaleFactor, limit / std::max(size.width, size.height));
        const unsigned width = std::lround(size.width * scale), height = std::lround(size.height * scale);
        CAMetalLayer* drawable = (CAMetalLayer*)_canvas.layer;
        const auto pixels = CGSizeMake(width, height);
        if (!CGSizeEqualToSize(drawable.drawableSize, pixels)) drawable.drawableSize = pixels;
        if (_view->render(width, height)) {
            --_refreshFrames;
            _scanStage.hidden = YES;
            _canvasNote.hidden = NO;
        }
    } catch (const std::exception& error) {
        [self cancelMotion];
        _refreshFrames = 0;
        [self report:textFrom(error.what())];
    }
}

- (void)advancePlayback:(double)seconds {
    if (_sceneNumber == photoScene) {
        const auto stage = PhotoAtlas::tourStage(seconds);
        if (stage != _stageNumber) [self showPhotographStep:stage];
        _shot = _photos->tour(seconds);
        [self applyShot];
        if (seconds >= PhotoAtlas::duration) [self cancelMotion];
        return;
    }
    if (_bodyRoute) {
        const bool toDetail = _case || _sceneNumber == 3;
        const auto length = _case ? Portrait::duration : bodyOpeningLength;
        _handoff.alphaValue = _case ? Portrait::handoff(seconds) : toDetail ? handoffOpacity(seconds) : 0.0;
        if (seconds < length || !toDetail) {
            const auto body = _case ? _portrait->approach(*_bodyRoute, seconds, &_bodyFrom)
                : _bodyAtlas->approach(*_bodyRoute, seconds, &_bodyFrom);
            _shot.pose = body.pose;
            _skin.floatValue = body.skinOpacity;
            _mapOpacity = body.mapOpacity;
            _fullMap.state = _mapOpacity >= 0.96f ? NSControlStateValueOn : NSControlStateValueOff;
            if (_bodyIsPortrait) _portrait->apply(*_view, body);
            else _bodyAtlas->apply(*_view, body);
            _refreshFrames = 7;
            if (seconds >= length) [self cancelMotion];
            return;
        }
        if (_inBody) {
            if (_case) [self enterCase:0];
            else [self loadAnatomy:YES];
            _from = _shot;
            _play.title = @"Pause walkthrough";
        }
        seconds -= length;
    }

    if (_case) {
        const double time = _bodyRoute ? seconds : seconds - walkthroughLeadIn;
        if (time < 0) {
            const auto opening = walkthroughFrame(*_case, 0);
            _shot = blendShot(_from, opening, 1.0 + time / walkthroughLeadIn, _case->sliceCount(opening.plane) - 1);
        } else {
            _shot = walkthroughFrame(*_case, time);
        }
        const int stage = walkthroughStage(time);
        if (_stageNumber != stage) [self showStep:stage];
        [self applyShot];
        if (time >= walkthroughLength) [self cancelMotion];
        return;
    }

    const float t = std::clamp(float(seconds / (_bodyRoute ? 5.4 : 9.0)), 0.0f, 1.0f);
    const float progress = t * t * (3.0f - 2.0f * t);
    _shot = _from;
    if (_bodyRoute && _sceneNumber == 3) {
        _shot.pose.yaw += 0.48f * std::sin(std::numbers::pi_v<float> * progress);
        _shot.pose.center[2] = 0.022f * progress;
        _shot.pose.distance = std::lerp(_from.pose.distance, 0.31f, progress);
    } else {
        _shot.pose.yaw += 5.65f * progress;
    }
    [self applyShot];
    if (t >= 1.0f) [self cancelMotion];
}

- (void)exportSection:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    if (!_caseReview.canPresent) return;
    [self cancelMotion];
    _shot.index = std::round(_shot.index);
    [self applyShot];
    const auto plane = _shot.plane;
    const auto index = static_cast<unsigned>(_shot.index);
    auto* panel = [NSSavePanel savePanel];
    panel.nameFieldStringValue = @"LupaFrame-section.stl";
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result != NSModalResponseOK) return;
        [self refreshCaseReview];
        if (!self->_caseReview.canPresent) return;
        try {
            self->_case->saveSection(panel.URL.fileSystemRepresentation, plane, index);
        } catch (const std::exception& error) { [self report:textFrom(error.what())]; }
    }];
}

- (void)clinician:(id)sender {
    (void)sender;
    [self refreshCaseReview];
    const bool photograph = _sceneNumber == photoScene;
    if (!_rendererActive || (!_case && !photograph)) return;
    [self cancelMotion];
    if (_inBody) [self enterCase:1];
    _shot.index = std::round(_shot.index);
    [self applyShot];
    NSString* description;
    NSString* url;
    if (photograph) {
        const auto& grid = _photos->grid();
        description = [NSString stringWithFormat:
            @"Visible Human Project · 1994 male series\nAxial photograph a_vm%u.png\n\nGrid %u × %u × %u\n"
             "Spacing %.2f × %.2f × %.2f mm (RAS)\n\n"
             "The outline was reconstructed from the sections. Blue preparation material remains visible in some spaces.\n\n"
             "Courtesy of the U.S. National Library of Medicine",
            _photos->nearestSource(_shot.index), grid.dimensions[0], grid.dimensions[1], grid.dimensions[2],
            grid.spacing_mm[0], grid.spacing_mm[1], grid.spacing_mm[2]];
        url = @"https://www.nlm.nih.gov/research/visible/getting_data.html";
    } else {
        const auto notes = _case->notes();
        const auto& grid = _case->volume();
        description = [NSString stringWithFormat:
            @"%@\n%@  ·  %@\n\nVolume %.2f mL\nGrid %u × %u × %u\nSpacing %.2f × %.2f × %.2f mm\n"
             "Finding RAS %.1f, %.1f, %.1f mm\n\n%@\n\n%@",
            textFrom(notes.collection), textFrom(notes.sequence), textFrom(notes.licence), grid.finding_volume_ml,
            grid.dimensions[0], grid.dimensions[1], grid.dimensions[2], grid.spacing_mm[0], grid.spacing_mm[1], grid.spacing_mm[2],
            grid.ras_origin_mm[0] + grid.finding_voxel[0] * grid.spacing_mm[0],
            grid.ras_origin_mm[1] + grid.finding_voxel[1] * grid.spacing_mm[1],
            grid.ras_origin_mm[2] + grid.finding_voxel[2] * grid.spacing_mm[2],
            textFrom(notes.segmentation), textFrom(notes.preparation)];
        url = textFrom(notes.sourceUrl);
    }
    const NSRect rect = NSMakeRect(0, 0, 760, 492);
    _clinician = [[NSPanel alloc] initWithContentRect:rect styleMask:NSWindowStyleMaskTitled
        backing:NSBackingStoreBuffered defer:NO];
    _clinician.title = @"Clinician details";
    auto* panel = _clinician.contentView;
    surface(panel, 0x171f2b);
    auto* heading = label(photograph ? @"Source photograph" : @"Source MRI and segmentation", 21, ink, NSFontWeightSemibold);
    heading.frame = NSMakeRect(22, 438, 690, 31);
    auto* image = [NSImageView new];
    const auto section = photograph ? _pixels : _case->section(_shot.plane, _shot.index);
    const ScanCrop full{0, 0, section.width, section.height};
    image.image = scanImage(section, _shot.plane, photograph ? &full : nullptr);
    image.imageScaling = NSImageScaleProportionallyUpOrDown;
    image.frame = NSMakeRect(22, 57, 346, 363);
    image.accessibilityLabel = photograph ? @"Source photograph at the current section"
        : @"Grayscale scan at the current section";
    surface(image, 0x060910, 8);
    auto* left = label(@"", 12, muted, NSFontWeightMedium);
    auto* right = label(@"", 12, muted, NSFontWeightMedium);
    setOrientation(left, right, _shot.plane);
    left.frame = NSMakeRect(32, 34, 20, 19);
    right.frame = NSMakeRect(338, 34, 20, 19);
    right.alignment = NSTextAlignmentRight;
    auto* metadata = paragraph(description, 12, ink);
    metadata.frame = NSMakeRect(384, 60, 354, 360);
    metadata.selectable = YES;
    auto* source = label(url, 11, muted);
    source.selectable = YES;
    source.frame = NSMakeRect(384, 39, 351, 17);
    auto* close = button(@"Done", self, @selector(closeClinician:));
    close.frame = NSMakeRect(649, 7, 92, 29);
    for (NSView* item in @[heading, image, left, right, metadata, source, close]) [panel addSubview:item];
    [_window beginSheet:_clinician completionHandler:nil];
}

- (void)closeClinician:(id)sender { (void)sender; [_window endSheet:_clinician]; _clinician = nil; }
@end

int main(int argc, const char** argv) {
    @autoreleasepool {
        if (argc == 3 && (strcmp(argv[1], "--benchmark") == 0 || strcmp(argv[1], "--record") == 0 ||
                          strcmp(argv[1], "--record-film") == 0)) {
            try {
                const auto mode = strcmp(argv[1], "--record") == 0 ? CaptureMode::Walkthrough
                    : strcmp(argv[1], "--record-film") == 0 ? CaptureMode::Film : CaptureMode::Benchmark;
                return runBenchmark(NSBundle.mainBundle.resourcePath.fileSystemRepresentation, argv[2], mode);
            } catch (const std::exception& error) { std::fprintf(stderr, "%s\n", error.what()); return 1; }
        }
        if ((argc == 2 || argc == 3) && strcmp(argv[1], "--check-case-review") == 0) {
            try {
                return checkCaseReviews(NSBundle.mainBundle.resourcePath.fileSystemRepresentation, argc == 3 ? argv[2] : "");
            } catch (const std::exception& error) { std::fprintf(stderr, "%s\n", error.what()); return 1; }
        }
        if (argc == 5 && strcmp(argv[1], "--check-dated-case-review") == 0) {
            try {
                return checkDatedCaseReviews(argv[2], argv[3], argv[4]);
            } catch (const std::exception& error) { std::fprintf(stderr, "%s\n", error.what()); return 1; }
        }
        if (argc == 5 && strcmp(argv[1], "--check-lumbar-review") == 0) {
            try {
                return checkLumbarReviews(argv[2], argv[3], argv[4]);
            } catch (const std::exception& error) { std::fprintf(stderr, "%s\n", error.what()); return 1; }
        }
        if (argc == 3 && strcmp(argv[1], "--check-procedure") == 0) {
            try {
                return checkProcedure(NSBundle.mainBundle.resourcePath.fileSystemRepresentation, argv[2]);
            } catch (const std::exception& error) { std::fprintf(stderr, "%s\n", error.what()); return 1; }
        }
        NSApplication* app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        auto* mainMenu = [NSMenu new];
        auto* appItem = [NSMenuItem new];
        appItem.submenu = [[NSMenu alloc] initWithTitle:@"LupaFrame"];
        [appItem.submenu addItemWithTitle:@"Quit LupaFrame" action:@selector(terminate:) keyEquivalent:@"q"];
        [mainMenu addItem:appItem];
        app.mainMenu = mainMenu;
        const auto args = NSProcessInfo.processInfo.arguments;
        const bool consultation = [args containsObject:@"--consultation"] || [args containsObject:@"--cortex"];
        id<NSApplicationDelegate> delegate;
        if (consultation) delegate = [LupaApp new];
        else if ([args containsObject:@"--exposure"]) delegate = makeProcedureApp();
        else delegate = makeProcedureLibraryApp();
        app.delegate = delegate;
        [app run];
    }
    return 0;
}

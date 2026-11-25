#include "Benchmark.h"
#include "BodyAtlas.h"
#include "PhotoAtlas.h"
#include "Portrait.h"
#include "Reference.h"
#include "Walkthrough.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <numbers>
#include <stdexcept>

namespace {
void writeFrame(std::ostream& output, const std::vector<uint8_t>& frame, unsigned width, unsigned height,
                float handoff = 0.0f) {
    output << "P6\n" << width << " " << height << "\n255\n";
    std::vector<uint8_t> row(size_t(width) * 3);
    for (unsigned y = 0; y < height; ++y) {
        for (unsigned x = 0; x < width; ++x) {
            const size_t index = (size_t(y) * width + x) * 4;
            auto* pixel = row.data() + size_t(x) * 3;
            std::copy_n(frame.data() + index, 3, pixel);
            if (handoff > 0.0f) {
                constexpr std::array backdrop{8.0f, 14.0f, 24.0f};
                for (unsigned i = 0; i < backdrop.size(); ++i) pixel[i] = uint8_t(std::lerp(float(pixel[i]), backdrop[i], handoff));
            }
        }
        output.write(reinterpret_cast<char*>(row.data()), row.size());
    }
    if (!output) throw std::runtime_error("Could not save a verification frame.");
}

void saveFrame(const std::filesystem::path& path, const std::vector<uint8_t>& frame, unsigned width, unsigned height,
               float handoff = 0.0f) {
    std::ofstream file(path, std::ios::binary);
    writeFrame(file, frame, width, height, handoff);
}

void verifyMovingSection(const CaseData& data) {
    const auto& grid = data.volume();
    const auto& p = grid.finding_voxel;
    const auto& d = grid.dimensions;
    const std::array<size_t, 3> strides{1, d[0], size_t(d[0]) * d[1]};
    const size_t center = p[0] + p[1] * strides[1] + p[2] * strides[2];
    for (const auto plane : {Plane::Axial, Plane::Coronal, Plane::Sagittal}) {
        const auto axis = CaseData::normal(plane);
        if (d[axis] < 2) continue;
        const bool forward = p[axis] + 1 < d[axis];
        const size_t next = forward ? center + strides[axis] : center - strides[axis];
        const auto slice = data.section(plane, p[axis] + (forward ? 0.25f : -0.25f));
        const auto [u, v] = CaseData::axes(plane);
        const size_t pixel = p[u] + size_t(slice.width) * p[v];
        const auto expected = std::lround(0.75 * grid.signal[center] + 0.25 * grid.signal[next]);
        if (std::abs(long(slice.grayscale[pixel]) - expected) > 1 || slice.color[pixel * 4 + 1] >= 108 ||
            slice.color[pixel * 4 + 3] != 255)
            throw std::runtime_error("The moving scan section diverged from the source volume.");
    }
}
}

int runBenchmark(const std::filesystem::path& assets, const std::filesystem::path& output, CaptureMode mode) {
    using Clock = std::chrono::steady_clock;
    const bool film = mode == CaptureMode::Film;
    const unsigned width = film ? 2880 : 1600, height = film ? 1800 : 1000;
    const bool fifo = mode != CaptureMode::Benchmark && std::filesystem::is_fifo(output);
    if (!fifo) std::filesystem::create_directories(output);
    CaseData mainCase(assets / "case");
    CaseData secondCase(assets / "case" / "schwannoma");
    if (!mainCase.checkAlignment() || !secondCase.checkAlignment())
        throw std::runtime_error("The tumor and MRI points differ on a VTK section.");
    verifyMovingSection(mainCase);
    verifyMovingSection(secondCase);
    std::puts("Both cases agree with the source at whole and fractional depths in all three VTK planes.");
    BodyAtlas body(assets);
    if (focusForDemo(secondCase, true) != BodyRegion::RightEar)
        throw std::runtime_error("The reviewed right-sided case selected a different atlas region.");
    AnatomyView view(assets, nullptr, width, height);
    auto stream = fifo ? std::ofstream(output, std::ios::binary) : std::ofstream{};
    auto capture = [&](const std::filesystem::path& name, float handoff = 0.0f) {
        std::vector<uint8_t> pixels;
        if (!view.render(width, height, &pixels)) throw std::runtime_error("Could not render the scene.");
        view.wait();
        if (fifo) writeFrame(stream, pixels, width, height, handoff);
        else saveFrame(output / name, pixels, width, height, handoff);
        return pixels;
    };
    if (mode != CaptureMode::Benchmark) {
        const unsigned framesPerSecond = film ? 30 : 60;
        view.setQuality(film ? Quality::Film : Quality::Detail);
        Portrait portrait(assets);
        portrait.show(view);
        const auto openingFrames = unsigned(std::lround(Portrait::duration * framesPerSecond));
        for (unsigned i = 0; i < openingFrames; ++i) {
            const double time = double(i) / framesPerSecond;
            portrait.apply(view, portrait.approach(BodyRegion::Head, time));
            char name[32];
            std::snprintf(name, sizeof(name), "frame-%04u.ppm", i);
            capture(name, Portrait::handoff(time));
        }
        view.showCase(mainCase);
        for (unsigned i = 0; i < walkthroughLength * framesPerSecond; ++i) {
            const double time = double(i) / framesPerSecond;
            const auto state = walkthroughFrame(mainCase, time);
            view.setPose(state.pose);
            view.setBrainOpacity(state.brainOpacity);
            char name[32];
            std::snprintf(name, sizeof(name), "frame-%04u.ppm", i + openingFrames);
            capture(name, Portrait::handoff(Portrait::duration + time));
        }
        return 0;
    }
    view.setQuality(Quality::Detail);
    body.show(view);
    std::vector<double> bodyTimes;
    for (unsigned frame = 0; frame < 105; ++frame) {
        const auto start = Clock::now();
        body.apply(view, body.approach(BodyRegion::Neck, bodyOpeningLength * frame / 104.0));
        if (!view.render(width, height)) throw std::runtime_error("The whole-body approach failed to render.");
        view.wait();
        if (frame >= 15) bodyTimes.push_back(std::chrono::duration<double, std::milli>(Clock::now() - start).count());
    }
    std::sort(bodyTimes.begin(), bodyTimes.end());
    std::printf("Body to neck %ux%u: %zu frames, median %.2f ms, p95 %.2f ms\n", width, height, bodyTimes.size(),
        bodyTimes[bodyTimes.size() / 2], bodyTimes[(bodyTimes.size() * 95 + 99) / 100 - 1]);
    capture("body-neck.ppm");
    const auto bodyStill = [&](BodyRegion region, double time) {
        body.apply(view, body.approach(region, time));
        for (int frame = 0; frame < 7; ++frame) {
            if (!view.render(width, height)) throw std::runtime_error("The atlas still failed to render.");
            view.wait();
        }
    };
    bodyStill(BodyRegion::Head, 0);
    capture("whole-body.ppm");
    bodyStill(BodyRegion::RightEar, bodyOpeningLength);
    capture("body-inner-ear.ppm");

    view.setQuality(Quality::Interactive);
    const auto angle = std::numbers::pi_v<float> * 0.5f;
    for (const auto* data : {&mainCase, &secondCase}) {
        const auto location = data->findingPosition();
        const std::array<float, 3> center{location[0] * .001f, location[1] * .001f, location[2] * .001f};
        view.showCase(*data);
        view.showLayer(0, false);
        view.showFinding(false);
        for (const auto plane : {Plane::Axial, Plane::Coronal, Plane::Sagittal}) {
            const auto index = data->findingSlice(plane);
            view.setSection(*data, plane, index, data->section(plane, index));
            view.setPose({center, plane == Plane::Sagittal ? angle : 0.0f, plane == Plane::Axial ? angle - 0.001f : 0.0f, 0.25f});
            std::vector<uint8_t> rendered;
            if (!view.render(width, height, &rendered)) throw std::runtime_error("The check frame did not render.");
            view.wait();
            const auto at = (size_t(height / 2) * width + width / 2) * 4;
            if (rendered[at] < rendered[at + 1] + 35 || rendered[at] < rendered[at + 2] + 35) {
                saveFrame(output / "alignment-error.ppm", rendered, width, height);
                std::fprintf(stderr, "Plane %u, center RGB %u %u %u\n", static_cast<unsigned>(plane),
                    rendered[at], rendered[at + 1], rendered[at + 2]);
                throw std::runtime_error("The rendered tumor overlay did not land at the source voxel.");
            }
        }
    }
    std::puts("Both lesions render at their expected 3D positions in all three directions on Metal.");
    view.showCase(mainCase);
    mainCase.saveSection(output / "section.stl", Plane::Coronal, mainCase.findingSlice(Plane::Coronal));
    for (auto quality : {Quality::Interactive, Quality::Detail}) {
        view.setQuality(quality);
        view.clearSection();
        const unsigned testWidth = quality == Quality::Interactive ? 1280 : width;
        const unsigned testHeight = quality == Quality::Interactive ? 800 : height;
        std::vector<double> times;
        for (unsigned frame = 0; frame < 105; ++frame) {
            const auto start = Clock::now();
            const auto state = walkthroughFrame(mainCase, frame * walkthroughLength / 104.0);
            view.setPose(state.pose);
            view.setBrainOpacity(state.brainOpacity);
            if (!view.render(testWidth, testHeight)) throw std::runtime_error("A benchmark frame failed to render.");
            view.wait();
            if (frame >= 15) times.push_back(std::chrono::duration<double, std::milli>(Clock::now() - start).count());
        }
        std::sort(times.begin(), times.end());
        std::printf("%s %ux%u: %zu frames, median %.2f ms, p95 %.2f ms\n",
            quality == Quality::Interactive ? "Interactive" : "Detail", testWidth, testHeight, times.size(),
            times[times.size() / 2], times[(times.size() * 95 + 99) / 100 - 1]);
    }
    view.setQuality(Quality::Detail);
    view.setBrainOpacity(1.0f);
    const auto cut = caseShot(mainCase, 2);
    view.setPose(cut.pose);
    view.setSection(mainCase, cut.plane, cut.index, mainCase.section(cut.plane, cut.index));
    auto first = capture("consultation-cut.ppm");
    view.setPose(caseShot(mainCase, 0).pose);
    view.clearSection();
    if (capture("consultation-whole.ppm") == first) throw std::runtime_error("The cut rendered identically to the whole model.");
    for (const auto* data : {&mainCase, &secondCase}) {
        view.showCase(*data);
        const auto finding = data->findingPosition();
        const auto close = walkthroughFrame(*data, walkthroughLength);
        for (size_t axis = 0; axis < finding.size(); ++axis)
            if (std::abs(close.pose.center[axis] * 1000.0f - finding[axis]) > 0.0001f)
                throw std::runtime_error("The closing camera is not aimed at the finding.");
        if (close.cut) throw std::runtime_error("The patient walkthrough ended on a scan plane.");
        view.setPose(close.pose);
        view.setBrainOpacity(close.brainOpacity);
        const auto frame = capture(data == &mainCase ? "meningioma-reveal.ppm" : "schwannoma-reveal.ppm");
        const auto center = (size_t(height / 2) * width + width / 2) * 4;
        if (frame[center] < frame[center + 1] + 27 || frame[center] < frame[center + 2] + 27)
            throw std::runtime_error("The finding is not visible in the closing 3D shot.");
    }
    std::puts("Both closing 3D shots show the finding at its original case coordinates.");
    Portrait portrait(assets);
    portrait.show(view);
    std::vector<double> portraitTimes;
    for (unsigned frame = 0; frame < 105; ++frame) {
        const auto start = Clock::now();
        portrait.apply(view, portrait.approach(BodyRegion::Head, Portrait::duration * frame / 104.0));
        if (!view.render(width, height)) throw std::runtime_error("The photographic body failed to render.");
        view.wait();
        if (frame >= 15) portraitTimes.push_back(std::chrono::duration<double, std::milli>(Clock::now() - start).count());
    }
    std::sort(portraitTimes.begin(), portraitTimes.end());
    std::printf("Reference body approach %ux%u: %zu frames, median %.2f ms, p95 %.2f ms\n", width, height,
        portraitTimes.size(), portraitTimes[portraitTimes.size() / 2], portraitTimes[(portraitTimes.size() * 95 + 99) / 100 - 1]);
    portrait.apply(view, portrait.approach(BodyRegion::Head, 0.0));
    capture("portrait-opening.ppm");
    portrait.apply(view, portrait.approach(BodyRegion::Head, 4.3));
    capture("portrait-approach.ppm");
    portrait.apply(view, portrait.approach(BodyRegion::Head, 7.8));
    capture("portrait-head.ppm");
    loadReference(view, assets, false);
    std::vector<double> orbitTimes;
    for (unsigned frame = 0; frame < 100; ++frame) {
        const auto start = Clock::now();
        view.setPose({{}, 0.46f + frame * 0.009f, 0.54f, 0.30f});
        if (!view.render(width, height)) throw std::runtime_error("The cortical orbit failed to render.");
        view.wait();
        if (frame >= 10) orbitTimes.push_back(std::chrono::duration<double, std::milli>(Clock::now() - start).count());
    }
    std::sort(orbitTimes.begin(), orbitTimes.end());
    std::printf("Cortical orbit %ux%u: %zu frames, median %.2f ms, p95 %.2f ms\n", width, height, orbitTimes.size(),
        orbitTimes[orbitTimes.size() / 2], orbitTimes[(orbitTimes.size() * 95 + 99) / 100 - 1]);
    view.setPose({{}, 0.90f, 0.54f, 0.30f});
    capture("cortex.ppm");
    loadReference(view, assets, true);
    view.setPose({{0, 0, 0.022f}, 3.20f, 0.10f, 0.31f});
    capture("cervical.ppm");
    PhotoAtlas photographs(assets);
    photographs.show(view);
    view.setPose(PhotoAtlas::wholePose);
    const auto exterior = capture("photo-whole.ppm");
    // The center of the uncut model samples the 3D texture, with no section covering it.
    for (unsigned y : {height * 2 / 5, height / 2, height * 3 / 5}) {
        const size_t at = (size_t(y) * width + width / 2) * 4;
        if (exterior[at] < 60 || exterior[at + 1] < 40 || exterior[at + 2] > exterior[at + 1] + 15)
            throw std::runtime_error("The photographic exterior did not receive the specimen colors.");
    }
    std::vector<double> photoTimes;
    for (unsigned i = 0; i < 105; ++i) {
        const auto start = Clock::now();
        const auto shot = photographs.tour(2.0 + i * 0.058);
        view.setPose(shot.pose);
        view.setSection(shot.plane, photographs.sectionPosition(shot.index), photographs.section(shot.index));
        if (!view.render(width, height)) throw std::runtime_error("A photographic section did not render.");
        view.wait();
        if (i >= 15) photoTimes.push_back(std::chrono::duration<double, std::milli>(Clock::now() - start).count());
    }
    std::sort(photoTimes.begin(), photoTimes.end());
    std::printf("Photographic section %ux%u: %zu frames, median %.2f ms, p95 %.2f ms\n", width, height, photoTimes.size(),
        photoTimes[photoTimes.size() / 2], photoTimes[(photoTimes.size() * 95 + 99) / 100 - 1]);
    constexpr std::array names{"photo-brain.ppm", "photo-skull-base.ppm", "photo-neck.ppm"};
    for (int stage = 0; stage < names.size(); ++stage) {
        const auto shot = photographs.shot(stage);
        view.setPose(shot.pose);
        view.setSection(shot.plane, photographs.sectionPosition(shot.index), photographs.section(shot.index));
        for (int i = 0; i < 8; ++i) {
            if (!view.render(width, height)) throw std::runtime_error("A photographic still did not render.");
            view.wait();
        }
        const auto image = capture(names[stage]);
        const size_t middle = (size_t(height / 2) * width + width / 2) * 4;
        if (image[middle] < 60 || image[middle] < image[middle + 2] + 12)
            throw std::runtime_error("A photographic section is missing from the rendered view.");
    }
    return 0;
}

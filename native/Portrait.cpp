#include "Portrait.h"

#include <algorithm>
#include <cmath>
#include <stdexcept>

namespace {
constexpr std::array organNames{"skeleton", "lungs", "heart", "liver", "spinal-cord"};
constexpr std::array<std::array<float, 3>, organNames.size()> colors{{
    {0.52f, 0.44f, 0.34f},
    {0.38f, 0.18f, 0.17f},
    {0.43f, 0.10f, 0.087f},
    {0.28f, 0.095f, 0.061f},
    {0.76f, 0.61f, 0.37f}
}};

float ease(double time, double start, double end) {
    const float t = std::clamp(float((time - start) / (end - start)), 0.0f, 1.0f);
    return t * t * t * (t * (6.0f * t - 15.0f) + 10.0f);
}
}

Portrait::Portrait(const std::filesystem::path& assets) {
    const auto folder = assets / "portrait";
    photos_.reset(lf_photographs_open((folder / "body.rgba.gz").c_str()));
    skin_.reset(lf_mesh_open((folder / "shell.gz").c_str()));
    if (!photos_ || !skin_) throw std::runtime_error("The photographic reference body could not be opened.");
    grid_ = lf_photographs_view(photos_.get());
    for (size_t i = 0; i < organs_.size(); ++i) {
        const auto path = folder / (std::string(organNames[i]) + ".gz");
        organs_[i].reset(lf_mesh_open(path.c_str()));
        if (!organs_[i]) throw std::runtime_error("A reference organ surface could not be opened.");
    }
    constexpr unsigned source = 1105;
    const auto [width, height, depth] = grid_.dimensions;
    if (grid_.inferior_number < source || (grid_.inferior_number - source) / grid_.stride >= depth)
        throw std::runtime_error("The reference head is outside the photographic data.");
    const auto index = (grid_.inferior_number - source) / grid_.stride;
    const auto* pixels = grid_.rgba + size_t(index) * width * height * 4;
    std::array<unsigned, 2> lo{width, height}, hi{};
    for (unsigned y = 0; y < height; ++y) {
        for (unsigned x = 0; x < width; ++x) {
            if (!pixels[(size_t(y) * width + x) * 4 + 3]) continue;
            lo = {std::min(lo[0], x), std::min(lo[1], y)};
            hi = {std::max(hi[0], x), std::max(hi[1], y)};
        }
    }
    if (lo[0] >= hi[0] || lo[1] >= hi[1]) throw std::runtime_error("The photographic reference head is empty.");
    head_ = {(float(lo[0] + hi[0]) - float(width - 1)) * grid_.spacing_mm[0] * 0.0005f,
             (float(lo[1] + hi[1]) - float(height - 1)) * grid_.spacing_mm[1] * 0.0005f,
             (float(index) - float(depth - 1) * 0.5f) * grid_.spacing_mm[2] * 0.001f};
    headWidth_ = (hi[0] - lo[0]) * grid_.spacing_mm[0] * 0.001f;
}

Pose Portrait::overview() const {
    const float height = (grid_.dimensions[2] - 1) * grid_.spacing_mm[2] * 0.001f;
    return {{0.0f, 0.0f, -0.012f}, 0.30f, 0.021f, height * 1.72f};
}

void Portrait::show(AnatomyView& view) const {
    std::vector<AnatomyLayer> layers;
    for (size_t i = 0; i < organs_.size(); ++i) {
        const auto translucent = i == 1;
        layers.push_back({lf_mesh_view(organs_[i].get()), colors[i],
            translucent ? SurfaceStyle::Transparent : SurfaceStyle::Tissue, translucent ? 0.55f : 1.0f});
    }
    view.showPhotographs(lf_mesh_view(skin_.get()), grid_, true, layers);
}

void Portrait::apply(AnatomyView& view, const BodyFrame& frame) const {
    view.setPose(frame.pose);
    view.setLayerOpacity(0, frame.skinOpacity);
}

BodyFrame Portrait::approach(BodyRegion region, double seconds, const BodyFrame* start) const {
    const Pose origin = start ? start->pose : overview();
    const float fromOpacity = start ? start->skinOpacity : skinOpacity;
    const bool side = region == BodyRegion::LeftEar || region == BodyRegion::RightEar;
    const float direction = region == BodyRegion::LeftEar ? -1.0f : 1.0f;
    auto target = head_;
    if (side) target[0] += direction * headWidth_ * 0.32f;
    const float pan = ease(seconds, 0.65, duration - 0.44);
    const float dolly = ease(seconds, 1.0, duration - 0.16);
    const float turn = ease(seconds, 0.0, duration - 0.53);
    Pose pose;
    for (size_t axis = 0; axis < 3; ++axis) pose.center[axis] = std::lerp(origin.center[axis], target[axis], pan);
    pose.yaw = std::lerp(origin.yaw, side ? 0.96f * direction : 0.63f, turn);
    pose.pitch = std::lerp(origin.pitch, side ? 0.14f : 0.38f, pan);
    pose.distance = std::exp(std::lerp(std::log(origin.distance), std::log(side ? 0.61f : 0.72f), dolly));
    const auto reveal = ease(seconds, 0.7, 2.7) * (1.0f - ease(seconds, 5.2, 7.6));
    return {pose, std::lerp(fromOpacity, 0.32f, reveal)};
}

float Portrait::handoff(double seconds) {
    return 1.0f - ease(std::abs(seconds - duration), 0.04, 0.41);
}

#include "BodyAtlas.h"

#include <algorithm>
#include <cmath>
#include <fstream>
#include <numbers>
#include <stdexcept>

namespace {
constexpr std::array names{"skin", "bones", "heart", "lungs", "abdomen", "brainstem", "roots", "nerves",
    "vestibular-left", "vestibular-right"};
constexpr std::array anchorNames{"head", "left-ear", "right-ear", "neck", "heart"};

float ease(double time, double start, double end) {
    const auto t = float(std::clamp((time - start) / (end - start), 0.0, 1.0));
    return t * t * t * (t * (6 * t - 15) + 10);
}
}

BodyAtlas::BodyAtlas(const std::filesystem::path& assets) {
    const auto body = assets / "body";
    for (size_t i = 0; i < names.size(); ++i) {
        const auto path = body / (std::string(names[i]) + ".gz");
        meshes_[i].reset(lf_mesh_open(path.c_str()));
        if (!meshes_[i]) throw std::runtime_error("Missing whole-body reference layer: " + path.filename().string());
    }
    std::ifstream file(body / "camera-anchors.txt");
    std::string name;
    if (!(file >> name >> height_) || name != "height" || !(height_ > 1400.0f && height_ < 2000.0f))
        throw std::runtime_error("The body reference scale is invalid.");
    for (const auto& anchor : {"head", "neck", "left-ear", "right-ear", "heart"}) {
        std::array<float, 3> point;
        if (!(file >> name >> point[0] >> point[1] >> point[2]) || name != anchor ||
            !std::ranges::all_of(point, [](float entry) { return std::isfinite(entry); }))
            throw std::runtime_error("A body reference landmark is missing.");
        const auto index = std::ranges::find(anchorNames, name) - anchorNames.begin();
        for (auto& coordinate : point) coordinate *= 0.001f;
        anchors_[index] = point;
    }
    if (anchors_[size_t(BodyRegion::LeftEar)][0] >= anchors_[size_t(BodyRegion::RightEar)][0])
        throw std::runtime_error("The reference ear landmarks are reversed.");
}

void BodyAtlas::show(AnatomyView& view) const {
    using Style = SurfaceStyle;
    const auto mesh = [&](size_t index) { return lf_mesh_view(meshes_[index].get()); };
    const std::array layers{
        AnatomyLayer{mesh(0), {0.28f, 0.50f, 0.67f}, Style::Skin, bodySkinOpacity},
        AnatomyLayer{mesh(1), {0.46f, 0.47f, 0.42f}, Style::Transparent, 0.30f},
        AnatomyLayer{mesh(2), {0.45f, 0.12f, 0.10f}, Style::Transparent, 0.48f},
        AnatomyLayer{mesh(3), {0.30f, 0.33f, 0.39f}, Style::Transparent, 0.22f},
        AnatomyLayer{mesh(4), {0.32f, 0.23f, 0.22f}, Style::Transparent, 0.24f},
        AnatomyLayer{mesh(5), {0.63f, 0.33f, 0.21f}, Style::Tissue},
        AnatomyLayer{mesh(6), {0.83f, 0.46f, 0.13f}, Style::Nerve},
        AnatomyLayer{mesh(7), {0.94f, 0.42f, 0.072f}, Style::Transparent},
        AnatomyLayer{mesh(8), {0.96f, 0.43f, 0.075f}, Style::Transparent},
        AnatomyLayer{mesh(9), {0.96f, 0.43f, 0.075f}, Style::Transparent},
    };
    view.showReference(layers);
}

void BodyAtlas::apply(AnatomyView& view, const BodyFrame& frame) const {
    view.setPose(frame.pose);
    view.setLayerOpacity(0, frame.skinOpacity);
    view.setLayerOpacity(7, frame.mapOpacity);
    view.setLayerOpacity(8, frame.focus == BodyRegion::LeftEar ? 1.0f : frame.mapOpacity);
    view.setLayerOpacity(9, frame.focus == BodyRegion::RightEar ? 1.0f : frame.mapOpacity);
}

Pose BodyAtlas::overview() const { return {{}, 0.28f, 0.023f, height_ * 0.00169f}; }

BodyFrame BodyAtlas::approach(BodyRegion region, double seconds, const BodyFrame* startingFrame) const {
    const auto index = static_cast<size_t>(region);
    const auto start = startingFrame ? startingFrame->pose : overview();
    const std::array yaw{0.88f, -1.14f, 1.14f, 2.74f, -0.37f};
    const std::array pitch{0.22f, 0.13f, 0.13f, 0.18f, 0.11f};
    const std::array distance{0.49f, 0.42f, 0.42f, 0.58f, 0.55f};
    const float pan = ease(seconds, 0.70, 5.95);
    const float dolly = ease(seconds, 0.88, 6.18);
    const float turn = ease(seconds, 0.0, 5.70);
    Pose pose;
    for (size_t axis = 0; axis < 3; ++axis) pose.center[axis] = std::lerp(start.center[axis], anchors_[index][axis], pan);
    const auto rotation = std::remainder(yaw[index] - start.yaw, 2.0f * std::numbers::pi_v<float>);
    pose.yaw = start.yaw + rotation * turn + 0.18f * std::sin(std::numbers::pi_v<float> * turn);
    pose.pitch = std::lerp(start.pitch, pitch[index], turn);
    pose.distance = std::exp(std::lerp(std::log(start.distance), std::log(distance[index]), dolly));
    const float skin = startingFrame ? startingFrame->skinOpacity : bodySkinOpacity;
    const float map = startingFrame ? startingFrame->mapOpacity : 1.0f;
    return {pose, std::lerp(skin, 0.14f, ease(seconds, 1.1, 6.0)),
        std::lerp(map, 0.13f, ease(seconds, 2.5, 5.9)), region};
}

BodyRegion focusForDemo(const CaseData& data, bool vestibular) {
    if (!vestibular) return BodyRegion::Head;
    const auto& grid = data.volume();
    const auto right = grid.ras_origin_mm[0] + grid.finding_voxel[0] * grid.spacing_mm[0];
    return right >= 0.0f ? BodyRegion::RightEar : BodyRegion::LeftEar;
}

float handoffOpacity(double seconds) {
    return 1.0f - ease(std::abs(seconds - bodyOpeningLength), 0.04, 0.34);
}

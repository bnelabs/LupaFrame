#pragma once

#include "AnatomyView.h"

#include <optional>

enum class BodyRegion { Head, LeftEar, RightEar, Neck, Heart };

struct BodyFrame {
    Pose pose;
    float skinOpacity;
    float mapOpacity = 1.0f;
    std::optional<BodyRegion> focus{};
};

constexpr double bodyOpeningLength = 6.4;
constexpr float bodySkinOpacity = 0.52f;

class BodyAtlas {
public:
    explicit BodyAtlas(const std::filesystem::path& assets);
    void show(AnatomyView& view) const;
    void apply(AnatomyView& view, const BodyFrame& frame) const;
    Pose overview() const;
    BodyFrame approach(BodyRegion region, double seconds, const BodyFrame* start = nullptr) const;

private:
    struct MeshDrop { void operator()(LfMesh* mesh) const { lf_mesh_drop(mesh); } };
    std::array<std::unique_ptr<LfMesh, MeshDrop>, 10> meshes_;
    std::array<std::array<float, 3>, 5> anchors_{};
    float height_ = 0;
};

BodyRegion focusForDemo(const CaseData& data, bool vestibular);
float handoffOpacity(double seconds);

#pragma once

#include "BodyAtlas.h"

class Portrait {
public:
    explicit Portrait(const std::filesystem::path& assets);
    Pose overview() const;
    void show(AnatomyView& view) const;
    void apply(AnatomyView& view, const BodyFrame& frame) const;
    BodyFrame approach(BodyRegion region, double seconds, const BodyFrame* start = nullptr) const;
    static float handoff(double seconds);

    static constexpr double duration = 8.4;
    static constexpr float skinOpacity = 0.92f;

private:
    struct MeshDrop { void operator()(LfMesh* mesh) const { lf_mesh_drop(mesh); } };
    std::unique_ptr<LfPhotographs, decltype(&lf_photographs_drop)> photos_{nullptr, lf_photographs_drop};
    std::unique_ptr<LfMesh, MeshDrop> skin_;
    std::array<std::unique_ptr<LfMesh, MeshDrop>, 5> organs_;
    LfPhotoView grid_{};
    std::array<float, 3> head_{};
    float headWidth_ = 0.0f;
};

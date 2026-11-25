#pragma once

#include "Walkthrough.h"

class PhotoAtlas {
public:
    explicit PhotoAtlas(const std::filesystem::path& assets);
    void show(AnatomyView& view) const;
    ScanSection section(float index) const;
    float sectionPosition(float index) const;
    unsigned nearestSource(float index) const;
    int sectionLandmark(float index) const;
    unsigned sliceCount() const { return grid_.dimensions[2]; }
    const LfPhotoView& grid() const { return grid_; }
    std::array<unsigned, 4> previewBounds() const { return previewBounds_; }
    Shot shot(int stage) const { return shots_.at(stage); }
    Pose sectionPose(int stage, float index) const;
    Shot tour(double seconds) const;

    static constexpr Pose wholePose{{0, 0, 0.01f}, 0.53f, 0.24f, 0.53f};
    static int tourStage(double seconds);
    static constexpr double duration = 10.0;

private:
    std::unique_ptr<LfPhotographs, decltype(&lf_photographs_drop)> photos_{nullptr, lf_photographs_drop};
    std::unique_ptr<LfMesh, decltype(&lf_mesh_drop)> shell_{nullptr, lf_mesh_drop};
    LfPhotoView grid_{};
    std::array<unsigned, 4> previewBounds_{};
    std::array<Shot, 3> shots_{};
};

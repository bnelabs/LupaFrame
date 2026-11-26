#pragma once

#include "AnatomyView.h"

extern "C" {
struct LfProcedure;
struct LfProcedureInfo {
    LfText label;
    uint32_t ageYears;
    LfText source, sourceUrl, seriesUid;
    uint32_t dimensions[3];
    float spacingMm[3];
    float sceneOriginRasMm[3];
    float toolPathRasMm[2][3];
};
struct LfProcedureSlice { LfBytes rgba; uint32_t size[2]; float spacingMm[2]; };
struct LfProcedureStep { float tipRasMm[3]; bool boneChanged; };
LfProcedure* lf_procedure_open(const char*, LfBytes*);
void lf_procedure_drop(LfProcedure*);
LfProcedureInfo lf_procedure_info(const LfProcedure*);
LfProcedureStep lf_procedure_seek(LfProcedure*, float progress, float diameterMm);
float lf_procedure_removed_mm3(const LfProcedure*);
LfMeshView lf_procedure_mesh(LfProcedure*, bool original);
LfProcedureSlice lf_procedure_slice(const LfProcedure*, uint32_t plane, uint32_t index, bool overlay);
}

class ProcedureScene {
public:
    explicit ProcedureScene(const std::filesystem::path& folder);
    const LfProcedureInfo& info() const { return info_; }
    Pose contextPose() const { return context_; }
    Pose exposurePose() const { return exposure_; }
    float removedMm3() const;
    void show(AnatomyView& view, float diameterMm);
    void setContext(AnatomyView& view, bool context);
    void reveal(AnatomyView& view, float opacity);
    void seek(AnatomyView& view, float progress, float diameterMm);
    void compare(AnatomyView& view, bool original);
    unsigned targetSlice(Plane plane) const;
    LfProcedureSlice section(Plane plane, unsigned index, bool overlay) const;

private:
    AnatomyLayer bone(bool original);
    AnatomyLayer instrument(float diameterMm);
    std::array<float, 3> point(float progress) const;

    std::unique_ptr<LfProcedure, decltype(&lf_procedure_drop)> model_{nullptr, lf_procedure_drop};
    std::unique_ptr<LfMesh, decltype(&lf_mesh_drop)> outline_{nullptr, lf_mesh_drop};
    LfProcedureInfo info_{};
    Pose context_, exposure_;
    std::vector<std::array<float, 3>> instrumentPositions_;
    std::vector<uint32_t> instrumentIndices_;
    float progress_ = 0.0f, diameter_ = 0.0f;
    bool original_ = false;
};

int checkProcedure(const std::filesystem::path& assets, const std::filesystem::path& output);

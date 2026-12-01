#pragma once

#include "CaseData.h"

#include <array>
#include <chrono>
#include <filesystem>
#include <memory>
#include <span>

enum class Quality { Interactive, Detail, Film };

struct Pose {
    std::array<float, 3> center{};
    float yaw = 0.60f, pitch = 0.32f, distance = 0.36f;
};

enum class SurfaceStyle { Tissue, Skin, Transparent, Nerve, Photograph, PhotographicSkin, ReferenceExterior, Bone, Instrument };

struct AnatomyLayer {
    LfMeshView mesh;
    std::array<float, 3> color;
    SurfaceStyle style = SurfaceStyle::Tissue;
    float opacity = 1.0f;
};

class AnatomyView {
public:
    AnatomyView(const std::filesystem::path& assets, void* metalLayer,
                unsigned headlessWidth = 0, unsigned headlessHeight = 0);
    ~AnatomyView();
    AnatomyView(const AnatomyView&) = delete;
    AnatomyView& operator=(const AnatomyView&) = delete;

    void showCase(const CaseData& data, std::array<float, 3> findingTint = {0.80f, 0.087f, 0.053f});
    void showReference(std::span<const AnatomyLayer> layers);
    void showPhotographs(LfMeshView skin, const LfPhotoView& photographs, bool translucent = false,
                         std::span<const AnatomyLayer> inside = {});
    void replaceLayer(unsigned index, const AnatomyLayer& layer);
    void translateLayer(unsigned index, std::array<float, 3> positionMm);
    void showFinding(bool visible);
    void setBrainOpacity(float opacity);
    void showLayer(unsigned index, bool visible);
    void setLayerOpacity(unsigned index, float opacity);
    void setSection(const CaseData& data, Plane plane, float index, const ScanSection& pixels);
    void setSection(Plane plane, float positionMm, const ScanSection& pixels);
    void clearSection();
    void setPose(const Pose& pose);
    void setQuality(Quality quality);
    bool render(unsigned width, unsigned height, std::vector<uint8_t>* capture = nullptr);
    void wait();

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

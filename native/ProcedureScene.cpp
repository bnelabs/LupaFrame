#include "ProcedureScene.h"

#include <math/vec3.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <fstream>
#include <numbers>
#include <stdexcept>

using filament::math::float3;

namespace {
constexpr unsigned boneLayer = 0, outlineLayer = 1, instrumentLayer = 2;
constexpr std::array<float, 3> boneColor{0.69f, 0.60f, 0.48f};
constexpr std::array<float, 3> skinColor{0.51f, 0.37f, 0.30f};
constexpr std::array<float, 3> steelColor{0.58f, 0.62f, 0.63f};

constexpr float3 vec(const float* point) { return {point[0], point[1], point[2]}; }
constexpr std::array<float, 3> array(float3 point) { return {point.x, point.y, point.z}; }

void saveFrame(AnatomyView& view, const std::filesystem::path& path, unsigned width, unsigned height) {
    std::vector<uint8_t> pixels;
    for (int frame = 0; frame < 12; ++frame) {
        if (!view.render(width, height, frame == 11 ? &pixels : nullptr))
            throw std::runtime_error("Procedure frame could not be rendered.");
        view.wait();
    }
    std::ofstream file(path, std::ios::binary);
    file << "P6\n" << width << " " << height << "\n255\n";
    for (size_t pixel = 0; pixel < pixels.size(); pixel += 4)
        file.write(reinterpret_cast<const char*>(pixels.data() + pixel), 3);
    if (!file) throw std::runtime_error("Could not save the procedure frame.");
}
}

ProcedureScene::ProcedureScene(const std::filesystem::path& folder) {
    LfBytes error{};
    model_.reset(lf_procedure_open(folder.c_str(), &error));
    if (!model_) {
        std::string message = error.data
            ? std::string(reinterpret_cast<const char*>(error.data), error.len)
            : "The reference CT could not be loaded.";
        lf_bytes_drop(error);
        throw std::runtime_error(message);
    }
    info_ = lf_procedure_info(model_.get());
    outline_.reset(lf_mesh_open((folder / "outline.gz").c_str()));
    if (!outline_) throw std::runtime_error("The CT exterior is missing.");

    const auto exterior = lf_mesh_view(outline_.get());
    auto low = vec(exterior.positions[0]);
    auto high = low;
    for (size_t i = 1; i < exterior.vertex_count; ++i) {
        low = min(low, vec(exterior.positions[i]));
        high = max(high, vec(exterior.positions[i]));
    }
    context_ = {array((high + low) * 0.0005f), 0.51f, 0.08f,
        std::max(0.40f, (high.z - low.z) * 0.00218f)};
    const auto start = vec(info_.toolPathRasMm[0]);
    const auto end = vec(info_.toolPathRasMm[1]);
    const auto center = point(0.66f);
    const auto aim = vec(center.data());
    const auto outward = normalize(start - end);
    exposure_ = {array(aim * 0.001f),
        std::atan2(outward.x, outward.y) + (outward.x >= 0.0f ? 0.19f : -0.19f),
        std::clamp(std::asin(outward.z) + 0.22f, -0.55f, 0.60f), 0.22f};
}

std::array<float, 3> ProcedureScene::point(float progress) const {
    const auto start = vec(info_.toolPathRasMm[0]);
    const auto end = vec(info_.toolPathRasMm[1]);
    return array(start + (end - start) * progress - vec(info_.sceneOriginRasMm));
}

AnatomyLayer ProcedureScene::bone(bool original) {
    return {lf_procedure_mesh(model_.get(), original), boneColor, SurfaceStyle::Bone};
}

AnatomyLayer ProcedureScene::instrument(float diameterMm) {
    constexpr unsigned sides = 32, rings = 12;
    const float radius = diameterMm * 0.5f;
    const auto direction = normalize(vec(info_.toolPathRasMm[0]) - vec(info_.toolPathRasMm[1]));
    const auto axis = std::abs(direction.z) > 0.95f ? float3(0, 1, 0) : float3(0, 0, 1);
    const auto across = normalize(cross(direction, axis));
    const auto up = cross(direction, across);
    instrumentPositions_.clear();
    instrumentIndices_.clear();

    for (unsigned ring = 0; ring <= rings + 4; ++ring) {
        const float latitude = std::numbers::pi_v<float> * float(ring) / rings;
        float width = std::max(0.025f, radius * std::sin(latitude));
        float depth = -radius * std::cos(latitude);
        if (ring >= rings) {
            constexpr std::array shaftWidth{1.05f, 1.05f, 1.55f, 2.9f, 2.9f};
            const std::array shaftDepth{radius, radius + 1.0f, 20.0f, 24.0f, 94.0f};
            width = shaftWidth[ring - rings];
            depth = shaftDepth[ring - rings];
        }
        for (unsigned side = 0; side < sides; ++side) {
            const float angle = 2.0f * std::numbers::pi_v<float> * side / sides;
            instrumentPositions_.push_back(array(direction * depth
                + (across * std::cos(angle) + up * std::sin(angle)) * width));
            if (ring) {
                const uint32_t a = (ring - 1) * sides + side;
                const uint32_t b = (ring - 1) * sides + (side + 1) % sides;
                instrumentIndices_.insert(instrumentIndices_.end(), {a, b, b + sides, a, b + sides, a + sides});
            }
        }
    }
    for (unsigned side = 1; side + 1 < sides; ++side) {
        instrumentIndices_.insert(instrumentIndices_.end(), {0u, side + 1, side});
        const uint32_t back = (rings + 4) * sides;
        instrumentIndices_.insert(instrumentIndices_.end(), {back, back + side, back + side + 1});
    }
    static_assert(sizeof(std::array<float, 3>) == sizeof(float[3]));
    return {{reinterpret_cast<const float (*)[3]>(instrumentPositions_.data()), instrumentPositions_.size(),
        instrumentIndices_.data(), instrumentIndices_.size()}, steelColor, SurfaceStyle::Instrument};
}

void ProcedureScene::show(AnatomyView& view, float diameterMm) {
    diameter_ = diameterMm;
    const std::array layers{bone(false),
        AnatomyLayer{lf_mesh_view(outline_.get()), skinColor, SurfaceStyle::ReferenceExterior, 1.0f},
        instrument(diameterMm)};
    view.showReference(layers);
    view.translateLayer(instrumentLayer, point(progress_));
    view.setPose(context_);
    setContext(view, true);
}

void ProcedureScene::setContext(AnatomyView& view, bool context) {
    reveal(view, context ? 1.0f : 0.0f);
}

void ProcedureScene::reveal(AnatomyView& view, float opacity) {
    view.setLayerOpacity(outlineLayer, opacity);
    view.showLayer(outlineLayer, opacity > 0.01f);
    view.showLayer(instrumentLayer, opacity < 0.24f && !original_ && progress_ < 1.0f);
}

void ProcedureScene::seek(AnatomyView& view, float progress, float diameterMm) {
    if (diameterMm != diameter_) {
        view.replaceLayer(instrumentLayer, instrument(diameterMm));
        diameter_ = diameterMm;
    }
    progress_ = progress;
    const auto state = lf_procedure_seek(model_.get(), progress, diameterMm);
    if (state.boneChanged && !original_) view.replaceLayer(boneLayer, bone(false));
    view.translateLayer(instrumentLayer, array(vec(state.tipRasMm) - vec(info_.sceneOriginRasMm)));
}

void ProcedureScene::compare(AnatomyView& view, bool original) {
    if (original != original_) {
        if (removedMm3() != 0.0f)
            view.replaceLayer(boneLayer, bone(original));
        original_ = original;
    }
}

float ProcedureScene::removedMm3() const { return lf_procedure_removed_mm3(model_.get()); }

unsigned ProcedureScene::targetSlice(Plane plane) const {
    const auto axis = CaseData::normal(plane);
    return std::clamp(std::lround(point(0.68f)[axis] / info_.spacingMm[axis]
        + (info_.dimensions[axis] - 1) * 0.5f), 0L, long(info_.dimensions[axis] - 1));
}

LfProcedureSlice ProcedureScene::section(Plane plane, unsigned index, bool overlay) const {
    return lf_procedure_slice(model_.get(), static_cast<uint32_t>(plane), index, overlay && !original_);
}

int checkProcedure(const std::filesystem::path& assets, const std::filesystem::path& output) {
    std::filesystem::create_directories(output);
    constexpr unsigned width = 1800, height = 1125;
    AnatomyView view(assets, nullptr, width, height);
    view.setQuality(Quality::Detail);
    for (const auto* preset : {"woman", "man"}) {
        const auto path = output / preset;
        std::filesystem::create_directories(path);
        ProcedureScene scene(assets / "procedure" / preset);
        scene.show(view, 6.0f);
        saveFrame(view, path / "context.ppm", width, height);
        scene.setContext(view, false);
        view.setPose(scene.exposurePose());
        scene.compare(view, true);
        scene.setContext(view, false);
        saveFrame(view, path / "before.ppm", width, height);
        scene.compare(view, false);
        scene.setContext(view, false);

        const auto begin = std::chrono::steady_clock::now();
        for (int step = 1; step <= 16; ++step) scene.seek(view, float(step) / 16, 6.0f);
        view.wait();
        const double elapsed = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - begin).count();
        const float large = scene.removedMm3();
        if (large < 6.0f) throw std::runtime_error("The virtual tool did not intersect the reference bone.");
        scene.setContext(view, false);
        saveFrame(view, path / "after.ppm", width, height);
        scene.seek(view, 1.0f, 4.0f);
        const auto small = scene.removedMm3();
        if (!(small > 0.0f && small < large)) throw std::runtime_error("Tool diameter should change the removed volume.");

        auto slice = scene.section(Plane::Axial, scene.targetSlice(Plane::Axial), true);
        const auto* data = slice.rgba.data;
        bool mark = false;
        for (size_t i = 0; i + 3 < slice.rgba.len; i += 4)
            mark |= data[i] == 88 && data[i + 1] == 202 && data[i + 2] == 199;
        lf_bytes_drop(slice.rgba);
        if (!mark) throw std::runtime_error("The axial comparison must show the removed region.");
        scene.seek(view, 0.0f, 6.0f);
        if (scene.removedMm3() != 0.0f) throw std::runtime_error("Rewinding must restore the reference.");
        std::printf("%s, age %u, 4 mm %.2f mm^3; 6 mm %.2f mm^3; 16 surface updates %.2f ms\n",
            preset, scene.info().ageYears, small, large, elapsed);
    }
    return 0;
}

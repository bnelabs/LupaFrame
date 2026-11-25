#include "PhotoAtlas.h"

#include <algorithm>
#include <cmath>
#include <stdexcept>

PhotoAtlas::PhotoAtlas(const std::filesystem::path& assets) {
    const auto folder = assets / "photographs";
    photos_.reset(lf_photographs_open((folder / "head-neck.rgba.gz").c_str()));
    shell_.reset(lf_mesh_open((folder / "shell.gz").c_str()));
    if (!photos_ || !shell_) throw std::runtime_error("The head and neck photographs could not be opened.");
    grid_ = lf_photographs_view(photos_.get());
    const auto mesh = lf_mesh_view(shell_.get());
    for (unsigned axis = 0; axis < 2; ++axis) {
        const auto size = grid_.dimensions[axis];
        const float center = float(size - 1) * 0.5f;
        float first = float(size), last = 0.0f;
        for (size_t i = 0; i < mesh.vertex_count; ++i) {
            const float sample = mesh.positions[i][axis] / grid_.spacing_mm[axis] + center;
            first = std::min(first, sample);
            last = std::max(last, sample);
        }
        const auto left = unsigned(std::max(0.0f, std::floor(first - 16.0f)));
        const auto right = unsigned(std::min(float(size), std::ceil(last + 17.0f)));
        if (right <= left) throw std::runtime_error("The photographic reconstruction has an empty outline.");
        previewBounds_[axis] = left;
        previewBounds_[axis + 2] = right - left;
    }
    constexpr std::array source{1051u, 1131u, 1211u};
    constexpr std::array yaw{0.18f, -0.40f, -0.21f};
    constexpr std::array pitch{0.85f, 1.16f, 1.01f};
    const auto [width, height, depth] = grid_.dimensions;
    const size_t layer = size_t(width) * height * 4;
    for (size_t i = 0; i < shots_.size(); ++i) {
        if (source[i] > grid_.inferior_number) throw std::runtime_error("The photographic landmarks are missing.");
        const unsigned index = (grid_.inferior_number - source[i]) / grid_.stride;
        if (index >= depth || nearestSource(index) != source[i])
            throw std::runtime_error("The photographic landmarks are missing.");
        std::array<unsigned, 2> lo{width, height}, hi{};
        const auto* pixels = grid_.rgba + index * layer;
        for (unsigned y = 0; y < height; ++y) {
            for (unsigned x = 0; x < width; ++x) {
                if (!pixels[(y * width + x) * 4 + 3]) continue;
                lo[0] = std::min(lo[0], x);
                lo[1] = std::min(lo[1], y);
                hi[0] = std::max(hi[0], x);
                hi[1] = std::max(hi[1], y);
            }
        }
        if (lo[0] >= hi[0] || lo[1] >= hi[1]) throw std::runtime_error("A photographic landmark has an empty outline.");
        const auto spacing = grid_.spacing_mm;
        const float extent = std::max((hi[0] - lo[0]) * spacing[0], (hi[1] - lo[1]) * spacing[1]);
        shots_[i] = {Pose{{(float(lo[0] + hi[0]) - float(width - 1)) * spacing[0] * 0.0005f,
                           (float(lo[1] + hi[1]) - float(height - 1)) * spacing[1] * 0.0005f,
                           sectionPosition(index) * 0.001f - (i == 0 ? 0.024f : 0.008f)},
                           yaw[i], pitch[i], extent * 0.00225f}, Plane::Axial, float(index), true};
    }
}

void PhotoAtlas::show(AnatomyView& view) const { view.showPhotographs(lf_mesh_view(shell_.get()), grid_); }

float PhotoAtlas::sectionPosition(float index) const {
    return (std::clamp(index, 0.0f, float(sliceCount() - 1)) - float(sliceCount() - 1) * 0.5f) * grid_.spacing_mm[2];
}

Pose PhotoAtlas::sectionPose(int stage, float index) const {
    const auto landmark = shot(stage);
    auto pose = landmark.pose;
    pose.center[2] += (sectionPosition(index) - sectionPosition(landmark.index)) * 0.001f;
    return pose;
}

unsigned PhotoAtlas::nearestSource(float index) const {
    const unsigned slice = std::lround(std::clamp(index, 0.0f, float(sliceCount() - 1)));
    return grid_.inferior_number - slice * grid_.stride;
}

int PhotoAtlas::sectionLandmark(float index) const {
    const auto match = std::find_if(shots_.begin(), shots_.end(), [index](const Shot& shot) {
        return std::abs(shot.index - index) < 0.01f;
    });
    return match == shots_.end() ? -1 : int(match - shots_.begin());
}

ScanSection PhotoAtlas::section(float index) const {
    ScanSection plane;
    plane.width = grid_.dimensions[0];
    plane.height = grid_.dimensions[1];
    plane.spacing = {grid_.spacing_mm[0], grid_.spacing_mm[1]};
    const size_t count = size_t(plane.width) * plane.height * 4;
    index = std::clamp(index, 0.0f, float(sliceCount() - 1));
    const auto start = unsigned(index);
    const auto* a = grid_.rgba + start * count;
    const auto* b = grid_.rgba + std::min(start + 1, sliceCount() - 1) * count;
    plane.color.assign(a, a + count);
    const auto second = index - start;
    if (second <= 0.0f) return plane;
    for (size_t i = 0; i < count; i += 4) {
        if (a[i + 3] && b[i + 3]) {
            for (size_t channel = 0; channel < 3; ++channel)
                plane.color[i + channel] = std::lround(std::lerp(float(a[i + channel]), float(b[i + channel]), second));
        } else if (b[i + 3]) {
            std::copy_n(b + i, 3, plane.color.data() + i);
        }
        plane.color[i + 3] = std::lround(std::lerp(float(a[i + 3]), float(b[i + 3]), second));
    }
    return plane;
}

int PhotoAtlas::tourStage(double seconds) { return seconds < 2.3 ? 0 : seconds < 5.6 ? 1 : 2; }

Shot PhotoAtlas::tour(double seconds) const {
    if (seconds < 1.1) {
        auto opening = shot(0);
        opening.pose.yaw += 0.28f;
        opening.pose.distance *= 1.12f;
        return blendShot(opening, shot(0), seconds / 1.1, sliceCount() - 1);
    }
    if (seconds < 4.9) return blendShot(shot(0), shot(1), (seconds - 1.8) / 2.8, sliceCount() - 1);
    return blendShot(shot(1), shot(2), (seconds - 5.1) / 3.3, sliceCount() - 1);
}

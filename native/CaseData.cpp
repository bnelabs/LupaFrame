#include "CaseData.h"

#include <vtkImageData.h>
#include <vtkImageReslice.h>
#include <vtkPointData.h>
#include <vtkSmartPointer.h>
#include <vtkUnsignedCharArray.h>

#include <algorithm>
#include <cmath>
#include <fstream>
#include <stdexcept>

struct CaseData::Images {
    std::array<vtkSmartPointer<vtkImageData>, 3> channels;
    std::array<vtkSmartPointer<vtkImageReslice>, 3> reslices;
};

CaseData::CaseData(const std::filesystem::path& path) {
    LfBytes failure{};
    case_.reset(lf_case_open(path.c_str(), &failure));
    if (!case_) {
        std::string message = failure.data ? std::string(reinterpret_cast<char*>(failure.data), failure.len) : "Unable to open case.";
        lf_bytes_drop(failure);
        throw std::runtime_error(message);
    }
    prepareVolume();
}

bool CaseData::selectTarget(unsigned index) {
    if (index >= targetCount()) return false;
    if (index == target_) return true;
    // VTK borrows the selected target's voxel storage from Rust.
    images_.reset();
    const bool selected = lf_case_select_target(case_.get(), index);
    if (selected) target_ = index;
    prepareVolume();
    return selected;
}

void CaseData::prepareVolume() {
    volume_ = lf_case_volume(case_.get());
    images_ = std::make_unique<Images>();
    const auto& d = volume_.dimensions;
    const auto& s = volume_.spacing_mm;
    const std::array inputs{volume_.signal, volume_.brain, volume_.finding};
    for (size_t i = 0; i < inputs.size(); ++i) {
        auto image = vtkSmartPointer<vtkImageData>::New();
        image->SetDimensions(d[0], d[1], d[2]);
        image->SetSpacing(s[0], s[1], s[2]);
        image->SetOrigin(-0.5 * (d[0] - 1) * s[0], -0.5 * (d[1] - 1) * s[1], -0.5 * (d[2] - 1) * s[2]);
        auto storage = vtkSmartPointer<vtkUnsignedCharArray>::New();
        storage->SetArray(const_cast<uint8_t*>(inputs[i]), vtkIdType(d[0]) * d[1] * d[2], 1);
        image->GetPointData()->SetScalars(storage);
        images_->channels[i] = image;
        auto sampler = vtkSmartPointer<vtkImageReslice>::New();
        sampler->SetInputData(image);
        sampler->SetOutputDimensionality(2);
        sampler->SetAutoCropOutput(false);
        if (i == 0) sampler->SetInterpolationModeToLinear();
        else sampler->SetInterpolationModeToNearestNeighbor();
        images_->reslices[i] = sampler;
    }
}

CaseData::~CaseData() = default;

int CaseData::normal(Plane plane) { return 2 - static_cast<int>(plane); }

std::array<int, 2> CaseData::axes(Plane plane) {
    constexpr std::array<std::array<int, 2>, 3> directions{{{0, 1}, {0, 2}, {1, 2}}};
    return directions.at(static_cast<size_t>(plane));
}

unsigned CaseData::sliceCount(Plane plane) const { return volume_.dimensions[normal(plane)]; }
unsigned CaseData::findingSlice(Plane plane) const { return volume_.finding_voxel[normal(plane)]; }

float CaseData::slicePosition(Plane plane, float index) const {
    const int axis = normal(plane);
    const float last = volume_.dimensions[axis] - 1;
    return (std::clamp(index, 0.0f, last) - last * 0.5f) * volume_.spacing_mm[axis];
}

float CaseData::rasPosition(Plane plane, unsigned index) const {
    const int axis = normal(plane);
    return volume_.ras_origin_mm[axis] + index * volume_.spacing_mm[axis];
}

std::array<float, 3> CaseData::findingPosition() const {
    return {slicePosition(Plane::Sagittal, findingSlice(Plane::Sagittal)),
            slicePosition(Plane::Coronal, findingSlice(Plane::Coronal)),
            slicePosition(Plane::Axial, findingSlice(Plane::Axial))};
}

ScanSection CaseData::section(Plane plane, float index) const {
    const auto [u, v] = axes(plane);
    const int w = normal(plane);
    ScanSection result;
    result.width = volume_.dimensions[u];
    result.height = volume_.dimensions[v];
    result.spacing = {volume_.spacing_mm[u], volume_.spacing_mm[v]};
    double origin[3]{}, x[3]{}, y[3]{}, z[3]{};
    x[u] = y[v] = 1.0;
    z[w] = plane == Plane::Coronal ? -1.0 : 1.0;
    origin[w] = slicePosition(plane, index);
    std::array<const uint8_t*, 3> voxels{};
    for (size_t i = 0; i < voxels.size(); ++i) {
        auto& sampler = images_->reslices[i];
        sampler->SetResliceAxesDirectionCosines(x, y, z);
        sampler->SetResliceAxesOrigin(origin);
        sampler->SetOutputOrigin(-0.5 * (result.width - 1) * result.spacing[0], -0.5 * (result.height - 1) * result.spacing[1], 0.0);
        sampler->SetOutputSpacing(result.spacing[0], result.spacing[1], 1.0);
        sampler->SetOutputExtent(0, static_cast<int>(result.width) - 1, 0, static_cast<int>(result.height) - 1, 0, 0);
        sampler->Update();
        voxels[i] = static_cast<const uint8_t*>(sampler->GetOutput()->GetScalarPointer());
        if (!voxels[i]) throw std::runtime_error("The scan section could not be sampled.");
    }
    const size_t size = size_t(result.width) * result.height;
    result.color.resize(4 * size);
    result.grayscale.assign(voxels[0], voxels[0] + size);
    for (size_t i = 0; i < size; ++i) {
        auto* pixel = result.color.data() + i * 4;
        const bool finding = voxels[2][i] != 0;
        if (!finding && !voxels[1][i]) continue;
        const float value = std::pow(voxels[0][i] / 255.0f, 0.75f);
        if (finding) {
            pixel[0] = 183 + 68 * value;
            pixel[1] = 59 + 47 * value;
            pixel[2] = 50 + 37 * value;
        } else {
            pixel[0] = 52 + 192 * value;
            pixel[1] = 28 + 149 * value;
            pixel[2] = 50 + 117 * value;
        }
        pixel[3] = 255;
    }
    return result;
}

bool CaseData::checkAlignment() const {
    const auto& p = volume_.finding_voxel;
    const auto& d = volume_.dimensions;
    const auto x = p[0] + d[0] * (p[1] + size_t(d[1]) * p[2]);
    for (const auto plane : {Plane::Axial, Plane::Coronal, Plane::Sagittal}) {
        const auto slice = section(plane, findingSlice(plane));
        const auto [u, v] = axes(plane);
        const auto i = p[u] + size_t(slice.width) * p[v];
        if (slice.grayscale[i] != volume_.signal[x] || slice.color[i * 4] < 183 ||
            slice.color[i * 4 + 1] >= 108 || slice.color[i * 4 + 3] != 255) return false;
    }
    return true;
}

void CaseData::saveSection(const std::filesystem::path& path, Plane plane, unsigned index) const {
    auto mesh = lf_case_stl(case_.get(), static_cast<uint32_t>(plane), index);
    if (mesh.len == 0) {
        lf_bytes_drop(mesh);
        throw std::runtime_error("The STL could not be generated for this section.");
    }
    if (!mesh.data || mesh.len <= 84) {
        lf_bytes_drop(mesh);
        throw std::runtime_error("The selected slice has no anatomy to export.");
    }
    std::ofstream output(path, std::ios::binary | std::ios::trunc);
    output.write(reinterpret_cast<const char*>(mesh.data), mesh.len);
    output.close();
    const bool success = output.good();
    lf_bytes_drop(mesh);
    if (!success) throw std::runtime_error("The section could not be exported to this location.");
}

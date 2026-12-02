#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <memory>
#include <string>
#include <vector>

extern "C" {
struct LfCase;
struct LfMesh;
struct LfPhotographs;
struct LfBytes { uint8_t* data; size_t len; };
struct LfText { const uint8_t* data; size_t len; };
struct LfVolume {
    uint32_t dimensions[3];
    float spacing_mm[3];
    float ras_origin_mm[3];
    uint32_t finding_voxel[3];
    float finding_volume_ml;
    const uint8_t* signal;
    const uint8_t* brain;
    const uint8_t* finding;
};
struct LfFollowup;
struct LfMriPreview;
struct LfMriGeometry {
    uint32_t dimensions[3];
    float spacing_mm[3];
    float ras_origin_mm[3];
};
struct LfNumberingSource {
    LfText fingerprint, studyUid, seriesUid, sequence, mriDate;
};
struct LfCaseNotes {
    LfText overview, collection, licence, sourceUrl, sequence, segmentation, preparation;
    LfText caseLabel, clinicCaseId, mriDate, seriesUid, findingLabel, sourceMriHash, sourceContourHash;
};
struct LfScanImage {
    uint32_t dimensions[2];
    float spacing_mm[2];
    uint32_t finding_pixel[2];
    LfBytes rgba;
};
struct LfMeshView {
    const float (*positions)[3];
    size_t vertex_count;
    const uint32_t* indices;
    size_t index_count;
};
struct LfPhotoView {
    uint32_t dimensions[3];
    float spacing_mm[3];
    uint32_t inferior_number, stride;
    const uint8_t* rgba;
    size_t len;
};
LfCase* lf_case_open(const char*, LfBytes*);
LfText lf_procedure_catalog();
void lf_case_drop(LfCase*);
bool lf_case_requires_lumbar_numbering(const LfCase*);
LfNumberingSource lf_case_numbering_source(const LfCase*);
LfMriPreview* lf_case_clone_numbering_image(const LfCase*);
uint32_t lf_case_target_count(const LfCase*);
LfText lf_case_target_id(const LfCase*, uint32_t index);
LfText lf_case_target_roster(const LfCase*);
bool lf_case_select_target(LfCase*, uint32_t index);
LfVolume lf_case_volume(const LfCase*);
LfCaseNotes lf_case_notes(const LfCase*);
LfScanImage lf_case_scan_image(const LfCase*, uint32_t plane, uint32_t index, bool outline);
LfMriPreview* lf_mri_preview_open(const char*);
void lf_mri_preview_drop(LfMriPreview*);
LfMriGeometry lf_mri_preview_geometry(const LfMriPreview*);
LfScanImage lf_mri_preview_slice(const LfMriPreview*, uint32_t plane, uint32_t index);
LfFollowup* lf_followup_open(const LfCase*, const char*);
void lf_followup_drop(LfFollowup*);
uint32_t lf_followup_days(const LfFollowup*);
LfScanImage lf_followup_scan_image(const LfCase*, const LfFollowup*, uint32_t plane, uint32_t index,
    bool preoperative, bool outline);
LfMeshView lf_case_mesh(const LfCase*, bool finding);
LfBytes lf_case_stl(const LfCase*, uint32_t plane, uint32_t index);
void lf_bytes_drop(LfBytes);
LfMesh* lf_mesh_open(const char*);
LfMeshView lf_mesh_view(const LfMesh*);
void lf_mesh_drop(LfMesh*);
LfPhotographs* lf_photographs_open(const char*);
LfPhotoView lf_photographs_view(const LfPhotographs*);
void lf_photographs_drop(LfPhotographs*);
}

enum class Plane : uint32_t { Axial, Coronal, Sagittal };

struct ScanSection {
    unsigned width = 0, height = 0;
    std::array<float, 2> spacing{};
    std::vector<uint8_t> color, grayscale;
};

class CaseData {
public:
    explicit CaseData(const std::filesystem::path& path);
    ~CaseData();
    const LfVolume& volume() const { return volume_; }
    bool requiresLumbarNumbering() const { return lf_case_requires_lumbar_numbering(case_.get()); }
    LfNumberingSource numberingSource() const { return lf_case_numbering_source(case_.get()); }
    LfMriPreview* cloneNumberingImage() const { return lf_case_clone_numbering_image(case_.get()); }
    unsigned targetCount() const { return lf_case_target_count(case_.get()); }
    unsigned selectedTarget() const { return target_; }
    LfText targetID(unsigned index) const { return lf_case_target_id(case_.get(), index); }
    LfText targetRoster() const { return lf_case_target_roster(case_.get()); }
    bool selectTarget(unsigned index);
    LfCaseNotes notes() const { return lf_case_notes(case_.get()); }
    LfMeshView mesh(bool finding) const { return lf_case_mesh(case_.get(), finding); }
    static int normal(Plane plane);
    static std::array<int, 2> axes(Plane plane);
    unsigned sliceCount(Plane plane) const;
    unsigned findingSlice(Plane plane) const;
    float slicePosition(Plane plane, float index) const;
    float rasPosition(Plane plane, unsigned index) const;
    std::array<float, 3> findingPosition() const;
    ScanSection section(Plane plane, float index) const;
    LfScanImage scanImage(Plane plane, unsigned index, bool outline) const {
        return lf_case_scan_image(case_.get(), static_cast<uint32_t>(plane), index, outline);
    }
    LfFollowup* openFollowup(const char* path) const { return lf_followup_open(case_.get(), path); }
    LfScanImage comparisonScan(const LfFollowup* followup, Plane plane, unsigned index,
        bool preoperative, bool outline) const {
        return lf_followup_scan_image(case_.get(), followup, static_cast<uint32_t>(plane), index, preoperative, outline);
    }
    void saveSection(const std::filesystem::path& path, Plane plane, unsigned index) const;
    bool checkAlignment() const;

private:
    void prepareVolume();

    struct Images;
    std::unique_ptr<LfCase, decltype(&lf_case_drop)> case_{nullptr, lf_case_drop};
    LfVolume volume_{};
    unsigned target_ = 0;
    std::unique_ptr<Images> images_;
};

inline std::string text(LfText value) {
    return {reinterpret_cast<const char*>(value.data), value.len};
}

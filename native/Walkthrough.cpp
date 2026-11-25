#include "Walkthrough.h"

#include <algorithm>
#include <cmath>
#include <numbers>

Shot caseShot(const CaseData& data, int stage) {
    Shot shot;
    const auto& volume = data.volume();
    const auto p = data.findingPosition();
    const float span = std::max({volume.dimensions[0] * volume.spacing_mm[0],
                                 volume.dimensions[1] * volume.spacing_mm[1],
                                 volume.dimensions[2] * volume.spacing_mm[2]});
    shot.index = data.findingSlice(shot.plane);
    if (stage == 0) {
        shot.pose = {{0.0f, 0.0f, 0.0f}, 0.63f, 0.38f, span * 0.00205f};
    } else if (stage == 1) {
        const float yaw = std::atan2(p[0], p[1]);
        shot.pose = {{p[0] * 0.001f, p[1] * 0.001f, p[2] * 0.001f}, yaw, 0.32f, span * 0.00134f};
        shot.brainOpacity = 0.33f;
    } else {
        shot.pose = {{p[0] * 0.00080f, p[1] * 0.00070f, p[2] * 0.00068f},
                     -0.13f, 0.08f, span * 0.00165f};
        shot.cut = true;
    }
    return shot;
}

Shot blendShot(const Shot& a, const Shot& b, double progress, unsigned lastSlice) {
    if (progress <= 0.0) return a;
    if (progress >= 1.0) return b;
    const auto t = float(progress);
    const float e = t * t * t * (t * (6.0f * t - 15.0f) + 10.0f);
    Shot out = b;
    for (size_t axis = 0; axis < 3; ++axis) out.pose.center[axis] = std::lerp(a.pose.center[axis], b.pose.center[axis], e);
    out.pose.yaw = a.pose.yaw + e * std::remainder(b.pose.yaw - a.pose.yaw, 2.0f * std::numbers::pi_v<float>);
    out.pose.pitch = std::lerp(a.pose.pitch, b.pose.pitch, e);
    out.pose.distance = std::lerp(a.pose.distance, b.pose.distance, e);
    out.brainOpacity = std::lerp(a.brainOpacity, b.brainOpacity, e);
    if (a.plane == b.plane) {
        out.cut = a.cut || b.cut;
        const float start = a.cut || !out.cut ? a.index : lastSlice;
        const float end = b.cut || !out.cut ? b.index : lastSlice;
        out.index = std::lerp(start, end, e);
    }
    return out;
}

int walkthroughStage(double seconds) { return seconds < 2.4 ? 0 : 1; }

Shot walkthroughFrame(const CaseData& data, double seconds) {
    const auto last = data.sliceCount(Plane::Coronal) - 1;
    auto a = caseShot(data, 0);
    const auto finding = caseShot(data, 1);
    if (seconds < 2.4) {
        auto opening = a;
        a.pose.yaw += 0.30f;
        a.pose.distance *= 1.07f;
        return blendShot(a, opening, seconds / 2.4, last);
    }
    if (seconds < 7.4) return blendShot(a, finding, (seconds - 2.4) / 5.0, last);
    auto held = finding;
    held.pose.yaw += 0.21f;
    held.pose.pitch += 0.12f;
    held.pose.distance *= 0.96f;
    return blendShot(finding, held, (seconds - 7.4) / (walkthroughLength - 7.4), last);
}

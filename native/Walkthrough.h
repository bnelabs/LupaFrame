#pragma once

#include "AnatomyView.h"

struct Shot {
    Pose pose;
    Plane plane = Plane::Coronal;
    float index = 0.0f;
    bool cut = false;
    float brainOpacity = 1.0f;
};

Shot caseShot(const CaseData& data, int stage);
Shot blendShot(const Shot& a, const Shot& b, double progress, unsigned lastSlice);
Shot walkthroughFrame(const CaseData& data, double seconds);
int walkthroughStage(double seconds);
constexpr double walkthroughLength = 12.0;

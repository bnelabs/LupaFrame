#pragma once

#include <filesystem>

enum class CaptureMode { Benchmark, Walkthrough, Film };

int runBenchmark(const std::filesystem::path& assets, const std::filesystem::path& output, CaptureMode mode);

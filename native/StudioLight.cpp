#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <fstream>
#include <numbers>

namespace {
using Vec = std::array<double, 3>;

double dot(Vec a, Vec b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }

struct Light {
    Vec toward, color;
    double spread, intensity;
};

std::array<uint8_t, 4> radiance(Vec value) {
    int exponent;
    const double brightest = std::max({value[0], value[1], value[2]});
    const double scale = std::frexp(brightest, &exponent) * 256.0 / brightest;
    return {uint8_t(value[0] * scale), uint8_t(value[1] * scale), uint8_t(value[2] * scale), uint8_t(exponent + 128)};
}
}

int main(int argc, char** argv) {
    if (argc != 2) return 1;
    constexpr int width = 256, height = 128;
    constexpr double pi = std::numbers::pi;
    auto lights = std::array{Light{{-0.67, 0.71, 0.84}, {1.0, 0.91, 0.84}, 15, 8.2},
                             Light{{0.82, 0.24, 0.53}, {0.62, 0.79, 1.0}, 22, 3.6},
                             Light{{0.15, -0.92, 0.76}, {0.78, 0.89, 1.0}, 16, 6.1}};
    for (auto& light : lights) {
        const double length = std::sqrt(dot(light.toward, light.toward));
        for (auto& value : light.toward) value /= length;
    }
    std::ofstream output(argv[1], std::ios::binary);
    output << "#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y " << height << " +X " << width << '\n';
    for (int row = 0; row < height; ++row) {
        std::array<std::array<uint8_t, width>, 4> channels{};
        const double pitch = pi * (0.5 - (row + 0.5) / height);
        for (int col = 0; col < width; ++col) {
            const double yaw = 2.0 * pi * ((col + 0.5) / width - 0.5);
            const Vec direction{std::sin(yaw) * std::cos(pitch), std::cos(yaw) * std::cos(pitch), std::sin(pitch)};
            Vec value{0.07, 0.081, 0.10};
            for (const auto& light : lights) {
                const double intensity = light.intensity * std::exp(light.spread * (dot(direction, light.toward) - 1.0));
                for (int channel = 0; channel < 3; ++channel) value[channel] += intensity * light.color[channel];
            }
            auto pixel = radiance(value);
            for (int channel = 0; channel < 4; ++channel) channels[channel][col] = pixel[channel];
        }
        const uint8_t header[]{2, 2, uint8_t(width >> 8), uint8_t(width)};
        output.write(reinterpret_cast<const char*>(header), sizeof(header));
        for (const auto& scanline : channels) {
            for (int offset = 0; offset < width; offset += 127) {
                const auto length = std::min(127, width - offset);
                output.put(char(length));
                output.write(reinterpret_cast<const char*>(scanline.data() + offset), length);
            }
        }
    }
    return output.good() ? 0 : 2;
}

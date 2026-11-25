#include "Reference.h"

#include <stdexcept>

void loadReference(AnatomyView& view, const std::filesystem::path& assets, bool cervical) {
    using Mesh = std::unique_ptr<LfMesh, decltype(&lf_mesh_drop)>;
    std::vector<Mesh> storage;
    std::vector<AnatomyLayer> layers;
    const auto append = [&](const std::filesystem::path& path, std::array<float, 3> color) {
        Mesh mesh(lf_mesh_open(path.c_str()), lf_mesh_drop);
        if (!mesh) throw std::runtime_error("Missing reference surface: " + path.filename().string());
        layers.push_back({lf_mesh_view(mesh.get()), color});
        storage.push_back(std::move(mesh));
    };
    if (cervical) {
        for (unsigned i = 0; i < 8; ++i)
            append(assets / "atlas" / ("layer-" + std::to_string(i) + ".gz"),
                i == 0 ? std::array{0.68f, 0.40f, 0.28f} : std::array{0.87f, 0.52f, 0.20f});
    } else {
        append(assets / "cortex" / "lh.gz", {0.62f, 0.314f, 0.254f});
        append(assets / "cortex" / "rh.gz", {0.60f, 0.293f, 0.226f});
    }
    view.showReference(layers);
}

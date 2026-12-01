#include "AnatomyView.h"

#include <backend/BufferDescriptor.h>
#include <backend/PixelBufferDescriptor.h>
#include <filament/Camera.h>
#include <filament/ColorGrading.h>
#include <filament/Engine.h>
#include <filament/IndexBuffer.h>
#include <filament/IndirectLight.h>
#include <filament/LightManager.h>
#include <filament/Material.h>
#include <filament/MaterialInstance.h>
#include <filament/RenderableManager.h>
#include <filament/Renderer.h>
#include <filament/Scene.h>
#include <filament/Skybox.h>
#include <filament/SwapChain.h>
#include <filament/Texture.h>
#include <filament/TextureSampler.h>
#include <filament/ToneMapper.h>
#include <filament/TransformManager.h>
#include <filament/VertexBuffer.h>
#include <filament/View.h>
#include <filament/Viewport.h>
#include <geometry/SurfaceOrientation.h>
#include <ktxreader/Ktx1Reader.h>
#include <math/mat4.h>
#include <utils/EntityManager.h>

#include <algorithm>
#include <cmath>
#include <fstream>
#include <iterator>
#include <stdexcept>

using namespace filament;
using namespace filament::math;
using utils::Entity;
using utils::EntityManager;

namespace {
constexpr float mm = 0.001f;
constexpr float3 cortexTint{0.51f, 0.245f, 0.199f};
constexpr float4 noClip{0.0f, 0.0f, 0.0f, 1.0f};

struct Vertex {
    float3 position;
    quatf tangent;
    float2 uv;
};

struct Part {
    Entity entity{};
    VertexBuffer* vertices = nullptr;
    IndexBuffer* indices = nullptr;
    MaterialInstance* material = nullptr;
    MaterialInstance* reveal = nullptr;
    bool translucent = false;
    bool revealing = false;
};

template<class T>
backend::BufferDescriptor upload(std::vector<T>&& values) {
    auto* owned = new std::vector<T>(std::move(values));
    return {owned->data(), owned->size() * sizeof(T), [](void*, size_t, void* user) {
        delete static_cast<std::vector<T>*>(user);
    }, owned};
}

Material* readMaterial(Engine& engine, const std::filesystem::path& path) {
    std::ifstream input(path, std::ios::binary);
    const std::vector<char> data((std::istreambuf_iterator<char>(input)), std::istreambuf_iterator<char>());
    if (data.empty()) throw std::runtime_error("Missing renderer material: " + path.filename().string());
    return Material::Builder().package(data.data(), data.size()).build(engine);
}
}

struct AnatomyView::Impl {
    Engine* engine = nullptr;
    Renderer* renderer = nullptr;
    Scene* scene = nullptr;
    View* view = nullptr;
    Camera* camera = nullptr;
    SwapChain* swap = nullptr;
    Skybox* backdrop = nullptr;
    IndirectLight* bounce = nullptr;
    Texture* studio = nullptr;
    ColorGrading* grade = nullptr;
    Material* tissue = nullptr;
    Material* ghost = nullptr;
    Material* specimen = nullptr;
    Material* reveal = nullptr;
    Material* photograph = nullptr;
    Material* portrait = nullptr;
    Material* scanMaterial = nullptr;
    Texture* scanTexture = nullptr;
    Texture* photographicVolume = nullptr;
    unsigned scanWidth = 0, scanHeight = 0;
    Plane scanPlane = Plane::Coronal;
    Entity cameraEntity{};
    std::vector<Entity> lights;
    std::vector<Part> anatomy;
    Part scan;
    Pose pose;
    bool hasCase = false;
    bool usesDisplay = false;
    bool film = false;

    ~Impl() {
        if (!engine) return;
        engine->flushAndWait();
        reset();
        for (auto light : lights) {
            scene->remove(light);
            engine->destroy(light);
            EntityManager::get().destroy(light);
        }
        if (scene) {
            scene->setSkybox(nullptr);
            scene->setIndirectLight(nullptr);
        }
        engine->destroy(backdrop);
        engine->destroy(bounce);
        engine->destroy(studio);
        engine->destroy(tissue);
        engine->destroy(ghost);
        engine->destroy(specimen);
        engine->destroy(reveal);
        engine->destroy(photograph);
        engine->destroy(portrait);
        engine->destroy(scanMaterial);
        engine->destroy(view);
        engine->destroy(grade);
        if (cameraEntity) {
            engine->destroyCameraComponent(cameraEntity);
            EntityManager::get().destroy(cameraEntity);
        }
        engine->destroy(scene);
        engine->destroy(renderer);
        engine->destroy(swap);
        Engine::destroy(&engine);
    }

    void release(Part& part) {
        if (!part.entity) return;
        scene->remove(part.entity);
        engine->destroy(part.entity);
        EntityManager::get().destroy(part.entity);
        engine->destroy(part.vertices);
        engine->destroy(part.indices);
        engine->destroy(part.material);
        engine->destroy(part.reveal);
        part = {};
    }

    void reset() {
        release(scan);
        engine->destroy(scanTexture);
        scanTexture = nullptr;
        scanWidth = scanHeight = 0;
        for (auto& part : anatomy) release(part);
        anatomy.clear();
        engine->destroy(photographicVolume);
        photographicVolume = nullptr;
    }

    void light(float3 direction, float3 color, float illuminance, bool shadows) {
        auto entity = EntityManager::get().create();
        LightManager::ShadowOptions options;
        options.mapSize = 2048;
        options.shadowFar = 0.62f;
        options.shadowNearHint = 0.06f;
        options.shadowFarHint = 0.55f;
        options.constantBias = 0.00028f;
        options.shadowBulbRadius = 0.14f;
        options.lispsm = false;
        options.screenSpaceContactShadows = shadows;
        options.maxShadowDistance = 0.008f;
        LightManager::Builder(LightManager::Type::DIRECTIONAL)
            .direction(normalize(direction)).color(color).intensity(illuminance)
            .castShadows(shadows).shadowOptions(options).build(*engine, entity);
        scene->addEntity(entity);
        lights.push_back(entity);
    }

    Part build(std::vector<Vertex>&& v, std::vector<uint32_t>&& ids, MaterialInstance* material, bool cast,
               uint8_t priority = 4) {
        float3 lo = v.front().position;
        float3 hi = lo;
        for (const auto& vertex : v) {
            lo = min(lo, vertex.position);
            hi = max(hi, vertex.position);
        }
        auto* vertices = VertexBuffer::Builder().vertexCount(v.size()).bufferCount(1)
            .attribute(VertexAttribute::POSITION, 0, VertexBuffer::AttributeType::FLOAT3, offsetof(Vertex, position), sizeof(Vertex))
            .attribute(VertexAttribute::TANGENTS, 0, VertexBuffer::AttributeType::FLOAT4, offsetof(Vertex, tangent), sizeof(Vertex))
            .attribute(VertexAttribute::UV0, 0, VertexBuffer::AttributeType::FLOAT2, offsetof(Vertex, uv), sizeof(Vertex))
            .build(*engine);
        vertices->setBufferAt(*engine, 0, upload(std::move(v)));
        auto* indices = IndexBuffer::Builder().indexCount(ids.size()).bufferType(IndexBuffer::IndexType::UINT).build(*engine);
        indices->setBuffer(*engine, upload(std::move(ids)));
        const auto entity = EntityManager::get().create();
        RenderableManager::Builder(1)
            .boundingBox({(lo + hi) * 0.5f, max((hi - lo) * 0.5f, float3(0.0003f))})
            .material(0, material)
            .geometry(0, RenderableManager::PrimitiveType::TRIANGLES, vertices, indices)
            .priority(priority)
            .castShadows(cast).receiveShadows(cast).screenSpaceContactShadows(cast).build(*engine, entity);
        scene->addEntity(entity);
        return {entity, vertices, indices, material};
    }

    void add(LfMeshView mesh, float3 tint, bool finding = false, SurfaceStyle style = SurfaceStyle::Tissue,
             float opacity = 1.0f) {
        if (!mesh.vertex_count || mesh.index_count < 3) throw std::runtime_error("A surface is empty.");
        std::vector<float3> positions(mesh.vertex_count);
        std::vector<float3> normals(mesh.vertex_count);
        for (size_t i = 0; i < positions.size(); ++i) {
            const auto& point = mesh.positions[i];
            positions[i] = {point[0] * mm, point[1] * mm, point[2] * mm};
        }
        for (size_t i = 0; i < mesh.index_count; i += 3) {
            const auto a = mesh.indices[i];
            const auto b = mesh.indices[i + 1];
            const auto c = mesh.indices[i + 2];
            const auto n = cross(positions[b] - positions[a], positions[c] - positions[a]);
            normals[a] += n;
            normals[b] += n;
            normals[c] += n;
        }
        for (auto& n : normals) n = dot(n, n) > 0.0f ? normalize(n) : float3(0, 0, 1);
        const bool shadedFolds = style == SurfaceStyle::Tissue;
        // Shade concave folds from the measured mesh without modifying the surface.
        std::vector<float> concavity(positions.size());
        std::vector<float> edgeCount(positions.size());
        for (size_t i = 0; shadedFolds && i < mesh.index_count; i += 3) {
            for (size_t k = 0; k < 3; ++k) {
                const auto a = mesh.indices[i + k];
                const auto b = mesh.indices[i + (k + 1) % 3];
                const auto edge = positions[b] - positions[a];
                const auto length = dot(edge, edge);
                if (length <= 0.0f) continue;
                const auto direction = edge / std::sqrt(length);
                concavity[a] += dot(normals[a], direction);
                concavity[b] -= dot(normals[b], direction);
                edgeCount[a] += 1.0f;
                edgeCount[b] += 1.0f;
            }
        }
        auto frame = std::unique_ptr<geometry::SurfaceOrientation>(geometry::SurfaceOrientation::Builder()
            .vertexCount(positions.size()).normals(normals.data()).build());
        std::vector<quatf> tangents(positions.size());
        frame->getQuats(tangents.data(), tangents.size());
        std::vector<Vertex> vertices;
        vertices.reserve(positions.size());
        for (size_t i = 0; i < positions.size(); ++i) {
            const float fold = std::clamp(concavity[i] / std::max(edgeCount[i], 1.0f), 0.0f, 1.0f);
            vertices.push_back({positions[i], tangents[i], {fold, 0}});
        }

        const bool portraitSkin = style == SurfaceStyle::PhotographicSkin;
        const bool translucent = style == SurfaceStyle::Skin || style == SurfaceStyle::Transparent
            || style == SurfaceStyle::ReferenceExterior || portraitSkin;
        const bool photographic = style == SurfaceStyle::Photograph;
        const bool solid = style == SurfaceStyle::Bone || style == SurfaceStyle::Instrument;
        auto* material = (solid ? specimen : portraitSkin ? portrait : photographic ? photograph : translucent ? ghost : tissue)->createInstance();
        material->setParameter("tint", tint);
        if (solid) {
            const bool metal = style == SurfaceStyle::Instrument;
            material->setParameter("metallic", metal ? 0.76f : 0.0f);
            material->setParameter("roughness", metal ? 0.31f : 0.72f);
            material->setParameter("clipPlane", noClip);
        } else if (translucent) {
            material->setParameter("opacity", opacity);
            if (!portraitSkin) material->setParameter("rimWeight", style == SurfaceStyle::Skin ? 1.0f : 0.0f);
        } else if (photographic) {
            material->setParameter("clipPlane", noClip);
        } else {
            material->setParameter("scatter", finding ? float3(0.5f, 0.16f, 0.10f) : float3(0.39f, 0.20f, 0.15f));
            material->setParameter("roughness", finding ? 0.55f : 0.42f);
            material->setParameter("thickness", finding ? 0.52f : 0.67f);
            material->setParameter("emission", style == SurfaceStyle::Nerve ? 0.17f : 0.0f);
            material->setParameter("clipPlane", noClip);
        }
        auto part = build(std::move(vertices), {mesh.indices, mesh.indices + mesh.index_count}, material,
            shadedFolds || photographic || solid, style == SurfaceStyle::Skin || style == SurfaceStyle::ReferenceExterior || portraitSkin ? 6 : 4);
        part.translucent = translucent;
        anatomy.push_back(part);
    }
};

AnatomyView::AnatomyView(const std::filesystem::path& assets, void* metalLayer,
                         unsigned headlessWidth, unsigned headlessHeight)
    : impl_(std::make_unique<Impl>()) {
    auto& p = *impl_;
    Engine::Config config;
    config.enableMultipleDirectionalLights = true;
    p.engine = Engine::Builder().backend(Engine::Backend::METAL).config(&config).build();
    if (!p.engine) throw std::runtime_error("Metal rendering could not start.");
    p.renderer = p.engine->createRenderer();
    p.usesDisplay = metalLayer != nullptr;
    Renderer::DisplayInfo display;
    display.refreshRate = p.usesDisplay ? 60.0f : 0.0f;
    p.renderer->setDisplayInfo(display);
    Renderer::FrameRateOptions pacing;
    pacing.headRoomRatio = 0.15f;
    p.renderer->setFrameRateOptions(pacing);
    p.scene = p.engine->createScene();
    p.view = p.engine->createView();
    p.swap = metalLayer ? p.engine->createSwapChain(metalLayer)
        : p.engine->createSwapChain(headlessWidth, headlessHeight, SwapChain::CONFIG_READABLE);
    p.cameraEntity = EntityManager::get().create();
    p.camera = p.engine->createCamera(p.cameraEntity);
    p.camera->setExposure(14.0f, 1.0f / 125.0f, 140.0f);
    p.view->setScene(p.scene);
    p.view->setCamera(p.camera);
    p.tissue = readMaterial(*p.engine, assets / "tissue.filamat");
    p.ghost = readMaterial(*p.engine, assets / "ghost.filamat");
    p.specimen = readMaterial(*p.engine, assets / "specimen.filamat");
    p.reveal = readMaterial(*p.engine, assets / "reveal.filamat");
    p.photograph = readMaterial(*p.engine, assets / "photograph.filamat");
    p.portrait = readMaterial(*p.engine, assets / "portrait.filamat");
    p.scanMaterial = readMaterial(*p.engine, assets / "section.filamat");

    AgxToneMapper tone(AgxToneMapper::AgxLook::NONE);
    p.grade = ColorGrading::Builder().toneMapper(&tone).build(*p.engine);
    p.view->setColorGrading(p.grade);
    p.backdrop = Skybox::Builder().color({0.007f, 0.012f, 0.021f, 1.0f}).build(*p.engine);
    p.scene->setSkybox(p.backdrop);
    std::ifstream studioFile(assets / "studio_ibl.ktx", std::ios::binary);
    const std::vector<uint8_t> studioBytes((std::istreambuf_iterator<char>(studioFile)), std::istreambuf_iterator<char>());
    if (studioBytes.empty()) throw std::runtime_error("Missing studio lighting asset.");
    auto* bundle = new ktxreader::Ktx1Bundle(studioBytes.data(), studioBytes.size());
    float3 ambient[9]{{0.31f, 0.37f, 0.46f}};
    const auto bands = bundle->getSphericalHarmonics(ambient) ? 3 : 1;
    p.studio = ktxreader::Ktx1Reader::createTexture(p.engine, bundle, false);
    p.bounce = IndirectLight::Builder().reflections(p.studio).irradiance(bands, ambient).intensity(7300.0f).build(*p.engine);
    p.scene->setIndirectLight(p.bounce);
    p.light({0.63f, -0.38f, -0.79f}, {1.0f, 0.91f, 0.85f}, 36000.0f, true);
    p.light({-0.63f, -0.31f, -0.2f}, {0.59f, 0.72f, 1.0f}, 6200.0f, false);
    p.light({-0.23f, 0.9f, -0.48f}, {0.84f, 0.93f, 1.0f}, 16200.0f, false);
    VignetteOptions vignette;
    vignette.enabled = true;
    vignette.midPoint = 0.62f;
    vignette.feather = 0.67f;
    vignette.color = {0.003f, 0.006f, 0.012f, 1.0f};
    p.view->setVignetteOptions(vignette);
    setQuality(Quality::Interactive);
}

AnatomyView::~AnatomyView() = default;

void AnatomyView::showCase(const CaseData& data, std::array<float, 3> findingTint) {
    auto& p = *impl_;
    p.reset();
    p.view->clearFrameHistory(*p.engine);
    p.hasCase = true;
    p.add(data.mesh(false), cortexTint);
    p.add(data.mesh(true), {findingTint[0], findingTint[1], findingTint[2]}, true);
}

void AnatomyView::showReference(std::span<const AnatomyLayer> layers) {
    auto& p = *impl_;
    p.reset();
    p.view->clearFrameHistory(*p.engine);
    p.hasCase = false;
    for (const auto& layer : layers)
        p.add(layer.mesh, float3(layer.color[0], layer.color[1], layer.color[2]), false, layer.style, layer.opacity);
}

void AnatomyView::showPhotographs(LfMeshView mesh, const LfPhotoView& grid, bool translucent,
                                  std::span<const AnatomyLayer> inside) {
    auto& p = *impl_;
    std::vector<AnatomyLayer> layers{{mesh, {0.51f, 0.34f, 0.235f}, translucent
        ? SurfaceStyle::PhotographicSkin : SurfaceStyle::Photograph}};
    layers.insert(layers.end(), inside.begin(), inside.end());
    showReference(layers);
    const auto [width, height, depth] = grid.dimensions;
    p.photographicVolume = Texture::Builder().width(width).height(height).depth(depth).levels(1)
        .sampler(Texture::Sampler::SAMPLER_3D).format(Texture::InternalFormat::SRGB8_A8).build(*p.engine);
    auto* owned = new std::vector<uint8_t>(grid.rgba, grid.rgba + grid.len);
    p.photographicVolume->setImage(*p.engine, 0, 0, 0, 0, width, height, depth,
        {owned->data(), owned->size(), Texture::Format::RGBA, Texture::Type::UBYTE,
         [](void*, size_t, void* user) { delete static_cast<std::vector<uint8_t>*>(user); }, owned});
    auto* material = p.anatomy.front().material;
    const TextureSampler smooth(TextureSampler::MinFilter::LINEAR, TextureSampler::MagFilter::LINEAR);
    material->setParameter("volume", p.photographicVolume, smooth);
    material->setParameter("sizeMetres", float3(width * grid.spacing_mm[0], height * grid.spacing_mm[1],
        depth * grid.spacing_mm[2]) * mm);
}

void AnatomyView::replaceLayer(unsigned index, const AnatomyLayer& layer) {
    auto& p = *impl_;
    p.add(layer.mesh, float3(layer.color[0], layer.color[1], layer.color[2]), false, layer.style, layer.opacity);
    std::swap(p.anatomy.at(index), p.anatomy.back());
    p.release(p.anatomy.back());
    p.anatomy.pop_back();
}

void AnatomyView::translateLayer(unsigned index, std::array<float, 3> positionMm) {
    auto& p = *impl_;
    const auto entity = p.anatomy.at(index).entity;
    auto& transforms = p.engine->getTransformManager();
    const float3 position{positionMm[0] * mm, positionMm[1] * mm, positionMm[2] * mm};
    transforms.setTransform(transforms.getInstance(entity), mat4f::translation(position));
}

void AnatomyView::showFinding(bool visible) {
    if (impl_->hasCase) showLayer(1, visible);
}

void AnatomyView::setBrainOpacity(float opacity) {
    auto& p = *impl_;
    if (!p.hasCase) return;
    auto& brain = p.anatomy.front();
    const bool visibleThrough = opacity < 0.995f;
    if (visibleThrough) {
        if (!brain.reveal) {
            brain.reveal = p.reveal->createInstance();
            brain.reveal->setParameter("tint", cortexTint);
        }
        brain.reveal->setParameter("opacity", std::clamp(opacity, 0.0f, 1.0f));
    }
    if (brain.revealing != visibleThrough) {
        auto& renderables = p.engine->getRenderableManager();
        const auto renderable = renderables.getInstance(brain.entity);
        renderables.setMaterialInstanceAt(renderable, 0, visibleThrough ? brain.reveal : brain.material);
        renderables.setCastShadows(renderable, !visibleThrough);
        brain.revealing = visibleThrough;
        p.view->clearFrameHistory(*p.engine);
    }
}

void AnatomyView::showLayer(unsigned index, bool visible) {
    auto& p = *impl_;
    if (index >= p.anatomy.size()) return;
    const auto entity = p.anatomy[index].entity;
    if (visible) p.scene->addEntity(entity);
    else p.scene->remove(entity);
}

void AnatomyView::setLayerOpacity(unsigned index, float opacity) {
    auto& p = *impl_;
    if (index >= p.anatomy.size() || !p.anatomy[index].translucent) return;
    p.anatomy[index].material->setParameter("opacity", std::clamp(opacity, 0.0f, 1.0f));
}

void AnatomyView::setSection(const CaseData& data, Plane plane, float index, const ScanSection& pixels) {
    setSection(plane, data.slicePosition(plane, index), pixels);
}

void AnatomyView::setSection(Plane plane, float positionMm, const ScanSection& pixels) {
    auto& p = *impl_;
    const auto [u, v] = CaseData::axes(plane);
    const int normal = CaseData::normal(plane);
    const float position = positionMm * mm;
    float4 clip{0, 0, 0, position};
    clip[normal] = 1.0f;
    for (auto& part : p.anatomy) part.material->setParameter("clipPlane", clip);
    if (!p.scan.entity || p.scanPlane != plane || p.scanWidth != pixels.width || p.scanHeight != pixels.height) {
        p.release(p.scan);
        p.engine->destroy(p.scanTexture);
        p.scanTexture = Texture::Builder().width(pixels.width).height(pixels.height).levels(1)
            .sampler(Texture::Sampler::SAMPLER_2D).format(Texture::InternalFormat::SRGB8_A8).build(*p.engine);
        p.scanPlane = plane;
        p.scanWidth = pixels.width;
        p.scanHeight = pixels.height;
        std::vector<Vertex> vertices;
        for (const float2 uv : {float2(0, 0), float2(1, 0), float2(1, 1), float2(0, 1)}) {
            float3 point{};
            point[u] = (uv.x - 0.5f) * pixels.width * pixels.spacing[0] * mm;
            point[v] = (uv.y - 0.5f) * pixels.height * pixels.spacing[1] * mm;
            vertices.push_back({point, quatf(1.0f), uv});
        }
        auto* material = p.scanMaterial->createInstance();
        material->setParameter("image", p.scanTexture, TextureSampler(TextureSampler::MinFilter::LINEAR, TextureSampler::MagFilter::LINEAR));
        material->setPolygonOffset(-1.0f, -1.0f);
        p.scan = p.build(std::move(vertices), {0, 1, 2, 0, 2, 3}, material, false);
    }
    auto* buffer = new std::vector<uint8_t>(pixels.color);
    auto descriptor = Texture::PixelBufferDescriptor(buffer->data(), buffer->size(), Texture::Format::RGBA,
        Texture::Type::UBYTE, [](void*, size_t, void* user) { delete static_cast<std::vector<uint8_t>*>(user); }, buffer);
    p.scanTexture->setImage(*p.engine, 0, std::move(descriptor));
    float3 translation{};
    translation[normal] = position;
    auto& transforms = p.engine->getTransformManager();
    transforms.setTransform(transforms.getInstance(p.scan.entity), mat4f::translation(translation));
    p.scene->addEntity(p.scan.entity);
}

void AnatomyView::clearSection() {
    auto& p = *impl_;
    for (auto& part : p.anatomy) part.material->setParameter("clipPlane", noClip);
    if (p.scan.entity) p.scene->remove(p.scan.entity);
}

void AnatomyView::setPose(const Pose& pose) { impl_->pose = pose; }

void AnatomyView::setQuality(Quality quality) {
    auto& p = *impl_;
    const bool detail = quality != Quality::Interactive;
    p.film = quality == Quality::Film;
    p.view->setDepthOfFieldOptions({});
    p.camera->setExposure(p.film ? 8.0f : 14.0f, p.film ? 1.0f / 383.0f : 1.0f / 125.0f, 140.0f);
    AmbientOcclusionOptions ambient;
    ambient.enabled = true;
    ambient.aoType = detail ? AmbientOcclusionOptions::AmbientOcclusionType::GTAO : AmbientOcclusionOptions::AmbientOcclusionType::SAO;
    ambient.radius = detail ? 0.020f : 0.016f;
    ambient.power = 1.35f;
    ambient.intensity = 1.1f;
    ambient.quality = p.film ? QualityLevel::ULTRA : detail ? QualityLevel::HIGH : QualityLevel::LOW;
    p.view->setAmbientOcclusionOptions(ambient);
    TemporalAntiAliasingOptions temporal;
    temporal.enabled = detail;
    temporal.feedback = 0.37f;
    temporal.sharpness = 0.12f;
    p.view->setTemporalAntiAliasingOptions(temporal);
    p.view->setAntiAliasing(detail ? View::AntiAliasing::NONE : View::AntiAliasing::FXAA);
    p.view->setShadowType(detail ? ShadowType::PCSS : ShadowType::PCF);
    DynamicResolutionOptions resolution;
    resolution.enabled = detail && p.usesDisplay;
    resolution.homogeneousScaling = true;
    resolution.minScale = {0.72f, 0.72f};
    resolution.sharpness = 0.36f;
    resolution.quality = QualityLevel::HIGH;
    p.view->setDynamicResolutionOptions(resolution);
}

bool AnatomyView::render(unsigned width, unsigned height, std::vector<uint8_t>* capture) {
    auto& p = *impl_;
    if (!width || !height || !p.renderer->beginFrame(p.swap)) return false;
    p.view->setViewport({0, 0, width, height});
    const auto& pose = p.pose;
    const double near = std::clamp(pose.distance * 0.018f, 0.006f, 0.09f);
    const double far = std::max(2.0f, pose.distance + 1.5f);
    p.camera->setProjection(37.0, double(width) / height, near, far, Camera::Fov::VERTICAL);
    if (p.film) {
        p.camera->setFocusDistance(std::max(0.07f, pose.distance - 0.055f));
        DepthOfFieldOptions optics;
        optics.enabled = !p.hasCase && (!p.scan.entity || !p.scene->hasEntity(p.scan.entity));
        optics.cocScale = 0.72f;
        optics.maxForegroundCOC = 4;
        optics.maxBackgroundCOC = 6;
        p.view->setDepthOfFieldOptions(optics);
    }
    const double3 center{pose.center[0], pose.center[1], pose.center[2]};
    const double3 from{std::sin(pose.yaw) * std::cos(pose.pitch), std::cos(pose.yaw) * std::cos(pose.pitch), std::sin(pose.pitch)};
    p.camera->lookAt(center + from * pose.distance, center, {0.0, 0.0, 1.0});
    p.renderer->render(p.view);
    if (capture) {
        capture->resize(size_t(width) * height * 4);
        p.renderer->readPixels(0, 0, width, height, {capture->data(), capture->size(), Texture::Format::RGBA, Texture::Type::UBYTE});
    }
    p.renderer->endFrame();
    return true;
}

void AnatomyView::wait() { impl_->engine->flushAndWait(); }

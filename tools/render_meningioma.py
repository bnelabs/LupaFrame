"""Render the scan-derived meningioma scene from LupaFrame's Rust geometry export."""

import argparse
import gzip
import json
import os
from pathlib import Path
import struct
import sys
import time

import bpy
from mathutils import Vector
import numpy as np

MM = 0.001
VIEW = Vector((-0.24, 0.87, 0.47)).normalized()


def mesh_arrays(path):
    payload = gzip.open(path, "rb").read() if path.suffix == ".gz" else path.read_bytes()
    vertices, indices = struct.unpack_from("<II", payload)
    points = np.frombuffer(payload, "<f4", count=3 * vertices, offset=8).reshape(-1, 3)
    triangles = np.frombuffer(payload, "<u4", count=indices, offset=8 + 12 * vertices)
    weights = np.frombuffer(payload, "<f4", offset=8 + 12 * vertices + 4 * indices)
    return points, triangles, weights


def geometry(name, points, triangles, weights, attribute_name="cut_surface"):
    mesh = bpy.data.meshes.new(name)
    mesh.vertices.add(len(points))
    mesh.vertices.foreach_set("co", np.ascontiguousarray(points, dtype=np.float32).ravel())
    mesh.loops.add(len(triangles))
    mesh.loops.foreach_set("vertex_index", np.ascontiguousarray(triangles, dtype=np.int32))
    count = len(triangles) // 3
    mesh.polygons.add(count)
    mesh.polygons.foreach_set("loop_start", np.arange(count, dtype=np.int32) * 3)
    mesh.polygons.foreach_set("use_smooth", np.ones(count, dtype=np.bool_))
    mesh.update(calc_edges=True)
    if len(weights) == len(points):
        attribute = mesh.attributes.new(attribute_name, "FLOAT", "POINT")
        attribute.data.foreach_set("value", weights)
    return mesh


def color(rgb):
    channels = (int(rgb[i:i + 2], 16) / 255.0 for i in (0, 2, 4))
    return tuple(c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in channels) + (1.0,)


def set_ramp(node, low, high, start=0.22, end=0.77):
    first, last = node.color_ramp.elements
    first.position, first.color = start, color(low)
    last.position, last.color = end, color(high)


def tissue(name, tumor=False, aperture=False):
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    nodes = material.node_tree.nodes
    link = material.node_tree.links.new
    shader = nodes.get("Principled BSDF")
    position = nodes.new("ShaderNodeNewGeometry").outputs["Position"]

    variation = nodes.new("ShaderNodeTexNoise")
    variation.inputs["Scale"].default_value = 310 if tumor else 215
    variation.inputs["Detail"].default_value = 3.3
    variation.inputs["Roughness"].default_value = 0.69
    link(position, variation.inputs["Vector"])
    pigment = nodes.new("ShaderNodeValToRGB")
    set_ramp(pigment, "643e42" if tumor else "84546a", "a66e62" if tumor else "c58d85")
    link(variation.outputs["Fac"], pigment.inputs["Fac"])

    grain = nodes.new("ShaderNodeTexNoise")
    grain.inputs["Scale"].default_value = 1650 if tumor else 1400
    grain.inputs["Detail"].default_value = 2.2
    link(position, grain.inputs["Vector"])
    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.16 if tumor else 0.10
    bump.inputs["Distance"].default_value = 0.00024 if tumor else 0.00015
    link(grain.outputs["Fac"], bump.inputs["Height"])
    link(bump.outputs["Normal"], shader.inputs["Normal"])

    shader.inputs["Roughness"].default_value = 0.44 if tumor else 0.36
    shader.inputs["IOR"].default_value = 1.38
    shader.inputs["Subsurface Weight"].default_value = 0.21 if tumor else 0.27
    shader.inputs["Subsurface Radius"].default_value = (1.0, 0.48, 0.30)
    shader.inputs["Subsurface Scale"].default_value = 0.0014
    shader.inputs["Coat Weight"].default_value = 0.11 if tumor else 0.16
    shader.inputs["Coat Roughness"].default_value = 0.25

    if tumor:
        surface = nodes.new("ShaderNodeAttribute")
        surface.attribute_name = "cut_surface"
        interior = nodes.new("ShaderNodeValToRGB")
        set_ramp(interior, "4d2728", "9b4e44")
        link(variation.outputs["Fac"], interior.inputs["Fac"])
        mix = nodes.new("ShaderNodeMixRGB")
        link(surface.outputs["Fac"], mix.inputs[0])
        link(pigment.outputs["Color"], mix.inputs[1])
        link(interior.outputs["Color"], mix.inputs[2])
        link(mix.outputs["Color"], shader.inputs["Base Color"])
    else:
        link(pigment.outputs["Color"], shader.inputs["Base Color"])

    if aperture:
        region = nodes.new("ShaderNodeAttribute")
        region.attribute_name = "viewing_cutaway"
        visibility = nodes.new("ShaderNodeMath")
        visibility.operation = "POWER"
        visibility.inputs[1].default_value = 0.7
        link(region.outputs["Fac"], visibility.inputs[0])
        cutaway = nodes.new("ShaderNodeMixShader")
        link(visibility.outputs[0], cutaway.inputs[0])
        link(shader.outputs[0], cutaway.inputs[1])
        link(nodes.new("ShaderNodeBsdfTransparent").outputs[0], cutaway.inputs[2])
        link(cutaway.outputs[0], nodes.get("Material Output").inputs["Surface"])
    return material


def aperture_weights(case, metadata, vertices, focus):
    # A fixed optical cutaway on the prepared brain surface. Project the original
    # tumor mask and veil only the display shell near its anterior interface.
    dimensions = metadata["dimensions"]
    count = np.prod(dimensions)
    with gzip.open(case / "volume.gz", "rb") as volume:
        volume.seek(2 * int(count))
        mask = np.frombuffer(volume.read(int(count)), np.uint8).reshape(dimensions, order="F")
    voxels = np.argwhere(mask != 0)
    tumor = (voxels - (np.array(dimensions) - 1.0) * 0.5) * metadata["spacing_mm"] - focus
    side = VIEW.cross(Vector((0, 0, 1))).normalized()
    up = side.cross(VIEW).normalized()
    transform = np.array([tuple(side), tuple(up), tuple(VIEW)], dtype=np.float32)
    projected = tumor @ transform.T
    step = 0.42
    margin = 10
    low = np.floor(projected[:, :2].min(axis=0) / step).astype(int) - margin
    uv = np.rint(projected[:, :2] / step).astype(int) - low
    front = np.full(uv.max(axis=0) + margin + 1, -np.inf, dtype=np.float32)
    np.maximum.at(front, (uv[:, 0], uv[:, 1]), projected[:, 2])
    # Expand the display window by less than 1 mm to avoid partial-volume fragments.
    expanded = front.copy()
    for dx in range(-2, 3):
        for dy in range(-2, 3):
            if dx * dx + dy * dy <= 4:
                expanded = np.maximum(expanded, np.roll(front, (dx, dy), axis=(0, 1)))
    surface = vertices @ transform.T
    texel = np.rint(surface[:, :2] / step).astype(int) - low
    near = ((texel >= 0) & (texel < expanded.shape)).all(axis=1)
    at = texel[near]
    mask_depth = expanded[at[:, 0], at[:, 1]]
    result = np.zeros(len(vertices), dtype=np.float32)
    clearance = surface[near, 2] - mask_depth
    result[near] = np.where(np.isfinite(clearance), np.clip((clearance + 4.5) / 1.5, 0.0, 1.0), 0.0)
    return result


def aim(obj, target):
    obj.rotation_euler = (Vector(target) - obj.location).to_track_quat("-Z", "Y").to_euler()


def area_light(name, position, target, energy, diameter, tint, height=None):
    light = bpy.data.lights.new(name, "AREA")
    light.energy = energy
    light.color = tint
    light.shape = "DISK" if height is None else "RECTANGLE"
    light.size = diameter
    if height is not None:
        light.size_y = height
    obj = bpy.data.objects.new(name, light)
    bpy.context.collection.objects.link(obj)
    obj.location = position
    aim(obj, target)


def create_object(name, mesh, material):
    mesh.materials.append(material)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    return obj


def instrument(direction):
    # Representative hollow aspirator, with a brushed steel tip and insulated shaft.
    axis = Vector(direction).normalized()
    u = axis.cross(Vector((0.0, 0.0, 1.0))).normalized()
    v = axis.cross(u)
    rings = ((2.0, 1.18), (0.22, 1.18), (0.0, 1.31), (0.25, 1.52), (0.62, 1.57),
             (13.0, 1.52), (15.0, 1.87), (21.0, 1.87), (23.0, 2.55), (27.0, 2.65),
             (31.0, 3.5), (100.0, 3.5))
    from math import tau, sin, cos
    vertices, faces = [], []
    for depth, radius in rings:
        for j in range(48):
            angle = tau * j / 48
            vertices.append(tuple((axis * depth + (u * cos(angle) + v * sin(angle)) * radius) * MM))
    for i in range(len(rings) - 1):
        for j in range(48):
            a, b = i * 48 + j, i * 48 + (j + 1) % 48
            faces.append((a, b, b + 48, a + 48))
    mesh = bpy.data.meshes.new("Aspirator")
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    steel = bpy.data.materials.new("Brushed stainless steel")
    steel.use_nodes = True
    bsdf = steel.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = color("b8bcc1")
    bsdf.inputs["Metallic"].default_value = 0.90
    bsdf.inputs["Roughness"].default_value = 0.24
    sheath = bpy.data.materials.new("Instrument sheath")
    sheath.use_nodes = True
    bsdf = sheath.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = color("344047")
    bsdf.inputs["Roughness"].default_value = 0.39
    tip = create_object("Aspirator", mesh, steel)
    mesh.materials.append(sheath)
    for polygon in mesh.polygons:
        polygon.use_smooth = True
        polygon.material_index = int(polygon.index >= 9 * 48)
    return tip


def device(scene, mode, samples):
    if mode == "eevee":
        scene.render.engine = "BLENDER_EEVEE_NEXT"
        scene.eevee.taa_render_samples = samples
        return
    scene.render.engine = "CYCLES"
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.cycles.adaptive_threshold = 0.04
    scene.cycles.max_bounces = 8
    scene.cycles.transparent_max_bounces = 8
    preferences = bpy.context.preferences.addons["cycles"].preferences
    try:
        preferences.compute_device_type = "METAL"
        preferences.get_devices()
        metal = [gpu for gpu in preferences.devices if gpu.type == "METAL"]
        if metal:
            for gpu in preferences.devices:
                gpu.use = gpu in metal
            scene.cycles.device = "GPU"
    except (RuntimeError, TypeError):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", type=Path)
    parser.add_argument("frames", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--engine", choices=("cycles", "eevee"), default="cycles")
    parser.add_argument("--resolution", type=int, default=1440, help="Output width in pixels")
    parser.add_argument("--samples", type=int, default=32)
    parser.add_argument("--frame", type=int, action="append", help="Render only the selected frame indices")
    parser.add_argument("--plain-cortex", action="store_true", help="Show the entire prepared cortex without a viewing cutaway")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:])
    args.output.mkdir(parents=True, exist_ok=True)

    metadata = json.loads((args.case / "demo.json").read_text())
    focus = np.array([(i - (n - 1) / 2) * s for i, n, s in
                      zip(metadata["finding"], metadata["dimensions"], metadata["spacing_mm"])], dtype=np.float32)
    sequence = json.loads((args.frames / "sequence.json").read_text())

    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    device(scene, args.engine, args.samples)
    scene.render.resolution_x = args.resolution
    scene.render.resolution_y = round(args.resolution * 9 / 16)
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.film_transparent = False
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "AgX - Medium High Contrast"
    scene.view_settings.exposure = -0.67

    world = bpy.data.worlds.new("Operating microscope")
    world.use_nodes = True
    world.node_tree.nodes.get("Background").inputs[0].default_value = color("171c21")
    world.node_tree.nodes.get("Background").inputs[1].default_value = 0.75
    scene.world = world

    cortex = tissue("Cortical surface", aperture=not args.plain_cortex)
    lesion = tissue("Meningioma", tumor=True)
    points, ids, _ = mesh_arrays(args.case / "brain.gz")
    weights = aperture_weights(args.case, metadata, points - focus, focus) if not args.plain_cortex else []
    brain = geometry("Cortex", (points - focus) * MM, ids, weights, "viewing_cutaway")
    create_object("MRI-derived cortex", brain, cortex)
    tumor = create_object("Published tumor mask", bpy.data.meshes.new("Initial tumor"), lesion)
    shaft = instrument(sequence["axis"])
    camera = bpy.data.objects.new("Exoscope", bpy.data.cameras.new("Exoscope"))
    bpy.context.collection.objects.link(camera)
    scene.camera = camera
    camera.data.type = "ORTHO"
    camera.data.clip_start = 0.002
    camera.data.clip_end = 8.0

    area_light("Microscope key", (-0.044, 0.101, 0.115), (0, 0, 0), 0.68, 0.071, (1.0, 0.96, 0.93))
    area_light("Diffuse fill", (0.088, 0.126, 0.008), (0, 0, 0), 0.23, 0.11, (0.88, 0.94, 1.0))
    area_light("Peripheral reflection", (0.055, -0.023, 0.10), (0, 0.004, 0), 0.45, 0.06, (1.0, 0.93, 0.87), 0.033)
    area_light("Lens fill", (0.004, 0.113, 0.057), (0, 0, 0), 0.10, 0.058, (1.0, 0.95, 0.93))

    previous = None
    previous_item = None
    previous_image = None
    items = sequence["frames"]
    for index in args.frame or range(len(items)):
        started = time.monotonic()
        item = items[index]
        image = args.output / f"frame-{index:04d}.png"
        if item == previous_item:
            image.unlink(missing_ok=True)
            os.link(previous_image, image)
            continue
        if item["mesh"] != previous:
            points, ids, weights = mesh_arrays(args.frames / item["mesh"])
            mesh = geometry("Tumor", (points - focus) * MM, ids, weights)
            mesh.materials.append(lesion)
            old = tumor.data
            tumor.data = mesh
            bpy.data.meshes.remove(old)
            previous = item["mesh"]
        shaft.location = Vector((np.array(item["tip"]) - focus) * MM)
        shaft.hide_render = not item["tool_visible"]

        approach = item.get("approach", 1.0)
        target = Vector((-0.010, -0.042, 0.013)).lerp(Vector((-0.002, 0.001, 0.001)), approach)
        camera.location = target + VIEW * 0.191
        camera.data.ortho_scale = 0.226 - 0.146 * approach
        aim(camera, target)

        scene.render.filepath = str(image)
        bpy.ops.render.render(write_still=True)
        previous_item, previous_image = item, image
        print(f"Frame {index} rendered in {time.monotonic() - started:.2f} s", flush=True)


if __name__ == "__main__":
    main()

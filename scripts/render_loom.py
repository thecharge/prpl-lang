"""Render the native PRPL centerlines in Blender. See examples/hopf_loom/README.md."""

import json
import math
from pathlib import Path
import subprocess
import sys

import bpy
from mathutils import Vector

PALETTE = [(0.01, 0.48, 0.54), (0.025, 0.17, 0.45), (0.83, 0.21, 0.055), (1, 0.57, 0.19)]


def material(index):
    mat = bpy.data.materials.new(f"Wire {index}")
    mat.use_nodes = True
    shader = mat.node_tree.nodes.get("Principled BSDF")
    color = (*PALETTE[index], 1)
    shader.inputs["Base Color"].default_value = color
    shader.inputs["Metallic"].default_value = 0.72
    shader.inputs["Roughness"].default_value = 0.22
    shader.inputs["Emission Color"].default_value = color
    shader.inputs["Emission Strength"].default_value = 0.13
    return mat


def light(position, power, color, size):
    bpy.ops.object.light_add(type="AREA", location=position)
    lamp = bpy.context.object
    lamp.data.energy = power
    lamp.data.color = color
    lamp.data.shape = "RECTANGLE"
    lamp.data.size = size
    lamp.data.size_y = 2
    lamp.rotation_euler = (-lamp.location).to_track_quat("-Z", "Y").to_euler()


def studio(samples):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 3
    scene.world = bpy.data.worlds.new("Midnight")
    scene.world.node_tree.nodes.get("Background").inputs[0].default_value = (0.002, 0.004, 0.012, 1)
    scene.render.resolution_x = 1440 if samples > 4 else 800
    scene.render.resolution_y = scene.render.resolution_x * 2 // 3
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    bpy.ops.object.camera_add()
    scene.camera = bpy.context.object
    scene.camera.data.lens = 53
    light((-4, -4, 7), 1650, (1, 0.88, 0.76), 7)
    light((4, 1, -5), 1300, (0.24, 0.64, 1), 6)
    light((4, 5, 5), 1850, (0.8, 0.95, 1), 5)
    light((-4, 4, 1), 980, (1, 0.38, 0.14), 4)
    return scene


def wire(index, mats):
    shape = bpy.data.curves.new(f"Fiber {index}", "CURVE")
    shape.dimensions = "3D"
    shape.bevel_depth = 0.048
    shape.bevel_resolution = 3
    shape.materials.append(mats[(index // 3) % 4])
    spline = shape.splines.new("POLY")
    spline.use_cyclic_u = True
    spline.points.add(127)
    bpy.context.collection.objects.link(bpy.data.objects.new(shape.name, shape))
    return spline


def render(binary, folder, count, samples, phase, start=0):
    scene = studio(samples)
    mats = [material(i) for i in range(4)]
    wires = [wire(i, mats) for i in range(48)]
    for i in range(start, count):
        t = math.tau * (i + phase) / count
        depth = str(round(45 + 35 * math.cos(t)))
        data = json.loads(subprocess.check_output([binary, "48", "5", depth, "0"]))
        for spline, path in zip(wires, data["paths"], strict=True):
            for point, p in zip(spline.points, path, strict=True):
                point.co = (p["x"], p["y"], p["z"], 1)
        tilt = 0.72 + 0.69 * math.sin(t)
        xy = math.cos(tilt)
        direction = Vector((xy * math.sin(t + 0.35), -xy * math.cos(t + 0.35), math.sin(tilt)))
        scene.camera.location = direction * (18.6 + 2.4 * math.cos(t))
        scene.camera.rotation_euler = (-direction).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = str(Path(folder) / f"{i:04}.png")
        bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    exe, output, frames, quality, phase, *start = sys.argv[sys.argv.index("--") + 1:]
    render(exe, output, int(frames), int(quality), float(phase), int(start[0]) if start else 0)

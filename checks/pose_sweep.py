"""Render a rigged GLB at its neutral and extreme frames with ONE fixed camera.

Why: a model that looks right at rest can break when it moves (arms pass through each
other, a lid cuts into the eye, a hand leaves the frame). Comparing poses under the
same camera shows these breaks. The camera is framed from the deformed vertices of
every sampled frame, so no pose is cut off by a camera fitted to the rest pose.

Usage (Blender 4.2 or later):
  blender -b --python-exit-code 1 -P checks/pose_sweep.py -- MODEL.glb OUT_DIR [--frames 1,24,48] [--samples 12] [--size 768] [--ignore Name1,Name2]

--ignore drops helper meshes (a backdrop sphere, a collision proxy) from framing and
rendering. The report lists every mesh with its height, so a hidden helper is easy to spot.
Without --frames the script samples the first animation evenly (--samples frames).
Writes OUT_DIR/frame_XXXX.png and OUT_DIR/report.json. The report lists, for each frame,
how much wider or taller the pose is than the first frame. Frames above 1.25x go to the
"review" list for a person to look at first. The frame that differs most from the first
frame is always in the list as "extreme_frame". Exit 0 = every frame rendered, 1 = a render
is missing, 2 = bad input. A pass does not judge the pose; a person does.
"""
import json
import math
import os
import sys

import bpy
from mathutils import Vector

MARGIN = 0.04  # fraction of the image kept free on each side when framing


def args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    if len(argv) < 2:
        print(__doc__)
        sys.exit(2)
    opts = {"glb": argv[0], "out": argv[1], "frames": None, "samples": 12, "size": 768, "ignore": []}
    for i, a in enumerate(argv):
        if a == "--frames":
            opts["frames"] = [int(x) for x in argv[i + 1].split(",")]
        elif a == "--samples":
            opts["samples"] = int(argv[i + 1])
        elif a == "--ignore":
            opts["ignore"] = argv[i + 1].split(",")
        elif a == "--size":
            opts["size"] = int(argv[i + 1])
    return opts


def load(path, ignore):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=os.path.abspath(path))
    meshes = []
    for o in bpy.context.scene.objects:
        if o.type != "MESH":
            continue
        if o.name in ignore:
            o.hide_render = True
            continue
        meshes.append(o)
    if not meshes:
        print("FAIL[pose_sweep] no mesh in the file")
        sys.exit(2)
    return meshes


def frame_list(opts):
    if opts["frames"]:
        return opts["frames"]
    start, end = bpy.context.scene.frame_start, bpy.context.scene.frame_end
    for act in bpy.data.actions:
        start, end = int(act.frame_range[0]), int(act.frame_range[1])
        break
    n = max(2, opts["samples"])
    return sorted({round(start + (end - start) * i / (n - 1)) for i in range(n)})


def world_points(meshes):
    deps = bpy.context.evaluated_depsgraph_get()
    pts = []
    for o in meshes:
        ev = o.evaluated_get(deps)
        me = ev.to_mesh()
        mw = ev.matrix_world
        pts.extend(mw @ v.co for v in me.vertices)
        ev.to_mesh_clear()
    return pts


def fit_camera(all_pts, size):
    lo = Vector((min(p.x for p in all_pts), min(p.y for p in all_pts), min(p.z for p in all_pts)))
    hi = Vector((max(p.x for p in all_pts), max(p.y for p in all_pts), max(p.z for p in all_pts)))
    center, extent = (lo + hi) / 2, hi - lo
    cam_data = bpy.data.cameras.new("SweepCam")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = max(extent.x, extent.z) * (1 + 4 * MARGIN)
    cam = bpy.data.objects.new("SweepCam", cam_data)
    bpy.context.scene.collection.objects.link(cam)
    cam.location = center + Vector((0, -(extent.y + max(extent.x, extent.z)) * 2, 0))
    cam.rotation_euler = (math.pi / 2, 0, 0)  # glTF +Y up becomes Blender +Z up; look along +Y
    scene = bpy.context.scene
    scene.camera = cam
    scene.render.resolution_x = scene.render.resolution_y = size
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "MATERIAL"
    scene.render.film_transparent = False
    return cam


def extent(pts):
    xs, zs = [p.x for p in pts], [p.z for p in pts]
    return max(xs) - min(xs), max(zs) - min(zs)


def main():
    opts = args()
    os.makedirs(opts["out"], exist_ok=True)
    meshes = load(opts["glb"], opts["ignore"])
    frames = frame_list(opts)
    scene = bpy.context.scene
    per_frame, all_pts = {}, []
    for f in frames:
        scene.frame_set(f)
        pts = world_points(meshes)
        per_frame[f] = pts
        all_pts.extend(pts)
    cam = fit_camera(all_pts, opts["size"])
    report = {"file": opts["glb"], "frames": [], "review": [], "ignored": opts["ignore"],
              "meshes": {o.name: len(o.data.vertices) for o in meshes}}
    w0, h0 = extent(per_frame[frames[0]])
    missing = 0
    for f in frames:
        scene.frame_set(f)
        path = os.path.join(os.path.abspath(opts["out"]), f"frame_{f:04d}.png")
        scene.render.filepath = path
        bpy.ops.render.render(write_still=True)
        missing += 0 if os.path.isfile(path) else 1
        w, h = extent(per_frame[f])
        grow = round(max(w / w0 if w0 else 1, h / h0 if h0 else 1), 3)
        report["frames"].append({"frame": f, "extent_vs_first": grow})
        if grow > 1.25:
            report["review"].append(f)
    extreme = max(report["frames"], key=lambda r: r["extent_vs_first"])["frame"]
    report["extreme_frame"] = extreme
    if extreme not in report["review"]:
        report["review"].append(extreme)
    report["verdict"] = "pass" if missing == 0 else "fail"
    fails = missing
    with open(os.path.join(opts["out"], "report.json"), "w") as fh:
        json.dump(report, fh, indent=1)
    print(json.dumps({"verdict": report["verdict"], "frames": len(frames), "out": opts["out"]}))
    if fails:
        print(f"FAIL[pose_sweep] {fails} render(s) missing")
        print("FIX[pose_sweep] Check free disk space and the Blender log, then run the same command again.")
    sys.exit(1 if fails else 0)


main()

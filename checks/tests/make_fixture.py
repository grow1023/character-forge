"""Blender script: build a tiny rigged, animated test character and export it as GLB.
A box body, one arm bone that swings up by 120 degrees between frame 1 and frame 24,
and one shape key named Smile. Usage: blender -b -P make_fixture.py -- OUT.glb"""
import math
import sys

import bpy

out = sys.argv[sys.argv.index("--") + 1]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.mesh.primitive_cube_add(size=1, location=(0, 0, 1))
body = bpy.context.object
bpy.ops.mesh.primitive_cube_add(size=1, location=(0.9, 0, 1.3), scale=(0.8, 0.15, 0.15))
arm = bpy.context.object
bpy.ops.object.select_all(action="DESELECT")
body.select_set(True); arm.select_set(True)
bpy.context.view_layer.objects.active = body
bpy.ops.object.join()
body.shape_key_add(name="Basis")
smile = body.shape_key_add(name="Smile")
for v in smile.data:
    v.co.z += 0.05
bpy.ops.object.armature_add(location=(0.5, 0, 1.3))
rig = bpy.context.object
bpy.ops.object.mode_set(mode="EDIT")
b = rig.data.edit_bones[0]
b.name = "arm"; b.head = (0, 0, 0); b.tail = (1, 0, 0)
bpy.ops.object.mode_set(mode="OBJECT")
bpy.ops.object.select_all(action="DESELECT")
body.select_set(True); rig.select_set(True)
bpy.context.view_layer.objects.active = rig
bpy.ops.object.parent_set(type="ARMATURE_AUTO")
pb = rig.pose.bones["arm"]
pb.rotation_mode = "XYZ"
for frame, angle in ((1, 0), (24, 120)):
    pb.rotation_euler = (0, math.radians(-angle), 0)
    pb.keyframe_insert("rotation_euler", frame=frame)
bpy.context.scene.frame_start, bpy.context.scene.frame_end = 1, 24
bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_animations=True, export_morph=True)

#!/usr/bin/env python3
"""Read a .glb file and report what a reviewer needs before rigging or rendering.

Usage:
  python3 checks/glb_inspect.py MODEL.glb [--max-tris N] [--need-skin] [--need-morphs]

Prints one JSON object. Exit 0 = every requested condition holds, 1 = a condition fails,
2 = the file is not a valid GLB. Standard library only.
"""
import json
import struct
import sys

GLB_MAGIC = 0x46546C67  # "glTF"
JSON_CHUNK = 0x4E4F534A
TRIANGLES = 4


def read_glb(path):
    with open(path, "rb") as f:
        data = f.read()
    if len(data) < 20:
        raise ValueError("file shorter than a GLB header")
    magic, version, length = struct.unpack_from("<III", data, 0)
    if magic != GLB_MAGIC:
        raise ValueError("not a GLB file (bad magic)")
    if version != 2:
        raise ValueError(f"GLB version {version}, need 2")
    if length != len(data):
        raise ValueError(f"header length {length} != file size {len(data)}")
    chunk_len, chunk_type = struct.unpack_from("<II", data, 12)
    if chunk_type != JSON_CHUNK:
        raise ValueError("first chunk is not JSON")
    return json.loads(data[20:20 + chunk_len].decode("utf-8"))


def triangle_count(gltf):
    acc = gltf.get("accessors", [])
    tris = 0
    for mesh in gltf.get("meshes", []):
        for prim in mesh.get("primitives", []):
            if prim.get("mode", TRIANGLES) != TRIANGLES:
                continue
            if "indices" in prim:
                tris += acc[prim["indices"]]["count"] // 3
            elif "POSITION" in prim.get("attributes", {}):
                tris += acc[prim["attributes"]["POSITION"]]["count"] // 3
    return tris


def bounds(gltf):
    lo, hi = [float("inf")] * 3, [float("-inf")] * 3
    acc = gltf.get("accessors", [])
    for mesh in gltf.get("meshes", []):
        for prim in mesh.get("primitives", []):
            a = prim.get("attributes", {}).get("POSITION")
            if a is None or "min" not in acc[a]:
                continue
            lo = [min(x, y) for x, y in zip(lo, acc[a]["min"])]
            hi = [max(x, y) for x, y in zip(hi, acc[a]["max"])]
    if lo[0] == float("inf"):
        return None
    return {"min": lo, "max": hi, "size": [h - l for l, h in zip(lo, hi)]}


def summarize(gltf):
    morphs = sorted({
        name
        for mesh in gltf.get("meshes", [])
        for name in mesh.get("extras", {}).get("targetNames", [])
    })
    return {
        "meshes": len(gltf.get("meshes", [])),
        "triangles": triangle_count(gltf),
        "materials": len(gltf.get("materials", [])),
        "textures": len(gltf.get("textures", [])),
        "skins": len(gltf.get("skins", [])),
        "joints": sum(len(s.get("joints", [])) for s in gltf.get("skins", [])),
        "morph_targets": morphs,
        "animations": [a.get("name", f"anim{i}") for i, a in enumerate(gltf.get("animations", []))],
        "bounds": bounds(gltf),
    }


def check(summary, max_tris=None, need_skin=False, need_morphs=False):
    fails = []
    if summary["meshes"] == 0:
        fails.append("no mesh")
    if max_tris is not None and summary["triangles"] > max_tris:
        fails.append(f"triangles {summary['triangles']} > {max_tris}")
    if need_skin and summary["joints"] == 0:
        fails.append("no skin joints (not rigged)")
    if need_morphs and not summary["morph_targets"]:
        fails.append("no named morph targets (no facial shapes)")
    return fails


def main(argv):
    args = argv[1:]
    if not args or args[0].startswith("-"):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    path, max_tris = args[0], None
    if "--max-tris" in args:
        max_tris = int(args[args.index("--max-tris") + 1])
    try:
        gltf = read_glb(path)
    except (OSError, ValueError, json.JSONDecodeError) as e:
        print(json.dumps({"file": path, "error": str(e)}))
        print(f"FAIL[glb_inspect] {e}", file=sys.stderr)
        print("FIX[glb_inspect] Export the model again as binary glTF 2.0 (.glb).", file=sys.stderr)
        return 2
    summary = summarize(gltf)
    fails = check(summary, max_tris, "--need-skin" in args, "--need-morphs" in args)
    print(json.dumps({"file": path, **summary, "fails": fails}, ensure_ascii=False))
    for f in fails:
        print(f"FAIL[glb_inspect] {f}", file=sys.stderr)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

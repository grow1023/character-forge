#!/usr/bin/env bash
# Self-test for checks/: a good fixture must pass, a broken file must fail.
set -u
here="$(cd "$(dirname "$0")" && pwd)"; root="$here/.."
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
fail=0
blender -b --python-exit-code 1 -P "$here/make_fixture.py" -- "$tmp/fixture.glb" >"$tmp/make.log" 2>&1 || { echo "FAIL[checks] fixture build"; tail -5 "$tmp/make.log"; exit 1; }
python3 "$root/glb_inspect.py" "$tmp/fixture.glb" --need-skin --need-morphs >"$tmp/inspect.json" || { echo "FAIL[checks] glb_inspect rejected a good rigged model"; fail=1; }
python3 - "$tmp/inspect.json" <<'PY' || fail=1
import json, sys
s = json.load(open(sys.argv[1]))
assert s["joints"] >= 1 and "Smile" in s["morph_targets"] and s["animations"], s
PY
printf 'not a glb' > "$tmp/bad.glb"
python3 "$root/glb_inspect.py" "$tmp/bad.glb" >/dev/null 2>&1; [ $? -eq 2 ] || { echo "FAIL[checks] bad file was not rejected with exit 2"; fail=1; }
python3 "$root/glb_inspect.py" "$tmp/fixture.glb" --max-tris 1 >/dev/null 2>&1; [ $? -eq 1 ] || { echo "FAIL[checks] triangle limit not enforced"; fail=1; }
blender -b --python-exit-code 1 -P "$root/pose_sweep.py" -- "$tmp/fixture.glb" "$tmp/sweep" --samples 3 --size 256 >"$tmp/sweep.log" 2>&1 || { echo "FAIL[checks] pose_sweep"; tail -5 "$tmp/sweep.log"; fail=1; }
python3 - "$tmp/sweep/report.json" <<'PY' || fail=1
import json, sys
r = json.load(open(sys.argv[1]))
assert r["verdict"] == "pass" and len(r["frames"]) == 3, r
assert r["extreme_frame"] == 24 and 24 in r["review"], "the raised arm (frame 24) must be the extreme frame: %s" % r
PY
[ "$(ls "$tmp/sweep"/frame_*.png 2>/dev/null | wc -l | tr -d ' ')" = 3 ] || { echo "FAIL[checks] expected 3 renders"; fail=1; }
[ $fail -eq 0 ] && echo "PASS[checks] glb_inspect + pose_sweep self-test" || echo "FIX[checks] Read the FAIL lines above; run: bash checks/tests/test_checks.sh"
exit $fail

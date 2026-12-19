#!/usr/bin/env bash
# Master gate for character-forge. Fail-closed: any sub-check that fails or crashes fails the gate.
# Usage: bash gates/verify_character_forge.sh [--skip-cargo]
# Each failure prints FAIL[name] and one FIX[name] line.
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root" || exit 2
rc=0
fail() { echo "FAIL[$1] $2"; echo "FIX[$1] $3"; rc=1; }
pass() { echo "PASS[$1] $2"; }

files() { git ls-files --cached --others --exclude-standard 2>/dev/null || find . -type f -not -path './.git/*' | sed 's|^\./||'; }

# 1. secrets: common key shapes
hits=$(files | grep -v '^gates/' | xargs grep -lE '(sk-[A-Za-z0-9_-]{20,}|AIza[0-9A-Za-z_-]{30,}|ghp_[A-Za-z0-9]{30,}|tsk_[A-Za-z0-9_-]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY-----)' 2>/dev/null)
[ -z "$hits" ] && pass secrets "no key-shaped strings" || fail secrets "key-shaped string in: $hits" "Remove the key and read it from an environment variable."

# 2. personal paths and private tools of the original author
# Test data and comments that name generic root folders (not the author's files).
allow='^(critic/ultron-core/tests/dotroots\.rs|critic/ultron-core/tests/settings\.rs|critic/ultron-core/src/pathguard\.rs)$'
hits=$(files | grep -v '^gates/' | grep -vE "$allow" | while IFS= read -r f; do
  grep -aoE '(/Users/[A-Za-z0-9._-]+|/Volumes/D:|\.aside/|icthyeon|C:\\\\Users\\\\)' "$f" 2>/dev/null \
    | grep -qvE '^/Users/(user|you|Shared)$' && echo "$f"
done)
[ -z "$hits" ] && pass personal_paths "no author-specific paths" || fail personal_paths "author path in: $hits" "Replace the path with an environment variable or a relative path."

# 3. media allow-list: pictures, video, and 3D files only in examples/*/media
bad=$(files | grep -iE '\.(png|jpe?g|webp|gif|mp4|webm|mov|glb|gltf|blend|fbx|obj|wav|mp3)$' | grep -vE '^examples/[^/]+/media/')
[ -z "$bad" ] && pass media "media only in examples/*/media" || fail media "media outside examples: $bad" "Move example media to examples/<name>/media or delete it."
ip=$(files | grep -iE 'ultron' | grep -iE '\.(png|jpe?g|webp|gif|mp4|webm|mov|glb|gltf|blend|fbx|obj|wav|mp3)$')
[ -z "$ip" ] && pass ip_assets "no Ultron media" || fail ip_assets "Ultron media present: $ip" "Remove it. Ultron is third-party IP; describe it in text only."

# 4. checks self-test (needs Blender; missing Blender fails)
if command -v blender >/dev/null 2>&1; then
  out=$(bash checks/tests/test_checks.sh 2>&1); c=$?
  [ $c -eq 0 ] && pass checks "$(echo "$out" | tail -1)" || fail checks "$(echo "$out" | grep FAIL | head -3)" "Run: bash checks/tests/test_checks.sh"
else
  fail checks "blender not on PATH" "Install Blender 4.2+ and put the blender command on PATH."
fi

# 5. review board: builds from the example, rejects a broken stage file, keeps the theme switch
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cp -R examples/voidy "$tmp/voidy"
if python3 review/make_board.py "$tmp/voidy/stages.json" >/dev/null && grep -q 'class="theme-sw"' "$tmp/voidy/board.html"; then
  printf '{"character":"x","stages":[{"id":"a","media":["missing.png"]}]}' > "$tmp/bad.json"
  if python3 review/make_board.py "$tmp/bad.json" >/dev/null 2>&1; then
    fail review "a stage with a missing media file was accepted" "make_board.py must exit 1 on missing media."
  else
    pass review "board builds; missing media is rejected"
  fi
else
  fail review "board did not build from examples/voidy" "Run: python3 review/make_board.py examples/voidy/stages.json"
fi
if grep -nE 'border-left[^;]*(solid|[3-9]px)' review/board.template.html >/dev/null; then
  fail no_vertical_stripe "left color stripe in the board" "Use a dot, a label, or a background tint instead."
else
  pass no_vertical_stripe "no left stripe"
fi

# 6. critic server tests
if [ "${1:-}" = "--skip-cargo" ]; then
  echo "SKIP[critic] --skip-cargo given; the critic was not tested in this run"
elif command -v cargo >/dev/null 2>&1; then
  # cargo cannot build under a path that contains ':'. Build through a link without one.
  build="$root"
  case "$root" in *:*) build="$tmp/repo"; ln -s "$root" "$build";; esac
  out=$(cd "$build/critic/ultron-core" && CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/character-forge-target}" cargo test --release 2>&1); c=$?
  n=$(echo "$out" | grep -E '^test result' | awk '{p+=$4} END {print p+0}')
  [ $c -eq 0 ] && pass critic "$n tests passed" || fail critic "$(echo "$out" | grep -E 'FAILED|panicked|^error' | head -3)" "Run: cd critic/ultron-core && cargo test --release"
else
  fail critic "cargo not on PATH" "Install Rust (rustup) or run with --skip-cargo to test the rest."
fi

[ $rc -eq 0 ] && echo "VERIFY PASS" || echo "VERIFY FAIL"
exit $rc

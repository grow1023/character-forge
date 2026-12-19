#!/bin/bash
# Test for critic-claude.sh. Never starts a real model: uses stub programs.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
ADAPTER="$HERE/critic-claude.sh"
BASE="$HOME/.ultron-d/.tmp"
[ -d "$BASE" ] || { echo "missing $BASE" >&2; exit 2; }
T="$(mktemp -d "$BASE/critic-claude-test.XXXXXX")" || exit 2
trap 'rm -rf "$T"' EXIT
RAN=0; FAILED=0
OBJ='{"score":77,"score_parts":{"prd_alignment":70,"robustness":80,"completeness":81},"findings":[{"severity":"MAJOR","technique":"DevilsAdvocate","flaw_pattern":"MissingCheck","critique":"c","proposal":"p"}]}'

stub() { # name, body
  printf '#!/bin/bash\ncat >/dev/null\nprintf "%%s\\n" "$@" > "%s/args-%s"\nprintf "USER=%%s\\nLOGNAME=%%s\\n" "${USER:-}" "${LOGNAME:-}" > "%s/env-%s"\n%s\n' "$T" "$1" "$T" "$1" "$2" > "$T/$1"; chmod +x "$T/$1"
}
check() { # name, stub, want_exit(0|nz), want_stdout(obj|empty)
  RAN=$((RAN+1))
  local out rc
  out="$(echo "request" | ULTRON_CLAUDE_BIN="$T/$2" "$ADAPTER" 2>"$T/err")"; rc=$?
  local ok=1
  if [ "$3" = 0 ]; then [ "$rc" -eq 0 ] || ok=0; else [ "$rc" -ne 0 ] || ok=0; fi
  if [ "$4" = obj ]; then
    [ "$out" = "$(printf '%s' "$OBJ" | python3 -I -c 'import sys,json;print(json.dumps(json.load(sys.stdin),separators=(",",":")))')" ] || ok=0
  else [ -z "$out" ] || ok=0; fi
  if [ "$ok" -eq 1 ]; then echo "PASS $1"; else echo "FAIL $1 (rc=$rc out=$out err=$(cat "$T/err"))"; FAILED=$((FAILED+1)); fi
}
ENV_OK() { python3 -I -c 'import json,sys;print(json.dumps({"type":"result","subtype":"success","is_error":False,"result":sys.argv[1]}))' "$1"; }

stub good "cat <<'EOF'
$(ENV_OK "$OBJ")
EOF"
stub wrapped "cat <<'EOF'
$(ENV_OK "Here is my review:
$OBJ
Hope this helps.")
EOF"
stub exit1 "echo boom >&2; exit 1"
stub nonjson "cat <<'EOF'
$(ENV_OK "I could not produce JSON, sorry.")
EOF"
stub plain "echo 'not json at all'"
stub iserr "cat <<'EOF'
{\"type\":\"result\",\"is_error\":true,\"result\":\"API error\"}
EOF"

check "good_output" good 0 obj
check "text_around_json" wrapped 0 obj
check "cli_exit_1" exit1 nz empty
check "result_not_json" nonjson nz empty
check "cli_output_not_json" plain nz empty
check "cli_is_error" iserr nz empty

# options case: every required option must reach the CLI
RAN=$((RAN+1))
echo request | ULTRON_CLAUDE_BIN="$T/good" "$ADAPTER" >/dev/null 2>&1
if python3 -I - "$T/args-good" <<'PY'
import sys
a = open(sys.argv[1]).read().split("\n")[:-1]
miss = [o for o in ("-p", "--safe-mode", "--strict-mcp-config", "--no-session-persistence") if o not in a]
if "--tools" not in a or a[a.index("--tools") + 1] != "": miss.append("--tools ''")
if "--model" not in a or not a[a.index("--model") + 1]: miss.append("--model value")
if miss: print("missing:", miss); sys.exit(1)
PY
then echo "PASS required_options"; else echo "FAIL required_options"; FAILED=$((FAILED+1)); fi

# env case: the core gives only PATH and HOME; the stub must still see USER and LOGNAME
RAN=$((RAN+1))
rm -f "$T/env-good"
echo request | env -i PATH="$PATH" HOME="$HOME" ULTRON_CLAUDE_BIN="$T/good" "$ADAPTER" >/dev/null 2>&1
u="$(sed -n 's/^USER=//p' "$T/env-good" 2>/dev/null)"; l="$(sed -n 's/^LOGNAME=//p' "$T/env-good" 2>/dev/null)"
if [ -n "$u" ] && [ -n "$l" ]; then echo "PASS user_logname_filled"; else echo "FAIL user_logname_filled (USER='$u' LOGNAME='$l')"; FAILED=$((FAILED+1)); fi

echo "cases run: $RAN, failed: $FAILED"
[ "$RAN" -gt 0 ] || exit 1
[ "$FAILED" -eq 0 ] || exit 1
exit 0

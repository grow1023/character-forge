#!/bin/bash
# ULTRON critic adapter for the Claude Code CLI (bash 3.2).
# stdin: request text. stdout: one JSON object only. On failure: empty stdout,
# one reason line on stderr, non-zero exit. No time limit here: the core has it.
set -u

fail() { echo "critic-claude: $1" >&2; exit "${2:-1}"; }

BIN="${ULTRON_CLAUDE_BIN:-$(command -v claude || echo claude)}"
MODEL="${ULTRON_CRITIC_MODEL:-sonnet}"
# The CLI cannot authenticate without USER and LOGNAME (the core sets neither).
if [ -z "${USER:-}" ]; then
  USER="$(id -un)" || fail "id_failed" 6
  [ -n "$USER" ] || fail "id_empty" 6
fi
if [ -z "${LOGNAME:-}" ]; then
  LOGNAME="$(id -un)" || fail "id_failed" 6
  [ -n "$LOGNAME" ] || fail "id_empty" 6
fi
export USER LOGNAME
[ -x "$BIN" ] || fail "cli_not_executable: $BIN" 3

REQ="$(cat)"
[ -n "$REQ" ] || fail "empty_request" 2

# Options from 'claude --help': -p/--print, --output-format json, --model,
# --safe-mode (no user hooks, CLAUDE.md, skills, plugins), --tools "" (no built-in tools), --strict-mcp-config + empty --mcp-config
# (no MCP server), --no-session-persistence, --disable-slash-commands.
RAW="$(printf '%s' "$REQ" | "$BIN" -p --output-format json --model "$MODEL" \
  --tools "" --strict-mcp-config --mcp-config '{"mcpServers":{}}' \
  --no-session-persistence --disable-slash-commands --safe-mode 2>/dev/null)"
RC=$?
[ "$RC" -eq 0 ] || fail "cli_exit_$RC" 4
[ -n "$RAW" ] || fail "cli_empty_output" 4

PYCODE='
import sys, json
raw = sys.stdin.read()
def text_of(doc):
    # print-mode JSON: {"type":"result","is_error":false,"result":"<text>"}
    if isinstance(doc, list):
        for item in reversed(doc):
            if isinstance(item, dict) and item.get("type") == "result":
                return text_of(item)
        return None
    if not isinstance(doc, dict):
        return None
    if doc.get("is_error") is True:
        return None
    if isinstance(doc.get("result"), str):
        return doc["result"]
    if "score" in doc and "findings" in doc:
        return json.dumps(doc)  # CLI printed the reply object itself
    return None
try:
    doc = json.loads(raw)
except Exception:
    sys.stderr.write("cli_output_not_json\n"); sys.exit(10)
text = text_of(doc)
if text is None:
    sys.stderr.write("cli_error_or_unknown_shape\n"); sys.exit(11)
dec = json.JSONDecoder()
i = 0
while True:
    j = text.find("{", i)
    if j < 0:
        sys.stderr.write("no_json_object_in_result\n"); sys.exit(12)
    try:
        obj, end = dec.raw_decode(text, j)
    except Exception:
        i = j + 1
        continue
    if isinstance(obj, dict) and "findings" in obj and "score" in obj:
        sys.stdout.write(json.dumps(obj, ensure_ascii=False, separators=(",", ":")) + "\n")
        sys.exit(0)
    i = j + 1
'
OUT="$(printf '%s' "$RAW" | python3 -I -c "$PYCODE")"
PRC=$?
[ "$PRC" -eq 0 ] || fail "adapter_parse_failed_$PRC" 5
printf '%s\n' "$OUT"

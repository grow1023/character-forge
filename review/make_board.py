#!/usr/bin/env python3
"""Build the human review board for one character run.

Usage:
  python3 review/make_board.py RUN_DIR/stages.json

Reads stages.json (format: examples/voidy/stages.json) and writes RUN_DIR/board.html.
Media paths in stages.json are relative to RUN_DIR, so the page works when opened
straight from disk (file://). Standard library only.

The reviewer opens board.html, marks each stage 승인 / 반려 / 보류 with a note, and
presses "결정 내보내기". That writes decisions.json. The agent reads decisions.json
and continues: an approved stage unlocks the next one, a rejected stage is redone
with the note as the instruction.
"""
import html
import json
import pathlib
import sys

TEMPLATE = pathlib.Path(__file__).with_name("board.template.html")
VIDEO = {".mp4", ".webm", ".mov"}


def fail(msg, fix):
    print(f"FAIL[make_board] {msg}")
    print(f"FIX[make_board] {fix}")
    sys.exit(1)


def load(path):
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as e:
        fail(f"cannot read {path}: {e}", "Check the path and that the file is valid JSON.")
    stages = data.get("stages")
    if not data.get("character") or not isinstance(stages, list) or not stages:
        fail("stages.json needs 'character' and a non-empty 'stages' list",
             "Copy examples/voidy/stages.json and edit it.")
    ids = [s.get("id") for s in stages]
    if len(set(ids)) != len(ids) or None in ids:
        fail("every stage needs a unique 'id'", "Give each stage its own id, e.g. concept, mesh, rig.")
    for s in stages:
        for m in s.get("media", []):
            if not (path.parent / m).is_file():
                fail(f"stage {s['id']}: media file not found: {m}",
                     "Media paths are relative to the folder of stages.json.")
    return data


def media_html(m):
    src = html.escape(m, quote=True)
    if pathlib.Path(m).suffix.lower() in VIDEO:
        return f'<video src="{src}" controls muted loop playsinline preload="metadata"></video>'
    return f'<img src="{src}" alt="" loading="lazy">'


def check_html(c):
    ok = bool(c.get("pass"))
    mark = "통과" if ok else "실패"
    return (f'<li class="{"ok" if ok else "bad"}"><b>{mark}</b> {html.escape(c.get("name", ""))}'
            f'<span>{html.escape(c.get("detail", ""))}</span></li>')


def stage_html(s, n):
    sid = html.escape(s["id"], quote=True)
    checks = "".join(check_html(c) for c in s.get("checks", [])) or "<li>자동 검사 없음</li>"
    critic = s.get("critic")
    critic_html = ""
    if critic:
        critic_html = (f'<p class="critic"><b>비평 모델</b> {html.escape(str(critic.get("verdict", "")))}'
                       f' · {html.escape(str(critic.get("summary", "")))}</p>')
    radios = "".join(
        f'<label><input type="radio" name="d-{sid}" value="{v}"> {t}</label>'
        for v, t in (("approve", "승인"), ("reject", "반려"), ("hold", "보류")))
    return f'''<section class="stage" data-id="{sid}">
  <header><span class="n">{n}</span><h2>{html.escape(s.get("title", s["id"]))}</h2>
  <span class="tool">{html.escape(s.get("tool", ""))}</span></header>
  <p class="ask">{html.escape(s.get("ask", ""))}</p>
  <div class="media">{"".join(media_html(m) for m in s.get("media", []))}</div>
  <ul class="checks">{checks}</ul>{critic_html}
  <fieldset><legend>결정</legend>{radios}</fieldset>
  <label class="note-l" for="n-{sid}">메모 (반려라면 무엇을 고칠지 적어 주십시오)</label>
  <textarea id="n-{sid}" rows="3"></textarea>
</section>'''


def main(argv):
    if len(argv) != 2:
        print(__doc__.strip())
        return 2
    path = pathlib.Path(argv[1]).resolve()
    data = load(path)
    body = "\n".join(stage_html(s, i + 1) for i, s in enumerate(data["stages"]))
    meta = {"character": data["character"], "run": data.get("run", ""),
            "stages": [s["id"] for s in data["stages"]]}
    page = (TEMPLATE.read_text(encoding="utf-8")
            .replace("<!--TITLE-->", html.escape(data["character"]))
            .replace("<!--STAGES-->", body)
            .replace("/*META*/null", json.dumps(meta, ensure_ascii=False).replace("</", "<\\/")))
    out = path.parent / "board.html"
    out.write_text(page, encoding="utf-8")
    print(f"PASS[make_board] {len(data['stages'])} stages -> {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

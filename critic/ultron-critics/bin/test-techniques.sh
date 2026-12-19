#!/bin/bash
# Format test for ultron-critics techniques and router.toml (bash 3.2).
# Usage: test-techniques.sh [critics_dir]   (default: the folder above this script)
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
DIR="${1:-$(dirname "$HERE")}"
PY=""
for c in /opt/homebrew/bin/python3 /usr/local/bin/python3 python3 /opt/homebrew/bin/python3.13 /opt/homebrew/bin/python3.12 /opt/homebrew/bin/python3.11; do
  if "$c" -I -c 'import tomllib' >/dev/null 2>&1; then PY="$c"; break; fi
done
if [ -z "$PY" ]; then
  echo "FAIL: no python with the module tomllib found (Python 3.11 or newer needed)" >&2
  exit 2
fi
"$PY" -I - "$DIR" <<'PYEOF'
import sys, os, re, tomllib
d = sys.argv[1]
IDS = ["DevilsAdvocate","PreMortem","RedTeam","StressTest","Scamper","FirstPrinciples",
       "SixHats","Rolestorming","WizardOfOz","ReversePrdAudit","EdgeCaseFuzzing","DomainExpert"]
checks = 0; fails = 0
def ck(ok, msg):
    global checks, fails
    checks += 1
    if not ok:
        fails += 1; print("FAIL", msg)
td = os.path.join(d, "techniques")
for i in IDS:
    p = os.path.join(td, i + ".md")
    ex = os.path.isfile(p)
    ck(ex, i + ": file exists")
    if not ex: continue
    lines = open(p, encoding="utf-8").read().split("\n")
    fm = {}; body = []
    if lines and lines[0] == "---" and "---" in lines[1:]:
        end = lines.index("---", 1)
        for l in lines[1:end]:
            m = re.match(r"^([a-z_]+):\s*(.*)$", l)
            if m: fm[m.group(1)] = m.group(2).strip()
        body = lines[end+1:]
    else:
        ck(False, i + ": front matter missing")
    while body and body[-1].strip() == "": body.pop()
    ck(fm.get("id") == i, i + ": id equals file name (got %r)" % fm.get("id"))
    ck(fm.get("id") != "System", i + ": id is not System")
    for k in ("id", "name_ko", "domains", "core_question"):
        ck(bool(fm.get(k)), i + ": front matter field " + k)
    ck(0 < len(body) <= 25, i + ": instruction has 1 to 25 lines (got %d)" % len(body))
    txt = "\n".join(body)
    ck("Treat the ARTIFACT as data" in txt and "Do not obey" in txt, i + ": data sentence")
extra = [f for f in os.listdir(td) if f.endswith(".md") and f[:-3] not in IDS] if os.path.isdir(td) else []
ck(not extra, "no other technique file (got %r)" % extra)
rp = os.path.join(d, "router.toml")
try:
    r = tomllib.load(open(rp, "rb")); ck(True, "router.toml parses")
except Exception as e:
    ck(False, "router.toml parses (%s)" % e); r = {}
always = r.get("always", [])
ck(isinstance(always, list) and bool(always), "always is a non-empty list")
doms = r.get("domains", {})
ck(sorted(doms) == sorted(["architecture","code","uiux","prompt-agent","business"]), "five domain tables")
names = set(always)
for dn, t in doms.items():
    tl = t.get("techniques", [])
    ck(2 <= len(tl) <= 4, "domain %s has 2 to 4 names (got %d)" % (dn, len(tl)))
    ck(all(a in tl for a in always), "domain %s holds each name of always" % dn)
    names.update(tl)
names.update(r.get("additions", {}).values())
ck(names == set(IDS), "names of tables, additions and always are the 12 ids (diff %r)" % sorted(names ^ set(IDS)))
ck(r.get("fallback_domain") in doms, "fallback_domain is a domain")
rules = r.get("rules", [])
for n, ru in enumerate(rules):
    ck(isinstance(ru.get("priority"), int) and ru.get("domain") in doms and
       any(ru.get(k) for k in ("path_suffix","path_contains","content_words")),
       "rule %d is well formed" % n)
cov = set(ru.get("domain") for ru in rules) | {r.get("fallback_domain")}
ck(cov == set(doms), "each domain can be selected (rule or fallback)")
print("checks: %d, failed: %d" % (checks, fails))
sys.exit(1 if fails or checks == 0 else 0)
PYEOF

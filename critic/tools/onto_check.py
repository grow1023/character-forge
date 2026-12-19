#!/usr/bin/env python3
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
try:
    sys.stdout.reconfigure(encoding="utf-8")
except AttributeError:
    pass
import onto_lib as L
"""onto_check.py: validate an ontology file, or a claims JSONL file.

  onto_check.py FILE.json            structure check. Exit 0 pass, 1 fail, 2 usage.
  onto_check.py claims FILE.jsonl    expert-claim schema check (seed schema).
A graph with only classes and relations must fail.
"""
import json
import re

USAGE = """usage:
  onto_check.py FILE.json            check an ontology file (exit 0 pass, 1 fail)
  onto_check.py claims FILE.jsonl    check the claim schema
  onto_check.py -h | --help          print this text (exit 0)
Wrong arguments print this text on stderr and exit 2."""
SEMVER = re.compile(r"^\d+\.\d+\.\d+$")
CLAIM_KEYS = ("expert", "role", "claim", "quote", "source_title", "url",
              "pub_date", "read_route", "practice_note")
ROUTES = ("oc", "webfetch", "browser", "file", "other")


def problems(o):
    out = []

    def bad(code, msg, fix):
        out.append((code, msg, fix))

    if not SEMVER.match(str(o.get("version", ""))):
        bad("version", "version must look like 1.2.3", "set a semver string in version")
    if not o.get("name"):
        bad("name", "name is missing", "add a name")
    srcs = o.get("sources")
    if not isinstance(srcs, dict) or not srcs:
        bad("sources", "sources registry is empty", "add sources: id -> {kind, ref, quote}")
        srcs = {}
    for sid, s in srcs.items():
        if not isinstance(s, dict) or s.get("kind") not in ("user", "expert", "doc", "data"):
            bad("source_kind", "source %s needs kind user|expert|doc|data" % sid, "fix source %s" % sid)
        elif s["kind"] == "expert" and not (s.get("url") and s.get("quote")):
            bad("expert_source", "expert source %s needs url and quote" % sid,
                "add the url that was read and the quote to %s" % sid)
    for k in L.KINDS:
        for e in L.items(o, k):
            if "accepted_gaps" in e and not isinstance(e["accepted_gaps"], list):
                bad("accepted_gap", "%s: accepted_gaps must be a list" % e.get("id"), "make it a list of records")
            for g in (e["accepted_gaps"] if isinstance(e.get("accepted_gaps"), list) else []):
                why = L.gap_problem(g, srcs, o, e.get("id"))
                if why:
                    bad("accepted_gap", "%s has an invalid accepted gap: %s" % (e.get("id"), why),
                        "fill reason, source (a key of sources), owner and date, or remove the record")
    ids = {}
    for k in L.KINDS:
        v = o.get(k)
        if k in ("constraints", "identifier_rules", "competency_questions") and not (isinstance(v, list) and v):
            code = {"constraints": "no_constraints", "identifier_rules": "no_identifier_rules",
                    "competency_questions": "no_competency_questions"}[k]
            bad(code, "%s is empty: a plain extracted graph is not an ontology" % k,
                "add at least one entry to %s with a source" % k)
        if v is not None and not isinstance(v, list):
            bad("shape", "%s must be a list" % k, "make %s a JSON list" % k)
    for k in L.KINDS:
        for e in L.items(o, k):
            i = e.get("id")
            if not isinstance(i, str) or not i:
                bad("id", "an element in %s has no id" % k, "give every element a string id")
                continue
            if i in ids:
                bad("id_unique", "id %s is used twice" % i, "use a new id for one of them")
            ids[i] = k
            if e.get("status", "active") not in L.STATUSES:
                bad("status", "%s has status %r" % (i, e.get("status")), "use active or deprecated")
            if k in L.CRITERIA and e.get("status") == "deprecated" and not (
                    str(e.get("deprecated_reason") or "").strip() and e.get("deprecated_source") in srcs):
                bad("criterion_deprecated", "deprecated %s has no deprecated_reason or no deprecated_source" % i,
                    "restore it, or deprecate it with onto_surgery.py and give reason and source")
            if e.get("status") == "deprecated" and "replaced_by" not in e:
                bad("replaced_by", "deprecated %s has no replaced_by key" % i,
                    "add replaced_by (an id, or null if nothing replaces it)")
            if k != "identifier_rules" and k in L.NODE_KINDS and not e.get("label"):
                bad("label", "%s has no label" % i, "add a label")
            if e.get("source") not in srcs:
                bad("source", "%s has no valid source" % i, "set source to a key of sources")
    for k in L.KINDS:
        for e in L.items(o, k):
            for r in L.references(e, k):
                if r not in ids:
                    bad("dangling", "%s points to unknown id %s" % (e.get("id"), r),
                        "fix or add %s" % r)
    for c in L.items(o, "constraints"):
        if c.get("kind") not in L.CONSTRAINT_KINDS:
            bad("constraint_kind", "constraint %s kind must be one of %s" % (c.get("id"), ",".join(L.CONSTRAINT_KINDS)), "fix kind")
    for r in L.items(o, "identifier_rules"):
        try:
            re.compile(r.get("pattern", ""))
        except re.error:
            bad("pattern", "identifier rule %s has a bad pattern" % r.get("id"), "fix the regex")
    for kind in L.NODE_KINDS:
        if any(L.is_active(e) for e in L.items(o, kind)):
            ok = any(r.get("applies_to") == kind or
                     (r.get("applies_to") in ids and ids[r["applies_to"]] == "classes" and kind == "instances")
                     for r in L.items(o, "identifier_rules") if L.is_active(r))
            if not ok:
                bad("identifier_coverage", "no identifier rule covers %s" % kind,
                    "add an identifier rule with applies_to %s" % kind)
    for q in L.items(o, "competency_questions"):
        if not str(q.get("question", "")).strip():
            bad("cq_text", "competency question %s has no question text" % q.get("id"), "write the question")
        ch = q.get("check")
        if not isinstance(ch, dict) or ch.get("type") not in L.CHECK_TYPES:
            bad("cq_check", "competency question %s has no runnable check" % q.get("id"),
                "add check with type one of %s" % ",".join(L.CHECK_TYPES))
        else:
            for p in L.CHECK_TYPES[ch["type"]]:
                if p not in ch:
                    bad("cq_check", "check of %s lacks %s" % (q.get("id"), p), "add %s" % p)
            if ch["type"] in ("instance_count_min", "relation_used") and L.bad_min(ch.get("min", 1)):
                bad("vacuous_check", "check of %s has min %r: it must be an integer of 1 or more" % (q.get("id"), ch.get("min")),
                    "set min to the smallest count that the criterion really needs (1 or more)")
            if ch["type"] == "all_have" and L.is_active(q) and not L.instances_of(o, ch.get("class")):
                bad("vacuous_check", "check of %s runs on class %s, which has no live instance, so it cannot fail" % (q.get("id"), ch.get("class")),
                    "add the instances that the check is about, or ask the question about a class with data")
    for c in L.items(o, "constraints"):
        if c.get("kind") == "required_relation" and L.is_active(c) and not L.instances_of(o, c.get("class")):
            bad("vacuous_check", "constraint %s is on class %s, which has no live instance, so it cannot fail" % (c.get("id"), c.get("class")),
                "add the instances that the constraint is about, or put the constraint on a class with data")
    return out


def claims(path):
    out, n = [], 0
    with open(path, encoding="utf-8") as fh:
        for ln, line in enumerate(fh, 1):
            if not line.strip():
                continue
            n += 1
            try:
                row = json.loads(line)
            except ValueError:
                out.append((ln, "not JSON"))
                continue
            for k in CLAIM_KEYS:
                if not str(row.get(k, "")).strip():
                    out.append((ln, "missing %s" % k))
            if not str(row.get("url", "")).startswith(("http://", "https://")):
                out.append((ln, "url is not http(s)"))
            if row.get("read_route") not in ROUTES:
                out.append((ln, "read_route %r unknown" % row.get("read_route")))
    if n == 0:
        out.append((0, "no claims"))
    return n, out


def main(argv):
    if any(a in ("-h", "--help") for a in argv[1:]):
        print(USAGE)
        return 0
    if len(argv) == 3 and argv[1] == "claims":
        n, bad = claims(argv[2])
        for ln, why in bad:
            print("FAIL[onto_check]: claims line %d: %s" % (ln, why))
            print("FIX[onto_check]: complete the claim with a quote and a url that was read")
        if not bad:
            print("PASS onto_check claims: %d claims" % n)
        return 1 if bad else 0
    if len(argv) != 2 or argv[1] == "claims" or argv[1].startswith("-"):
        print(USAGE, file=sys.stderr)
        return 2
    try:
        o = L.load(argv[1])
    except L.OntoError as exc:
        print("FAIL[onto_check]: unreadable: %s" % exc)
        print("FIX[onto_check]: pass a valid JSON ontology file")
        return 1
    ps = problems(o)
    for code, msg, fix in ps:
        print("FAIL[onto_check]: %s: %s" % (code, msg))
        print("FIX[onto_check]: %s" % fix)
    if not ps:
        print("PASS onto_check: %s v%s" % (o.get("name"), o.get("version")))
    return 1 if ps else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

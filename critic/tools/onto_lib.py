"""Shared helpers for the ontology harness. Python standard library only."""
import copy
import datetime
import hashlib
import json
import os
import re
import subprocess
import unicodedata

KINDS = ("classes", "relations", "constraints", "identifier_rules",
         "instances", "competency_questions")
NODE_KINDS = ("classes", "relations", "instances")
STATUSES = ("active", "deprecated")
CONSTRAINT_KINDS = ("required_relation", "max_count", "domain_range")
CHECK_TYPES = {
    "instance_count_min": ("class", "min"),
    "relation_used": ("relation",),
    "all_have": ("class", "relation"),
    "reachable": ("from", "rel", "to"),
}
COUNT_KEYS = ("elements_without_source", "duplicate_nodes", "alias_collisions",
              "constraint_violations", "concept_instance_confusion",
              "classes_without_relation", "failed_competency_checks",
              "deprecated_term_uses")


GAP_FIELDS = ("reason", "source", "owner", "date")
CRITERIA = ("constraints", "competency_questions")
GAP_CATEGORIES = ("constraint_violations", "failed_competency_checks",
                  "concept_instance_confusion")


class OntoError(Exception):
    pass


def load(path):
    try:
        with open(path, encoding="utf-8") as fh:
            data = json.load(fh)
    except (OSError, ValueError) as exc:
        raise OntoError("cannot read ontology %s: %s" % (path, exc))
    if not isinstance(data, dict):
        raise OntoError("ontology root must be a JSON object")
    return data


def dump(data, path):
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(data, fh, ensure_ascii=False, indent=2)
        fh.write("\n")


def norm(text):
    """Fold case and width, drop spaces and common separators."""
    text = unicodedata.normalize("NFKC", str(text)).casefold()
    return re.sub(r"[\s_\-.·/]+", "", text)


def items(o, kind):
    v = o.get(kind, [])
    return [e for e in v if isinstance(e, dict)] if isinstance(v, list) else []


def is_active(e):
    return e.get("status", "active") == "active"


def index(o):
    """Map element id -> (kind, element) over all kinds."""
    out = {}
    for k in KINDS:
        for e in items(o, k):
            if "id" in e:
                out[e["id"]] = (k, e)
    return out


def descendants(o, cid):
    kids = {cid}
    changed = True
    while changed:
        changed = False
        for c in items(o, "classes"):
            if c.get("parent") in kids and c.get("id") not in kids:
                kids.add(c["id"])
                changed = True
    return kids


def ancestors(o, cid):
    by = {c.get("id"): c for c in items(o, "classes")}
    out, cur, seen = set(), cid, set()
    while cur in by and cur not in seen:
        seen.add(cur)
        cur = by[cur].get("parent")
        if cur:
            out.add(cur)
    return out


def edges(o):
    return [e for e in items(o, "edges")]


def instances_of(o, cid, only_active=True):
    kids = descendants(o, cid)
    return [i for i in items(o, "instances")
            if i.get("class") in kids and (is_active(i) or not only_active)]


def bad_min(v):
    """A check minimum must be an integer of 1 or more; min 0 or a string cannot fail as meant."""
    return isinstance(v, bool) or not isinstance(v, int) or v < 1


def run_check(o, chk):
    """Run one competency check. Return (ok, detail)."""
    if not isinstance(chk, dict) or chk.get("type") not in CHECK_TYPES:
        return False, "unknown check type"
    t = chk["type"]
    for p in CHECK_TYPES[t]:
        if p not in chk:
            return False, "missing parameter %s" % p
    es = edges(o)
    if t in ("instance_count_min", "relation_used") and bad_min(chk.get("min", 1)):
        return False, "min must be an integer of 1 or more"
    if t == "instance_count_min":
        n = len(instances_of(o, chk["class"]))
        return n >= chk["min"], "found %d, need %s" % (n, chk["min"])
    if t == "relation_used":
        n = len([e for e in es if e.get("rel") == chk["relation"]])
        return n >= chk.get("min", 1), "found %d edges" % n
    if t == "all_have":
        miss = [i["id"] for i in instances_of(o, chk["class"])
                if not any(e.get("rel") == chk["relation"] and e.get("from") == i["id"] for e in es)]
        return (not miss), ("missing: %s" % ",".join(miss)) if miss else "all have"
    ok = any(e.get("rel") == chk["rel"] and e.get("from") == chk["from"]
             and e.get("to") == chk["to"] for e in es)
    return ok, "edge present" if ok else "edge absent"


def _check_refs(chk):
    if not isinstance(chk, dict):
        return []
    t = chk.get("type")
    refs = []
    if t in ("instance_count_min", "all_have"):
        refs.append(chk.get("class"))
    if t in ("relation_used", "all_have"):
        refs.append(chk.get("relation"))
    if t == "reachable":
        refs += [chk.get("from"), chk.get("rel"), chk.get("to")]
    return [r for r in refs if r]


def references(e, kind):
    """Ids that element e points to."""
    refs = []
    if kind == "classes" and e.get("parent"):
        refs.append(e["parent"])
    if kind == "relations":
        refs += [x for x in (e.get("domain"), e.get("range")) if x]
    if kind == "instances" and e.get("class"):
        refs.append(e["class"])
    if kind == "constraints":
        refs += [x for x in (e.get("class"), e.get("relation")) if x]
    if kind == "identifier_rules" and e.get("applies_to") not in (None,) + NODE_KINDS:
        refs.append(e["applies_to"])
    if kind == "competency_questions":
        refs += _check_refs(e.get("check"))
    return refs


def constraint_violations(o):
    out = []
    es = edges(o)
    rels = {r.get("id"): r for r in items(o, "relations")}
    cls_of = {i["id"]: i.get("class") for i in items(o, "instances") if "id" in i}
    for c in items(o, "constraints"):
        if not is_active(c):
            continue
        k = c.get("kind")
        if k == "required_relation":
            for i in instances_of(o, c.get("class")):
                if not any(e.get("rel") == c.get("relation") and e.get("from") == i["id"] for e in es):
                    out.append({"constraint": c.get("id"), "element": i["id"],
                                "detail": "no %s edge" % c.get("relation")})
        elif k == "max_count":
            for i in instances_of(o, c.get("class")):
                n = len([e for e in es if e.get("rel") == c.get("relation") and e.get("from") == i["id"]])
                if n > c.get("max", 0):
                    out.append({"constraint": c.get("id"), "element": i["id"],
                                "detail": "%d edges, max %s" % (n, c.get("max"))})
        elif k == "domain_range":
            r = rels.get(c.get("relation"), {})
            dom, rng = r.get("domain"), r.get("range")
            for e in es:
                if e.get("rel") != c.get("relation"):
                    continue
                if dom and cls_of.get(e.get("from")) not in descendants(o, dom):
                    out.append({"constraint": c.get("id"), "element": e.get("from"),
                                "detail": "domain of %s is %s" % (r.get("id"), dom)})
                if rng and cls_of.get(e.get("to")) not in descendants(o, rng):
                    out.append({"constraint": c.get("id"), "element": e.get("to"),
                                "detail": "range of %s is %s" % (r.get("id"), rng)})
    for rule in items(o, "identifier_rules"):
        if not is_active(rule):
            continue
        try:
            rx = re.compile(rule.get("pattern", ""))
        except re.error:
            continue
        target = rule.get("applies_to")
        if target in NODE_KINDS:
            pool = items(o, target)
        else:
            pool = [i for i in items(o, "instances") if i.get("class") == target]
        for e in pool:
            if is_active(e) and not rx.fullmatch(str(e.get("id", ""))):
                out.append({"constraint": rule.get("id"), "element": e.get("id"),
                            "detail": "id does not match %s" % rule.get("pattern")})
    return out


def measure(o):
    """Structure measurement. Content errors (invented or outdated facts) are out of scope."""
    ix = index(o)
    sources = o.get("sources", {}) if isinstance(o.get("sources"), dict) else {}
    nosrc = [e.get("id", "?") for k in KINDS for e in items(o, k)
             if e.get("source") not in sources]
    dup, coll = [], []
    for k in NODE_KINDS:
        groups = {}
        for e in items(o, k):
            if is_active(e):
                groups.setdefault(norm(e.get("label", e.get("id", ""))), []).append(e["id"])
        for key, ids in groups.items():
            if len(ids) > 1:
                dup.append({"kind": k, "label": key, "ids": ids})
        owners = {}
        for e in items(o, k):
            if is_active(e):
                names = {norm(e.get("label", ""))} | {norm(a) for a in e.get("aliases", [])}
                for n in names:
                    owners.setdefault(n, set()).add(e["id"])
        for n, ids in owners.items():
            if len(ids) > 1 and not any(set(g["ids"]) == ids and g["label"] == n for g in dup):
                coll.append({"kind": k, "alias": n, "ids": sorted(ids)})
    viol = constraint_violations(o)
    # Heuristic: label equality between an active instance and an active class,
    # or a "parent" key on an instance or a "class" key on a class. Cannot see meaning.
    class_names = {}
    for c in items(o, "classes"):
        if is_active(c):
            for n in [c.get("label", "")] + list(c.get("aliases", [])):
                class_names[norm(n)] = c["id"]
    conf = []
    for i in items(o, "instances"):
        if is_active(i):
            if norm(i.get("label", "")) in class_names:
                conf.append({"element": i["id"], "why": "label equals class %s" % class_names[norm(i["label"])]})
            elif "parent" in i:
                conf.append({"element": i["id"], "why": "instance has parent key"})
    for c in items(o, "classes"):
        if is_active(c) and "class" in c:
            conf.append({"element": c["id"], "why": "class has class key"})
    linked = set()
    for r in items(o, "relations"):
        if is_active(r):
            linked |= {x for x in (r.get("domain"), r.get("range")) if x}
    orphans = []
    for c in items(o, "classes"):
        if is_active(c):
            fam = {c["id"]} | ancestors(o, c["id"]) | descendants(o, c["id"])
            if not (fam & linked):
                orphans.append(c["id"])
    failed = []
    for q in items(o, "competency_questions"):
        if is_active(q):
            ok, why = run_check(o, q.get("check"))
            if not ok:
                failed.append({"element": q.get("id"), "detail": why})
    gaps = valid_gaps(o, sources)
    accepted = []

    def split(cat, rows, detail_key):
        keep = []
        for r in rows:
            key = (cat, r.get("constraint") if cat == "constraint_violations" else None, r.get("element"))
            if key in gaps:
                accepted.append({"category": cat, "element": r.get("element"), "ref": key[1],
                                 "problem": r.get(detail_key), "gap": gaps[key]})
            else:
                keep.append(r)
        return keep

    viol = split("constraint_violations", viol, "detail")
    conf = split("concept_instance_confusion", conf, "why")
    failed = split("failed_competency_checks", failed, "detail")
    dep = {i for i, (k, e) in ix.items() if not is_active(e)}
    uses = []
    for k in KINDS:
        for e in items(o, k):
            if is_active(e):
                for r in references(e, k):
                    if r in dep:
                        uses.append({"element": e.get("id"), "uses": r})
    for e in edges(o):
        for r in (e.get("rel"), e.get("from"), e.get("to")):
            holder = ix.get(e.get("from"), (None, {}))[1]
            if r in dep and is_active(holder):
                uses.append({"element": "edge:%s>%s>%s" % (e.get("from"), e.get("rel"), e.get("to")), "uses": r})
    counts = {
        "elements_without_source": len(nosrc),
        "duplicate_nodes": sum(len(g["ids"]) - 1 for g in dup),
        "alias_collisions": len(coll),
        "constraint_violations": len(viol),
        "concept_instance_confusion": len(conf),
        "classes_without_relation": len(orphans),
        "failed_competency_checks": len(failed),
        "deprecated_term_uses": len(uses),
    }
    return {
        "version": o.get("version"),
        "scope": {
            "measures": "structure only",
            "not_measured": ["facts the AI invented", "facts that are outdated"],
            "accepted_gaps": "violations that a person accepted with a reason, a source, an owner and a date; they stay visible here and are not in total",
            "confusion_heuristic": "label equality between instance and class, or a parent/class key on the wrong kind; it cannot see meaning",
        },
        "counts": counts,
        "total": sum(counts.values()),
        "accepted_gaps": len(accepted),
        "live": {k: len([e for e in items(o, k) if is_active(e)]) for k in CRITERIA},
        "details": {
            "elements_without_source": nosrc, "duplicate_nodes": dup,
            "alias_collisions": coll, "constraint_violations": viol,
            "concept_instance_confusion": conf, "classes_without_relation": orphans,
            "failed_competency_checks": failed, "deprecated_term_uses": uses,
            "accepted_gaps": accepted,
            "deprecated_criteria": [{"id": e.get("id"), "kind": k, "reason": e.get("deprecated_reason"),
                                     "source": e.get("deprecated_source")}
                                    for k in CRITERIA for e in items(o, k) if not is_active(e)],
        },
    }


def criterion_of(o, g, eid):
    """The constraint or competency question that an accepted gap waives, or None."""
    if not isinstance(o, dict) or not isinstance(g, dict):
        return None
    if g.get("category") == "constraint_violations":
        return next((c for c in items(o, "constraints") if c.get("id") == g.get("ref")), None)
    if g.get("category") == "failed_competency_checks":
        return next((q for q in items(o, "competency_questions") if q.get("id") == eid), None)
    return None


def source_kind(sources, sid):
    s = sources.get(sid) if isinstance(sources, dict) else None
    return s.get("kind") if isinstance(s, dict) else None


def expert_source_problem(sources, criterion, sid):
    """A criterion taken from an expert source may not be waived or dropped on a user source."""
    if criterion and source_kind(sources, criterion.get("source")) == "expert" and source_kind(sources, sid) == "user":
        return "expert criterion %s needs a non-user source" % criterion.get("id")
    return None


def gap_problem(g, sources, o=None, eid=None):
    """Why an accepted-gap record is not valid, or None when it is valid."""
    if not isinstance(g, dict):
        return "the record is not an object"
    for f in GAP_FIELDS:
        if not str(g.get(f) or "").strip():
            return "%s is empty" % f
    if g["source"] not in sources:
        return "source %s is not a key of sources" % g["source"]
    try:
        datetime.date.fromisoformat(str(g["date"]))
        if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", str(g["date"])):
            raise ValueError
    except ValueError:
        return "date must look like 2026-11-28"
    if g.get("category") not in GAP_CATEGORIES:
        return "category must be one of %s" % ",".join(GAP_CATEGORIES)
    return expert_source_problem(sources, criterion_of(o, g, eid), g["source"])


def valid_gaps(o, sources):
    """Map (category, ref, element id) -> record, for valid accepted gaps only."""
    out = {}
    for k in KINDS:
        for e in items(o, k):
            gs = e.get("accepted_gaps")
            for g in (gs if isinstance(gs, list) else []):
                if gap_problem(g, sources, o, e.get("id")) is None:
                    out[(g["category"], g.get("ref"), e.get("id"))] = g
    return out


def deep(o):
    return copy.deepcopy(o)


# Source text helpers, shared by onto_quotes.py and onto_content.py.
DEFAULT_FETCH = ["npx", "--yes", "@only-cli/oc@0.5.8", "raw"]
# quote marks (straight, curly, guillemets, backtick), dashes (U+2010..2015, U+2212), ellipsis, soft hyphen
QUOTES = "'" + chr(34) + chr(0x60) + "".join(chr(c) for c in (0x2018, 0x2019, 0x201A, 0x201B, 0x201C, 0x201D, 0x201E, 0x201F, 0xAB, 0xBB, 0x2039, 0x203A))
DASHES = "-" + "".join(chr(c) for c in list(range(0x2010, 0x2016)) + [0x2212])
ELLIPSIS = chr(0x2026)
SOFT = chr(0xAD)


def page_name(url):
    return hashlib.sha256(url.encode("utf-8")).hexdigest()[:24] + ".txt"


def normalize(text):
    """Fold case, quotes, whitespace, and hyphens. Both sides use the same function."""
    t = unicodedata.normalize("NFKC", str(text)).casefold()
    t = re.sub(r"\]\([^)\s]*\)", "", t)  # markdown link target
    t = re.sub(r"[\[\]*_#>|]", " ", t)  # markdown marks
    t = t.replace(SOFT, "")
    t = re.sub("[%s]" % re.escape(QUOTES), "", t)
    # ponytail: all hyphens and dashes are dropped, so "well-<newline>known" equals "well-known";
    # it can also equal "wellknown". Tighten only if a false pass is seen.
    t = re.sub("[%s]" % re.escape(DASHES), "", t)
    return re.sub(r"\s+", "", t)


MIN_QUOTE = 15  # normalized characters; "competency questions" (19) is the shortest fixture quote


def quote_problem(quote):
    """Why a quote cannot count as found on any page, or None."""
    if ELLIPSIS in str(quote) or "..." in str(quote):
        return "the quote has an ellipsis; quote one contiguous passage"
    if len(normalize(quote)) < MIN_QUOTE:
        return "the quote is shorter than %d characters" % MIN_QUOTE
    return None


def quote_in(quote, page):
    """True only when the whole quote, without an ellipsis splice, is on the page."""
    return quote_problem(quote) is None and normalize(quote) in normalize(page)


def fetch(url, cmd, timeout):
    """Return (text, None) or (None, reason). Never raises."""
    try:
        r = subprocess.run(cmd + [url], capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return None, "fetch timed out after %ss" % timeout
    except OSError as exc:
        return None, "cannot run the fetch command: %s" % exc
    text = r.stdout.decode("utf-8", "replace")
    if r.returncode != 0 or not text.strip():
        why = (r.stdout + r.stderr).decode("utf-8", "replace").strip().splitlines()
        return None, "fetch failed (exit %s): %s" % (r.returncode, why[0][:120] if why else "no output")
    return text, None


def get_pages(urls, pages, cache, cmd, timeout):
    out = {}
    for u in urls:
        name = page_name(u)
        src = next((os.path.join(d, name) for d in (pages, cache) if d and os.path.isfile(os.path.join(d, name))), None)
        if src:
            with open(src, encoding="utf-8", errors="replace") as fh:
                out[u] = (fh.read(), None)
        elif pages:
            out[u] = (None, "no saved page in %s (offline mode)" % pages)
        else:
            text, why = fetch(u, cmd, timeout)
            if text is not None and cache:
                os.makedirs(cache, exist_ok=True)
                with open(os.path.join(cache, name), "w", encoding="utf-8") as fh:
                    fh.write(text)
            out[u] = (text, why)
    return out

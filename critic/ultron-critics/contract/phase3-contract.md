# Phase 3 contract (categories, promotion, global ontology, JSON-LD)

Owner of this file: the orchestrator. Implementers read it. Change it only through the orchestrator.

Source: docs/PHASE3-DESIGN.md (proposals 1 to 6) and docs/PRD.md section 9, row 3. The owner asked for the build on 2026-12-14. The owner did not answer the four open decisions of the design file. Proposals 1 to 3 are built as defaults that the operator can change (section 2). Proposal 4 is built as the only behaviour (section 6). These are builder defaults until the owner confirms them.

Words: a category is one entry of the taxonomy file. A promoted category is a category whose newest promotion row has the status promoted.

## 1. Taxonomy file (data in ultron-critics/taxonomy/cwe-699.json)

- The orchestrator made this file from the saved pages measure/names-20261209/source/cwe-699.html and cwe-termsofuse.html. Do not edit it. Do not write a name or a summary from memory.
- Fields: taxonomy ("cwe-699"), version, source, terms, fetched, copyright, license, categories. Each category has id, name and summary. There are 41 entries: 40 CWE categories in page order, then {"id": "other", "name": "Other", "summary": ""}.
- The id of a CWE category is its CWE number as text, for example "1228". The key of a category in the store is this id, never the name.
- The core finds the file the same way as it finds the technique files and router.toml (ULTRON_CRITICS_DIR, or the built-in copy).
- A file that breaks a rule gives config_invalid: 41 entries, unique ids, the last id is "other", each other entry has a name and a summary that are not empty, copyright and license are not empty.
- Text rules (review finding 3). The taxonomy value matches ^[a-z0-9-]{1,32}$. The id of a category is 1 to 6 digits, or "other". A name has 80 characters at most. A summary has 1200 characters at most. The version has 40 characters at most. The values taxonomy and version and each id, name and summary hold only the characters U+0020 to U+007E (printable ASCII), because these values go into a request (second review, finding 1: U+2028 passed a check for control characters). The fields copyright and license hold no control character. A file that breaks one of these rules gives config_invalid.

## 2. Operator file promotion.toml (optional, in ULTRON_HOME)

    version = 1
    category_domains = ["architecture", "code", "prompt-agent"]
    min_projects = 2
    require_not_recurring = true

- The core reads it with the same care as the other operator files (Phase 2 contract, section 3). An unknown key, a wrong type or a wrong value gives config_invalid.
- With no file, the values above apply.
- category_domains: each value is a domain name of the router. An empty list turns categories off: no category is requested, checked or stored, no episode gets a taxonomy, and ultron_promote lists nothing.
- min_projects: an integer from 2 to 100.
- ultron_status shows a key promotion with: taxonomy, version, category_domains, min_projects, require_not_recurring, promoted (the number of promoted categories).

## 3. Category in the request and in the reply

- An episode gets a taxonomy at its first call when its domain is in category_domains. The rules of the episode (Phase 2 contract, section 4b) then also hold: the taxonomy id, its version, the list itself (the id and the name of each of the 41 entries), and the promoted categories of that moment (section 6). Each later call of the episode uses the stored values: it builds the CATEGORIES part and checks the reply from the stored list, and it does not read the taxonomy file for them.
- A change of the taxonomy file, of promotion.toml (also category_domains = []) or of the promotion rows does not change an open episode and does not stop it (review findings 1 and 4).
- When the core reads the stored rules of an episode, it checks the stored list and the stored promoted categories with the text rules of section 1. Stored rules that break a rule stop the call with the error for stored rules that cannot be read, and nothing is written (second review, finding 2).
- An episode with no taxonomy (another domain, categories off, or an episode of an older store) keeps the Phase 2 request and reply rules. A category field in its replies is ignored and is not stored.
- For an episode with a taxonomy the request has a new part "## CATEGORIES" after KNOWN FLAW PATTERNS and before ARTIFACT. It holds one line "<id>: <name>" for each of the 41 entries. The example object of the OUTPUT part shows the field "category" inside the finding. The OUTPUT part says that the value is the id only (the text before the colon, for example "1215"), not the name, and that "other" is only for a defect that no entry fits.
- Reply check for an episode with a taxonomy: each finding has category, a text that is equal to one id of the stored list, or equal to one whole line "<id>: <name>" of the stored list (the real critic gave this form in the check of 2026-12-14). The core stores the id. A missing value and each other value give critic_malformed.
- A finding that the core makes (technique System) has no category.
- Request size (Phase 2 contract, section 6): the parts CATEGORIES and RECURRING CATEGORIES are never shortened. Lines of KNOWN FLAW PATTERNS are removed as before. If the request is still too large, the call is refused with request_too_large.
- The tool result of ultron_critique gives "category" (the id, or null) for each finding.

## 4. Store

- No column is added to an existing table. Two new tables. Both are append-only and get the same two guard triggers as the other tables. Both are in the TABLES list.

    finding_categories (
        finding_id INTEGER PRIMARY KEY REFERENCES findings(id),
        taxonomy TEXT NOT NULL, version TEXT NOT NULL, category TEXT NOT NULL,
        created_at INTEGER NOT NULL )
    category_promotions (
        id INTEGER PRIMARY KEY,
        taxonomy TEXT NOT NULL, category TEXT NOT NULL,
        status TEXT NOT NULL CHECK (status IN ('promoted', 'retired')),
        projects INTEGER NOT NULL, created_at INTEGER NOT NULL )

- The row of finding_categories is written in the same transaction as its finding.
- The newest row of a pair (taxonomy, category) in category_promotions gives the state of that category. A retired category is not promoted again by ultron_promote.
- The store has a function that adds a retired row. No tool input calls it in this phase. A test uses it.
- The old table promotions (key: flaw pattern) stays. Nothing writes it and nothing reads it.
- The new binary opens a store that the Phase 2 binary wrote. Test this on a copy below the test temporary folder. Never open a real store with a new binary. Findings of an older store have no category row and never count for a promotion.

## 5. Promotion (ultron_promote)

- The key is the pair (taxonomy, category). These never count and are never listed: the category "other", a finding with the technique System, a finding with no category row.
- A project counts for a category when one of its episodes has a loop N with these properties:
  (a) loop N has a finding of the category, and that finding has a resolution with the decision accepted;
  (b) when require_not_recurring is true: the next loop of the same episode has a critic reply that the core accepted, and that loop has no CRITICAL finding and no MAJOR finding of the category.
  When require_not_recurring is false, only (a) applies.
- The reusability score of a category is the number of different projects that count for it.
- Candidates: each category with a score of 1 or more, ordered by score (highest first), then by id. With project_id: only the categories that have a finding in that project. The score still counts all projects.
- Each candidate: taxonomy, category, name, accepted_projects (the score), meets_threshold (score >= min_projects), state ("promoted", "retired" or "candidate").
- dry_run true (the default): nothing is written. Result: dry_run, threshold (min_projects), require_not_recurring, candidates, promoted (an empty list).
- dry_run false: for each candidate that meets the threshold and whose state is "candidate", the core adds one row with the status promoted and projects = the score. The result key promoted lists the categories that this call added. A second call adds nothing. After the rows are written, the core writes the global export (section 7). If that write fails, the tool result says so in a key global_export and the promotion rows stay.
- The candidate key flaw_pattern of Phase 1 is gone.
- When categories are off (category_domains = []), ultron_promote lists nothing and writes nothing, also with dry_run false.

## 6. Promoted categories in a later critique

- At the first call of an episode with a taxonomy, the core stores the promoted categories of its taxonomy in the rules of the episode: for each one the id, the name, the summary and its reusability score at that moment. A later promotion or retirement does not change an open episode. Each later call builds the RECURRING CATEGORIES part from these stored values.
- When that stored list is not empty, the request has a new part "## RECURRING CATEGORIES" after CATEGORIES and before ARTIFACT. It holds the fixed sentence "These categories recurred in several projects. Check the artifact for each one." and one line for each stored category: "<id> <name>: accepted in <n> projects. <summary>".
- This part holds text of the taxonomy file and numbers only. No text of a critic, of a worker, of an artifact or of a project id goes into it. No other part of a request carries text of another project.
- The tool result of ultron_critique gives "recurring_categories": the list of the ids in that part (an empty list when the part is absent).

## 7. Global ontology and JSON-LD

- Reserved project id: "ultron-global". ultron_critique and ultron_promote refuse it as a project_id.
- Global export: ULTRON_HOME/exports/ultron-global/ontology.json. Harness format, ontology id "ultron-global", the marker "generator": "ultron-core", and the same guarded write as the project export. It must pass onto_check.py (python3 -I ~/.claude/skills/ontology-harness/bin/onto_check.py <file>).
- It holds one node for each of the 40 CWE categories. Each node: the id of the category, its name and summary from the taxonomy file, aliases (the different flaw_pattern values of the findings of that category, sorted, 50 at most), accepted_projects (the score), promoted (true or false), retired (true or false), findings (the number of findings with that category).
- It holds no critique text, no proposal text, no artifact path, no project id and no worker text.
- The core writes it after each ultron_promote call with dry_run false.
- JSON-LD: ULTRON_HOME/exports/<project_id>/episodes/<episode_id>.jsonld. The core writes it for the episode of the call each time it writes the project export. Shape (docs/PRD.v1.0.0.original.md lines 86 to 114, with the changes below):

    {
      "@context": "https://voidlight.kr/ns/ultron#",
      "@type": "CritiqueEpisode",
      "id": "urn:ultron:critique:<episode_id>",
      "project_id": "...", "domain": "...", "worker_agent": "...",
      "techniques_applied": ["..."],
      "target_artifact": "<path or null>",
      "findings": [ { "severity": "...", "technique": "...", "flaw_pattern": "...", "category": "<id or null>", "critique": "...", "domain_upgrade_proposal": "...", "resolution": "<accepted, rejected or null>" } ],
      "resolution": { "status": "<outcome of the newest loop>", "quality_score_before": <score of the first scored loop or null>, "quality_score_after": <score of the newest scored loop or null>, "quality_delta": <after minus before, or null> },
      "gemma_os_promotion": { "eligible": <true when, at the time of the write, a finding of the episode has a promoted category>, "categories": ["<id>"] }
    }

  The field abstracted_rule of the original is not written (section 6: no critic text crosses projects).
- A failure to write a JSON-LD file follows the rule of the project export for a failed write.

## 8. Fake critic and tests

Tests never start a real model. The fake critic gets these additions:

- When the request has the part CATEGORIES, each finding of the existing markers carries "category": "1006".
- The ARTIFACT contains ULTRON_FIXTURE_CAT_<id>: one MAJOR finding with that category and score 70. <id> is digits or "other".
- The ARTIFACT contains ULTRON_FIXTURE_NOCAT: one finding with no category field.
- The ARTIFACT contains ULTRON_FIXTURE_BADCAT: one finding with the category "9999".

Required tests (names are free, each rule below needs a test that fails without the rule):

1. Completion (PRD section 9, row 3): two projects each have an episode in which a MAJOR finding of one category is accepted and does not come back in the next loop. The dry run shows the category with accepted_projects 2 and meets_threshold true. The call with dry_run false promotes it. The first critique of a third project then has the part RECURRING CATEGORIES with the line of that category and "accepted in 2 projects", and recurring_categories names it.
2. One project only: the category is a candidate, it is not promoted.
3. require_not_recurring: a MAJOR finding of the category comes back in the next loop of the second project: that project does not count. With require_not_recurring false it counts.
4. "other", a System finding and a finding of an older store never count.
5. A domain that is not in category_domains: the request has no CATEGORIES part and a reply with no category passes.
6. NOCAT and BADCAT give critic_malformed in an episode with a taxonomy.
7. An open episode keeps its stored list after a later promotion.
8. A retired category is not in the request of a new episode and is not promoted again.
9. A store of the Phase 2 binary (a copy) opens, and its counts stay the same.
10. The taxonomy file rules of section 1 and the promotion.toml rules of section 2.
11. The global export passes onto_check.py and holds none of the forbidden texts. The JSON-LD file parses and its findings match the store.
12. category_domains = [] gives the Phase 2 behaviour.
13. The taxonomy file changes while an episode is open (one case with a new version, one case with a new name under the same version): the follow-up call works, its request has the old names, and its reply check uses the old ids.
14. category_domains = [] is written while an episode with a taxonomy is open: the follow-up call still has the CATEGORIES part and still checks the category.
15. A reply with the category "<id>: <name>" (a whole line of the list) is accepted and the id is stored. A reply with "<id>: <another name>" is critic_malformed.
16. The next loop has a failed critic: the project does not count. The resolution is rejected: the project does not count.
17. Request size for an episode with a taxonomy and with the RECURRING CATEGORIES part: lines of KNOWN FLAW PATTERNS are removed, known_patterns_dropped is recorded, and the two category parts stay complete.
18. The taxonomy copy below tests/fixtures has the same bytes as ultron-critics/taxonomy/cwe-699.json.
19. The text rules of section 1. The cases include U+2028, U+2029, U+202E and a letter outside ASCII in a name and in a summary.
20. Stored rules whose list holds a name with a line break, or an id that is not digits or "other", are refused when they are read.

gates/selftest.sh gets one more seeded-defect case: a copy in which the exclusion of "other" (or the threshold comparison) is removed makes a test fail.
gates/export_gate.sh also checks a global export with onto_check.py.

## 9. Compatibility

- The state enum, the outcome values and the append-only rule do not change.
- No existing test is removed or made weaker. A test that changes because of the new default (categories on for three domains) is listed in the report with the reason.
- The adapter ultron-critics/bin/critic-claude.sh is not changed unless it drops a field of the reply. If it must change, report it first.

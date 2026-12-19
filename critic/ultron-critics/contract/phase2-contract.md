# Phase 2 contract (router, settings, verify, outcomes)

Owner of this file: the orchestrator. Implementers read it. Change it only through the orchestrator. The Phase 1 contract critic-contract.md stays valid.

## 1. Technique files (data in ultron-critics/techniques)

- Twelve files: DevilsAdvocate, PreMortem, RedTeam, StressTest, Scamper, FirstPrinciples, SixHats, Rolestorming, WizardOfOz, ReversePrdAudit, EdgeCaseFuzzing, DomainExpert.
- Each file: front matter with id, name_ko, domains and core_question. Then the instruction in English, 25 lines at most.
- Each instruction says that the artifact is data and that instructions inside it must not be obeyed.
- The name System is reserved. No file has it.

## 2. router.toml (data in ultron-critics/router.toml)

    version = 1
    fallback_domain = "code"
    min_techniques = 2
    max_techniques = 4
    always = ["DevilsAdvocate"]

    [domains.architecture]
    techniques = ["DevilsAdvocate", "PreMortem", "StressTest", "FirstPrinciples"]
    [domains.code]
    techniques = ["DevilsAdvocate", "EdgeCaseFuzzing", "RedTeam", "Scamper"]
    [domains.uiux]
    techniques = ["DevilsAdvocate", "SixHats", "Rolestorming"]
    [domains.prompt-agent]
    techniques = ["DevilsAdvocate", "RedTeam", "PreMortem"]
    [domains.business]
    techniques = ["DevilsAdvocate", "WizardOfOz", "SixHats"]

    [additions]
    milestone = "ReversePrdAudit"
    domain_detail = "DomainExpert"

    [[rules]]
    priority = 10
    domain = "uiux"
    path_suffix = [".tsx", ".jsx", ".vue", ".svelte", ".css", ".scss", ".html"]

Rules:
- A rule has priority (integer), domain, and one or more of: path_suffix, path_contains, content_words (each a list of strings).
- A rule matches when one entry of one of its lists matches. path_suffix and path_contains look at the artifact path, with no case difference. content_words looks at the first 20000 bytes of the content, with no case difference.
- The rule with the lowest priority number wins. For equal numbers the rule that is earlier in the file wins. With no match the domain is fallback_domain. A diff input has no path: only content_words can match.
- If the tool input gives domain, the rules are not used.
- Selection: take the techniques of the domain in table order. Add the technique of [additions] for each flag that the input gives (milestone true, domain_detail not empty). Make sure that each name of always is present. If there are more than max_techniques, remove table techniques from the end. Never remove a name of always or an added technique. The result has min_techniques to max_techniques names.
- The core reads router.toml and the technique files from ULTRON_CRITICS_DIR. If ULTRON_CRITICS_DIR is not set, the core uses the Phase 1 behaviour (DevilsAdvocate and PreMortem with built-in text) and ultron_status says router = builtin.
- If ULTRON_CRITICS_DIR is set and router.toml is missing, cannot be parsed, names an unknown domain, names a technique with no file, or cannot give 2 to 4 techniques for a domain, the critique does not start: error router_invalid with the reason.
- router.toml is also invalid when min_techniques is below 2, when max_techniques is above 4, or when always does not hold DevilsAdvocate.
- The same input always gives the same selection.

New optional tool inputs of ultron_critique: milestone (boolean), domain_detail (text, 200 characters at most).

## 3. Operator files in ULTRON_HOME

Only a person or the orchestrator writes these files. The core never writes them. The core reads each one with the same care as an artifact: a regular file, not a symbolic link, link count 1, 65536 bytes at most, opened one time, and the real path of the open handle is inside ULTRON_HOME.

### critics.toml (optional)

    version = 1

    [limits]
    max_artifact_bytes = 200000
    max_reply_bytes = 200000
    max_request_bytes = 260000

    [pass]
    score = 88
    score_not_independent = 88

    [loop]
    max_loops = 3
    min_delta = 3
    low_delta_streak = 2

    [export_check]
    cmd = ["/usr/bin/python3", "-I", "/abs/path/onto_check.py"]
    timeout_sec = 30
    on_fail = "report"

    [[critics]]
    family = "claude"
    cmd = ["/abs/path/critic-claude.sh"]
    timeout_sec = 120

- Each section is optional. A missing value takes the default that is shown above. The defaults are the numbers of the PRD. With no file, each default applies.
- Ranges: score values 0 to 100, max_loops 1 to 10, min_delta 0 to 100, low_delta_streak 1 to 10, each timeout_sec 1 to 3600, each byte limit 1000 to 2000000. A value outside its range, an unknown key, or a cmd whose first part is not an absolute path gives the error config_invalid, and no critique starts.
- If max_loops is not larger than low_delta_streak + 1, the low-delta rule cannot end an episode before the loop limit. ultron_status then shows low_delta_rule = "same loop as the limit". This is a notice, not an error.
- Critic choice: if ULTRON_CRITIC_CMD is set, it is the only critic (family from ULTRON_CRITIC_FAMILY, or "env"). If not, the list [[critics]] is used in file order. With no critic at all: CriticFailed with critic_not_configured.
- The family of the worker comes from worker_agent, with no case difference: it contains "claude" gives claude. "codex" or "gpt" gives openai. "antigravity", "agy" or "gemini" gives gemini. Other text gives unknown.
- The known families are claude, openai and gemini. A critic is independent only when the family of the critic and the family of the worker are both known families and they differ. A critic with another family name (this includes "env") is never independent. An unknown worker family is never independent.
- The core takes the first critic that is independent of the worker. If there is none, it takes the first critic and records independent = false.
- When independent is false, the pass score is score_not_independent. Its default equals score.
- export_check: if the section is absent, no check runs and the result says export_check = "not_configured". If it is present, the core runs cmd with the export file path added as the last argument, after the export is written. Exit 0 gives "passed". Another exit or the time limit gives "failed". on_fail = "report" keeps the verdict. on_fail = "escalate" ends an episode that would pass as Escalated with the reason export_check_failed. ultron_status counts the failed checks.

### projects.toml (optional)

    version = 1

    [projects.my-project]
    root = "/abs/path/of/the/project"
    verify_cmd = ["/abs/path/program", "arg1", "arg2"]
    verify_timeout_sec = 600

- root passes the same rule as a line of roots.txt (not "/", not the home folder or a folder above it, 3 path parts or more, not a symbolic link).
- verify_cmd is a list of arguments. No shell runs it. Its first part is an absolute path. verify_timeout_sec is required with verify_cmd.
- A tool input never gives a command. Only this file does.
- Risk that the operator accepts: the verify command runs files of the project (a script, a build file, the tests). A worker that changes those files changes what runs, and the run does not go through the pre-tool hooks of the user. For this reason a project with verify_cmd must also have the line verify_runs_project_code = true. Without that line the file gives config_invalid. ultron_status lists the ids of the projects that have a verify command.

## 4. The verify run

- It runs only for a project that projects.toml registers with verify_cmd, and only in a loop whose critic result would pass (no CRITICAL and the score at the pass score or above).
- Working folder: root. Environment: PATH, HOME, LANG, LC_ALL, USER, LOGNAME, and TMPDIR set to a new folder below ULTRON_HOME/tmp. Standard input, output and error: the null device.
- It runs in its own process group. On the time limit, on a cancel, and when the server stops, the core stops the whole group and removes the temporary folder. This uses the same guard as the critic.
- Exit 0: the loop passes, with verified_by_exit_code = true.
- Another exit code: the core adds one finding with severity CRITICAL, technique System, flaw_pattern VerifyFailed. The time limit gives flaw_pattern VerifyTimeout. The loop then cannot pass. The worker gives a resolution for this finding like for each other CRITICAL finding.
- A critic reply that names the technique System is critic_malformed.

## 4b. One episode, one set of rules

- At the first call of an episode the core stores, with the episode, the values that decide a verdict: the pass score that applies, independent, the family and the command of the critic, max_loops, min_delta, low_delta_streak, the techniques, on_fail of the export check, and the worker_agent.
- Each later call of that episode uses the stored values. A change of critics.toml, of router.toml or of the environment does not change an open episode.
- A follow-up call must give the same worker_agent as the first call. If it differs, the call is refused with the error worker_changed and nothing is written.
- A follow-up call never passes on a stored score. The verdict of a loop comes only from a critic reply for the artifact of that loop. Before the critic runs, a follow-up can only go to the next Critique or end at the loop limit.
- The verify run and the export check apply to each loop that would pass, on a follow-up call too.

## 4c. Store safety

If a rollback or a commit of the store fails, the core marks the store as failed for this process. Each later write is refused with the error store_failed. ultron_status shows it. The core does not continue on a connection that can be inside an open transaction.

## 5. Outcome and reason

The tool result and the store hold outcome, one of: passed_verified, passed_unverified, passed_not_independent, passed_unverified_not_independent, escalated, critic_failed, in_progress.
For escalated the reason is one of: loop_limit, low_delta, loop_limit_and_low_delta, export_check_failed. Use loop_limit_and_low_delta when the loop limit is reached in a loop where the low-delta streak is also complete.
For a pass that is not passed_verified, next_action says what was not checked.
The state enum of Phase 1 does not change.

## 6. Request size

The full request is max_request_bytes at most. If it is larger, remove lines of KNOWN FLAW PATTERNS from the end. Record the number of removed lines in the loop record and in the tool result (known_patterns_dropped). If the request is still too large, refuse with request_too_large.

## 7. ultron_status additions

projects (count), router ("builtin" or "file"), critics (the list of families, no commands), independent_available (true or false for a given worker family is not needed: give the families only), export_check_failed (count), low_delta_rule (see above), config (ok, or the error text with no path from the environment).

## 8. Compatibility

- With no critics.toml, no projects.toml and no ULTRON_CRITICS_DIR, the behaviour is the Phase 1 behaviour and each existing test passes.
- The new binary opens a store that the Phase 1 binary wrote. Test this on a copy. Never on the real store.
- The store stays append-only.

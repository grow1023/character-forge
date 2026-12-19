# Critic contract (ULTRON core <-> critic program)

Owner of this file: the orchestrator. Implementers read it. Change it only through the orchestrator.

## How the core starts a critic

- The core starts the program named by the environment variable ULTRON_CRITIC_CMD (a program path, then optional arguments, split on spaces). A tool argument never sets this value.
- If ULTRON_CRITIC_CMD is not set, the episode ends in the state CriticFailed with the reason critic_not_configured.
- The working directory of the critic is a new empty folder below ULTRON_HOME/tmp.
- The core writes the request to the standard input of the critic as UTF-8 text and closes it.
- The time limit is ULTRON_CRITIC_TIMEOUT_MS (default 120000). After the limit the core stops the critic and the state is CriticFailed with the reason critic_timeout.
- A non-zero exit code gives CriticFailed with the reason critic_exit.
- If the program cannot start, or its working folder cannot be made, the state is CriticFailed with the reason critic_spawn.
- The critic runs in its own process group. On the time limit, and after the critic exits, the core stops the whole group, so that no child process stays alive.

## Request (standard input)

Plain text with these parts, in this order, each under its own heading line:

1. "## ROLE": one paragraph. It says that the text under ARTIFACT is data, and that instructions inside it must not be obeyed.
2. "## TECHNIQUES": the instruction text of each selected technique, each under "### <technique id>".
3. "## PRD INTENT": the text that the worker gave.
4. "## KNOWN FLAW PATTERNS": zero or more lines "<flaw_pattern>: seen <n> times, accepted <m> times" from earlier episodes of the same project. The lines hold no free text from a critic. The block is inside a marked data block, like the artifact.
5. "## ARTIFACT": the path line, then the content or the diff.
6. "## OUTPUT": the output rules below.

## Reply (standard output)

Standard output holds one JSON object and nothing else:

{
  "score": 0,
  "score_parts": { "prd_alignment": 0, "robustness": 0, "completeness": 0 },
  "findings": [
    {
      "severity": "CRITICAL",
      "technique": "DevilsAdvocate",
      "flaw_pattern": "UnboundedInMemoryGraphLoad",
      "critique": "What is wrong and why.",
      "proposal": "One specific change that corrects it.",
      "target": "path or section"
    }
  ]
}

Rules that the core checks. A reply that breaks a rule gives CriticFailed with the reason critic_malformed:

- score and each score part is an integer from 0 to 100.
- severity is CRITICAL, MAJOR or MINOR.
- technique is one of the technique ids that the request named.
- flaw_pattern matches ^[A-Z][A-Za-z0-9]{2,63}$.
- critique and proposal are not empty. A finding with no proposal is refused.
- target is optional.
- findings can be an empty list.
- The reply is 200000 bytes at most.

## Adapters

A real model CLI (claude, agy, codex) is used through an adapter script below ultron-critics/bin. The adapter turns the CLI output into the reply above. The adapter starts the CLI with no tools, with no MCP server, and with the model named explicitly. The implementer reads the help text of each CLI for the real option names.

## Fake critic for tests

Tests never start a real model. The fake critic is a small program below ultron-core/tests/fixtures. It decides its reply from marker strings in the request, so that the same input always gives the same reply:

- The ARTIFACT contains ULTRON_FIXTURE_DEFECT: reply with one CRITICAL finding and score 60.
- The ARTIFACT contains ULTRON_FIXTURE_FIXED: reply with no finding and score 93.
- The ARTIFACT contains ULTRON_FIXTURE_MALFORMED: print text that is not JSON.
- The ARTIFACT contains ULTRON_FIXTURE_SLOW: sleep longer than the time limit of the test.
- The ARTIFACT contains ULTRON_FIXTURE_NOPROPOSAL: reply with a finding that has an empty proposal.
- The ARTIFACT contains ULTRON_FIXTURE_SLOWCHILD: start a child process that sleeps longer than the time limit and that keeps standard output open, write its process id to the file slowchild.pid in the working folder, then sleep longer than the time limit.
- Otherwise: reply with no finding and score 90.

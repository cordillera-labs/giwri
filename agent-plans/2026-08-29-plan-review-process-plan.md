# Plan: the plan-review process — an agent-neutral, verifiable review loop, with a barebones Ritual for one round

**Date:** 2026-08-29
**Status:** Not Started
**Scope:** Define the first repo-owned development workflow: iterative adversarial review of an implementation plan, executable by any capable agent (Claude, Codex, Gemini, a human) from a plain-prose process definition, producing a machine-verifiable JSON record that accumulates one element per round. Ship the process definition, the record format and its verifier, the append step, and a barebones GIWRI Ritual that performs exactly one review round with the reviewing agent as a sandboxed payload selected by Runtime. This is the first of three intended workflows (plan review → implementation → code review) and establishes the conventions the other two follow: agent-neutral process files, records that are verified rather than attested, and the agent as a swappable payload rather than the orchestrator.
**Consumes:** `AGENTS.md`-style agent-neutral instructions (today `CLAUDE.md`, which is already generic in content); the M2.1/M2.2 Runtime surface (OCI source, `capabilities = ["network"]`, env-delivered secrets, `giwri awaken --secret`); the harvested file-slot machinery; `scripts/architecture-check.test.sh` as the precedent for shell-tested repository scripts; today's five-round review of the payload-identity plan as the worked example the process is derived from.
**Unblocks:** a contribution requirement that is checkable ("the PR's plan carries a review record that verifies"), the implementation and code-review workflows that reuse the same record/verifier conventions, and the eventual port of the whole loop into a Ritual once Publish Summons (0.3.0 plan), Vigils, and loop control (M8) exist.
**Does not implement:** the multi-round loop *inside* a Ritual (one round per `awaken`; the loop is a script until M8); the implementation or code-review workflows; any GitHub-side scaffolding (milestones, templates, boards); the Publish Summon (the round record leaves the Ritual as a harvested slot and is appended by a script until the 0.3.0 plan lands); model-quality evaluation of reviews; any change to `giwri` itself.

## 1. Why

Today's review of the payload-identity plan went five rounds and converged. What made it work was not the model: every finding that survived was grounded in something a third party could check — a `file:line` that said what the finding claimed, a `docs/…` section that contradicted the plan, a kernel rule with a reproducible consequence. The findings that died were the ones that could not be grounded. That is a process, and it is currently unwritten, unrepeatable, and invisible to anyone who was not in the conversation.

Writing it down as an executable, agent-neutral workflow does three things at once. It makes the loop repeatable for the next plan. It produces a record a maintainer can *verify* — not "an agent reviewed this" but "these cited lines say what the record says they say, and the last round found nothing new" — which is the only kind of contribution filter that stops low-effort submissions without stopping good ones. And it is the first dogfood of GIWRI as a development tool for itself: the reviewer is a Waking, its inputs and outputs are recorded, and the choice of agent is a Runtime selection.

Two rules hold throughout:

> **The process must be executable by a human with no agent at all.** If a person can follow `PROCESS.md`, produce a valid record, and pass the verifier, the workflow is genuinely agent-neutral and the filter measures the work rather than the tooling.

> **Records are verified, never attested.** Everything the verifier checks is checkable without a model. What only a model could judge (is this finding *important*?) is left to the maintainer, who reads the record — a record that the verifier has already proven is honest about what it cites.

## 2. The process (`workflows/plan-review/PROCESS.md`)

Agent-neutral prose, written for a capable reader. Its content, in outline:

**Inputs.** A plan file under `agent-plans/`; the repository at a stated revision; the existing review record for that plan, if any.

**One round.**

1. Read the plan in full, then the documents its `Consumes` line names and the `CLAUDE.md`/`AGENTS.md` index entries in its domain. The plan is *not* authoritative over `docs/`; where they disagree, the doc wins unless the plan explicitly states it is correcting the doc.
2. Verify every factual claim the plan makes about the repository against the repository — a cited function, a frozen sentence, a schema constant, a mechanism. Do not accept a claim because it is plausible.
3. Produce **findings**. A finding is one defect: a factual error, a contradiction with a normative document, a missing case, an unstated assumption, an invariant the plan would break, a scope leak, a missing test, a checklist item that cannot be executed as written. Each finding **must** carry at least one *evidence citation* that a reader can chase: `path:line` with the quoted text, or `docs/<file>.md §<heading>`. A finding without citable evidence is recorded as a `question`, never as a finding.
4. For each finding, propose a disposition: `fix` (with the concrete change), `reject` (why the plan is right as written), or `defer` (why it belongs elsewhere, and where).
5. If this is not round one, first re-examine every finding from the previous round whose disposition was `fix`: confirm the plan now addresses it (cite the revised text) or reopen it.
6. State the **round verdict**: `findings` (new findings exist) or `converged` (no new findings and nothing reopened). Do not soften: a round with one real finding is `findings`.

**Convergence.** The review is complete when a round returns `converged`. There is no maximum round count; a plan that does not converge is a plan with a problem, and the record shows where.

**What a reviewer must not do.** Rewrite the plan. Approve on style. Raise findings about matters the plan lists as explicit non-goals unless the non-goal itself is the defect. Cite evidence it has not read.

## 3. The record (`agent-plans/<plan>.review.json`)

A JSON array, one element per round, appended in order. It is the logical record and, today, the physical file; when a Publish step exists inside the Ritual, each round's element is exactly what that step emits.

```json
[
  {
    "round": 1,
    "plan": {
      "path": "agent-plans/2026-08-29-boundary-summons-plan.md",
      "revision": "9332b32",
      "blob": "sha256:…"
    },
    "repository_revision": "daffe53",
    "reviewer": {
      "agent": "codex",
      "model": "gpt-5.1-codex",
      "waking": "0191…"
    },
    "verdict": "findings",
    "reopened": [],
    "findings": [
      {
        "id": "r1-f1",
        "severity": "blocking",
        "summary": "Plan pins CANONICAL_RECORD_SCHEMA at 1 but the Waking family shares that constant with definition records",
        "evidence": [
          {
            "kind": "source",
            "path": "crates/giwri-exec/src/record_encoding.rs",
            "line": 48,
            "quote": "CanonicalJson::integer(CANONICAL_RECORD_SCHEMA)"
          },
          {
            "kind": "doc",
            "path": "docs/gather-population-record-encoding.md",
            "section": "[Settled 2026-08-25] The constant is a population-record-family constant"
          }
        ],
        "disposition": "fix",
        "proposal": "Give the Waking family its own WAKING_RECORD_SCHEMA per the independent-family law."
      }
    ],
    "questions": [
      { "id": "r1-q1", "text": "Is the composite agent workflow that exposed accidental root under version control anywhere?" }
    ]
  },
  {
    "round": 2,
    "plan": { "path": "…", "revision": "e1c2795", "blob": "sha256:…" },
    "repository_revision": "…",
    "reviewer": { "agent": "human", "model": null, "waking": null },
    "verdict": "converged",
    "reopened": [],
    "findings": [],
    "questions": [],
    "resolved": [
      { "id": "r1-f1", "evidence": [ { "kind": "doc", "path": "agent-plans/…-plan.md", "section": "3.3 Recorded execution envelope" } ] }
    ]
  }
]
```

Fixed vocabularies: `verdict ∈ {findings, converged}`; `severity ∈ {blocking, should-fix, minor}`; `disposition ∈ {fix, reject, defer}`; `evidence.kind ∈ {source, doc, command}` where `command` carries `{command, expected_output}` for a reproducible observation (a kernel behaviour, a test result). `reviewer.agent` is free text (`claude`, `codex`, `gemini`, `human`, …); `reviewer.waking` is the GIWRI Waking identity when the round ran as a Ritual, `null` when it ran by hand — the difference between attested and recorded provenance, stated in the record rather than hidden.

`plan.blob` is the content hash of the plan file as reviewed, so a reader can tell whether a later round reviewed the same text; `plan.revision` and `repository_revision` are the git revisions, so every `source` citation is resolvable at the revision the reviewer saw.

## 4. The verifier (`scripts/verify-plan-review.sh`)

Shell, dependency-light (`jq`, `git`), tested by `scripts/verify-plan-review.test.sh` in the style of `architecture-check.test.sh`. It checks, per record:

- well-formed JSON array; rounds numbered `1..n` contiguously; vocabularies closed; every finding has ≥1 evidence entry;
- every `source` citation resolves: at `repository_revision`, `path` exists and `line` contains `quote` (`git show <rev>:<path>`); every `doc` citation resolves: the file exists at that revision and contains a heading matching `section`;
- `plan.blob` equals the hash of `plan.path` at `plan.revision`;
- round *n*'s `resolved`/`reopened` ids all name findings from round *n − 1* with disposition `fix`, and every such finding appears in exactly one of the two lists;
- the last round's verdict is `converged` **when the caller asks for completeness** (`--require-converged`, which CI uses for a plan a PR claims is reviewed); otherwise the record is merely well-formed and honest so far.

What it deliberately does not check: whether a finding is important, whether a `reject` is justified, whether a `converged` verdict is deserved. Those are the maintainer's, made on a record the verifier has proven does not lie about what it cites.

## 5. The append step (`scripts/plan-review-append.sh`)

Takes one round object (a file), validates it alone, checks its `round` is exactly `len(existing) + 1` and its `plan.path` matches, appends, and re-runs the verifier on the result. Until the Publish Summon exists this is how a harvested round leaves a Ritual and enters the tree; when it does, the append becomes a Publish of the round file and this script is deleted. Keeping the append as a distinct, verified step now means nothing about the record format changes when the orchestration does.

## 6. The barebones Ritual — one round, agent selected by Runtime

`workflows/plan-review/ritual.toml`, under today's `0.2.3` surface. Because `awaken` cannot yet take a host file as input (`project.capture` is refused until the boundary-Summons plan lands), the reviewer payload fetches the repository itself over the network, which is also the realistic shape for an agent payload. The agent is a Runtime; switching agents is changing `default-runtime`.

```toml
giwri_schema = "0.2.3"

[ritual]
name = "plan-review-round"
entries = ["review"]
default-runtime = "claude"

# One Runtime per reviewing agent. Each carries its own credential, its own
# headless invocation, and network — the only ambient authority a reviewer
# needs. Nothing about the review depends on which one is selected.

[ritual.runtime.claude]
source = { oci = "docker.io/library/node:22-bookworm" }
capabilities = ["network"]
secrets = [{ ref = "model", env = "ANTHROPIC_API_KEY" }, { ref = "repo", env = "GIT_TOKEN" }]
env = { REVIEWER = "npx -y @anthropic-ai/claude-code -p", AGENT = "claude" }

[ritual.runtime.codex]
source = { oci = "docker.io/library/node:22-bookworm" }
capabilities = ["network"]
secrets = [{ ref = "model", env = "OPENAI_API_KEY" }, { ref = "repo", env = "GIT_TOKEN" }]
env = { REVIEWER = "npx -y @openai/codex exec", AGENT = "codex" }

[ritual.runtime.gemini]
source = { oci = "docker.io/library/node:22-bookworm" }
capabilities = ["network"]
secrets = [{ ref = "model", env = "GEMINI_API_KEY" }, { ref = "repo", env = "GIT_TOKEN" }]
env = { REVIEWER = "npx -y @google/gemini-cli -p", AGENT = "gemini" }

# The Summon is agent-agnostic: clone at the stated revision, hand the process
# definition and the plan to whichever reviewer the Runtime provides, and
# harvest exactly one round object. The round number and the plan's blob hash
# are derived inside from the clone, so the only authored inputs are which
# plan and which revision — and each change to those is a RitualRevision,
# which is the provenance you want.
[ritual.summon.review]
command = ["/bin/sh", "-c", "workflows/plan-review/run-round.sh"]
binding = [{ kind = "create", path = "/out/" }, { kind = "scratch", path = "/work/" }]
slots.round = { path = "/out/round.json", kind = "file" }
```

`run-round.sh` (shipped beside the Ritual, executed inside the payload) does the mechanical part so the prose process stays free of tooling: clone at `$REVISION`, compute `plan.blob`, read the existing record to determine `round`, assemble the brief (`PROCESS.md` + the plan + the prior round, if any), invoke `$REVIEWER` with it, validate the agent's output against the round schema, and write `/out/round.json`. The plan path and revision reach it as authored `env` on the Summon's Runtime — `PLAN=agent-plans/….md`, `REVISION=…` — which is the one thing an operator edits per round.

Operation, today:

```sh
giwri awaken workflows/plan-review/ritual.toml \
  --secret model=ANTHROPIC_API_KEY --secret repo=GIT_TOKEN --events
# harvest the round from the Waking's slot, then:
scripts/plan-review-append.sh agent-plans/<plan>.review.json round.json
```

What this proves even in barebones form: the reviewer ran under least authority (network and two secrets, nothing else); the round it produced is a durable, harvested artifact tied to a Waking identity; and the same Ritual reviews with a different agent by changing one line.

What it defers, and to what: getting the round out of the Ritual and into the tree (Publish Summon, 0.3.0 plan); pausing for the maintainer between rounds (Vigil, M8); looping until `converged` (loop control, M8); passing the plan in rather than fetching it (`project.capture`, 0.3.0 plan). None of those change `PROCESS.md`, the record, or the verifier.

## 7. Agent-neutral instructions

`CLAUDE.md` is already generic in content. This plan renames it `AGENTS.md` — the cross-tool convention Codex reads natively and Gemini can be pointed at — and leaves `CLAUDE.md` as a symlink so Claude Code keeps working unchanged. Any sentence in it that names a specific tool's verb is rewritten to the neutral form. `CONTRIBUTING.md` gains the requirement this plan makes checkable: a PR that lands an implementation plan carries a review record that passes `verify-plan-review.sh --require-converged`.

## 8. Implementation sequence

Every slice is red-first. Shell scripts are tested by their `.test.sh` companion per the `architecture-check.test.sh` precedent. No Rust changes are expected; if any prove necessary, the Rust gate applies.

### R0 — process, record, verifier, append

- [ ] Write the failing verifier tests first (`scripts/verify-plan-review.test.sh`): a converged two-round fixture passes; a malformed array, a gap in round numbers, an unknown vocabulary value, a finding with no evidence, a `source` citation whose quote is not on the cited line at the cited revision, a `doc` citation whose section does not exist, a `plan.blob` mismatch, a `fix` finding from round *n − 1* absent from both `resolved` and `reopened` in round *n*, and a final `findings` verdict under `--require-converged` each fail with a diagnostic naming the round and id.
- [ ] Write `workflows/plan-review/PROCESS.md` per §2 and `workflows/plan-review/round.schema.json` per §3 (the JSON Schema is what the verifier and `run-round.sh` both validate against, so the format is stated once).
- [ ] Implement `scripts/verify-plan-review.sh` and `scripts/plan-review-append.sh`, with the append tests covering round-number and plan-path mismatch and the post-append re-verification.
- [ ] Reconstruct today's payload-identity review as the first real record — `agent-plans/2026-08-29-payload-user-identity-plan.review.json` — from the actual rounds, with real citations, as both the worked example and the verifier's acceptance fixture. Where a round was performed by hand, `reviewer.waking` is `null`, truthfully.
- [ ] Run the architecture checks and the shell test suite.

### R1 — the barebones Ritual

- [ ] Write `workflows/plan-review/run-round.sh` with its `.test.sh` covering: round derivation from an empty and a non-empty record, blob computation, brief assembly, and refusal to emit a round that fails the schema — using a fake `$REVIEWER` that echoes a canned round, so the tests need no model or network.
- [ ] Write `workflows/plan-review/ritual.toml` per §6 and `workflows/plan-review/README.md` (operation, secrets, how to switch agents, what is deferred to which plan).
- [ ] Run one real round against a current plan with at least two different Runtimes, append both, and verify. Record the two Waking identities in the README as the acceptance evidence; do not edit the rounds the agents produced.
- [ ] Run the architecture checks.

### R2 — contribution requirement and agent-neutral instructions

- [ ] Rename `CLAUDE.md` → `AGENTS.md`, symlink `CLAUDE.md` → `AGENTS.md`, neutralize any tool-specific verb; confirm `scripts/architecture-check.sh` still finds what it greps for.
- [ ] Add the verifier to `.github/workflows/ci.yml` on the quality job: every `agent-plans/*.review.json` must verify, and a PR touching a plan whose record exists must verify with `--require-converged`.
- [ ] Add the contribution requirement to `CONTRIBUTING.md` in one paragraph, pointing at `PROCESS.md`, with the explicit statement that the process can be followed by hand.
- [ ] Index `workflows/` in `AGENTS.md`; record in `DEFERRED.md` the three deferrals of §6 with the plans that discharge them.
- [ ] Run the full validation gate: `scripts/architecture-check.sh` and `.test.sh`, every `scripts/*.test.sh`, and — since no Rust changed — confirm `cargo fmt --all --check` and Clippy are unaffected.

## 9. Non-goals and future boundary

- **No loop inside the Ritual.** One round per `awaken`; a shell loop around it is the operator's, until M8 gives Séance.
- **No implementation or code-review workflow.** They follow this one's conventions and get their own plans.
- **No GitHub scaffolding.** The record and the verifier are the process; CI runs the verifier; nothing else is required for the filter to work.
- **No review-quality scoring.** The verifier proves honesty of citation, not merit of judgment.
- **No agent-specific workflow definitions.** Tool-native wrappers (a Claude Code skill, a Codex prompt file) may *invoke* `PROCESS.md`; none may define the process.

## 10. Completion boundary

Complete when all of the following are true:

- `PROCESS.md` can be followed by a human with no agent and yields a record that verifies;
- `verify-plan-review.sh` rejects every dishonest citation and every structural defect its tests name, and accepts the reconstructed payload-identity record;
- one real round has run as a Ritual under at least two different agent Runtimes, each yielding a harvested round with a Waking identity, appended and verified;
- switching agents is one authored line;
- CI verifies every review record and requires convergence for a plan a PR claims is reviewed;
- `AGENTS.md` is the instruction file and `CLAUDE.md` is its symlink;
- the three orchestration deferrals (round egress, maintainer pause, loop) are recorded against the plans and milestone that discharge them, and nothing in the process, record, or verifier will change when they land.

# Plan: the plan-review process — an agent-neutral, evidence-grounded review loop

**Date:** 2026-08-29
**Status:** Not Started
**Scope:** Define the first repo-owned development workflow: iterative adversarial review of an implementation plan, executable by a capable agent or a human from one plain-prose process definition, producing an append-only sequence of independently hashable review-round records. Land the process, round schema, verifier, and contribution convention first. After the accepted `giwri_schema = "0.3.0"` boundary work makes `project.capture` available to ordinary graph execution, ship the first GIWRI-native one-round review Ritual with the GIWRI project's captured files bound as immutable inputs and the reviewing agent realized through a selected Runtime. Keep the review process independent of any one model or orchestration mechanism so later Vigils, bounded recurrence, Publish, and typed Ritual arguments can compose around it without changing what a review round means.
**Consumes:** the repository planning rules in `CLAUDE.md` / future `AGENTS.md`; `docs/authored-surface-schema.md`; `docs/boundary-summon-semantics.md`; the M2.1/M2.2 Runtime, secret-delivery, Waking, harvested-slot, and provenance surfaces; `scripts/architecture-check.test.sh` as the precedent for shell-tested repository scripts; the payload-identity review sequence as design evidence for the process.
**Unblocks:** a checkable contribution requirement that plans carry evidence-grounded converged review; implementation and code-review workflows that can reuse the same review-record conventions; GIWRI self-hosting/dogfood in which an agent is a swappable payload rather than the orchestrator; later parameterized review workflows once typed Ritual arguments exist.
**Does not implement:** typed Ritual arguments; multi-round loop control inside a Ritual; Vigils/manual gates; the implementation or code-review workflows; Publish/merge/force semantics; model-quality scoring; GitHub project-management scaffolding; any Rust or `giwri` engine change. The GIWRI-native Ritual slice is explicitly sequenced after the already-planned `0.3.0` `project.capture` support rather than inventing a temporary clone/token architecture for `0.2.3`.

## 1. Why

The useful part of the recent payload-identity review was not that a particular model examined the plan. It was that every finding that survived was grounded in evidence another person could inspect: a source line, a normative document, a schema constant, a test result, or a reproducible mechanism observation. Findings that could not be grounded remained questions rather than quietly becoming architecture.

That process should be explicit, repeatable, and inspectable.

Two rules hold throughout:

> **The process must be executable by a human with no agent at all.** If a person can follow `PROCESS.md`, produce valid round records, and pass the verifier, the workflow measures the review work rather than the review tool.

> **Review records are evidence-grounded and mechanically validated where possible; they are not model-quality attestations.** The verifier can prove structural integrity, content linkage, and that cited material says what the record claims it quotes. It cannot prove that a finding is important, that a reviewer exercised good judgment, or that a remote model name asserted by a payload is cryptographically authentic.

The final judgment therefore remains with the maintainer, but it is made over a review history whose factual hooks are inspectable rather than over an opaque "an agent approved this" claim.

---

## 2. The process (`workflows/plan-review/PROCESS.md`)

`PROCESS.md` is agent-neutral prose written for a capable reader.

### Inputs

One review round receives:

1. one plan under `agent-plans/`;
2. one exact repository/project snapshot containing that plan and the evidence it may cite;
3. all earlier immutable round records for this review line, if any;
4. the repository's authoritative document index/instructions.

For the first shell/manual implementation, the exact repository snapshot is identified by a full Git commit SHA because the verifier already has `git` available. For the later GIWRI-native Ritual, the authoritative reviewed bytes are the GraphInstance's immutable `project.capture` input; a Git revision may be retained as useful VCS metadata when the captured state corresponds to one, but Git is not the semantic source of the Waking's input bytes.

### One round

1. Read the plan in full.
2. Read the authoritative documents its `Consumes` line names and the relevant `CLAUDE.md` / `AGENTS.md` index entries. The plan is not authoritative over `docs/`; where they disagree, the document wins unless the plan explicitly proposes a correction to that document.
3. Verify material factual claims about the repository against the exact review snapshot. Do not accept a claim because it is plausible.
4. Reconstruct the outstanding finding state from all prior rounds. Do not inspect only the immediately previous round: a reopened finding remains open until a later round explicitly closes it.
5. Re-examine every outstanding finding against the revised plan before producing new findings.
6. Produce new findings. A finding is one concrete defect: factual error, contradiction with normative architecture, missing case, unstated assumption, invariant break, scope leak, missing test, impossible checklist item, or similar issue. Each finding must carry inspectable evidence. A concern without adequate evidence is a `question`, not a finding.
7. For each new finding, give a reviewer recommendation: `fix`, `reject`, or `defer`, with the reasoning. This is a recommendation, not proof that the maintainer has accepted that disposition.
8. Record lifecycle transitions for previously open findings: `resolved`, `reopened`, `rejected`, or `deferred`, with evidence/reasoning and the actor/source of the decision where relevant. A reviewer may confirm a fix as `resolved` or reopen it; a maintainer decision to reject/defer a finding is represented as such rather than being confused with the reviewer's original recommendation.
9. State the round verdict:
   - `findings` if any finding remains open or a new/reopened finding exists;
   - `converged` only when no finding remains open and the reviewer found no new defect in the reviewed snapshot.

### Convergence and budgets

The review **semantics** do not assign a magic round count: convergence occurs when the outstanding finding set is empty and a fresh pass finds nothing new.

That does not imply an unbounded automated loop. Any eventual GIWRI orchestration of repeated rounds must have a hard operational budget, consistent with GIWRI's bounded-recurrence architecture. Exhausting the budget leaves the review incomplete/pending; it never converts non-convergence into approval.

A future typed Ritual argument such as `max_review_rounds` is the natural way for an invocation to choose that budget once Ritual arguments exist.

### What a reviewer must not do

- rewrite the plan instead of reviewing it;
- approve on style;
- turn unsupported speculation into a finding;
- raise findings about an explicit non-goal unless the non-goal itself creates a defect;
- cite evidence it has not read;
- claim remote model/authentication provenance more strongly than the recorded execution evidence supports.

---

## 3. Physical review history: immutable, independently hashable rounds

The physical repository representation is **not** one growing JSON array. Each round is a separate immutable JSON value:

```text
agent-plans/2026-08-29-example-plan.review/
    0001.json
    0002.json
    0003.json
```

The directory is the repository convention for one logical review history. Every file is independently hashable and append-only.

This shape is intentional:

- a new round never rewrites an earlier round;
- safe/create-only Publish can eventually publish a new round file without requiring merge/force mutation;
- individual round identities can be cited directly;
- two independently produced candidate rounds can exist without pretending filesystem append order reconciles them;
- review-history branching/reconciliation can be designed later without abandoning the record format.

### 3.1 Round digest

Every round carries a `round_digest` computed from the canonical JSON form of the round body **excluding the `round_digest` field itself**. The digest domain and canonicalization rule are versioned in the round schema.

The repository freezes RFC 8785 (JCS) as the canonical form for structured values and requires one canonical encoder (`persistence-schema-freeze-requirements.md`, `storage-validation-and-verification.md`). A shell verifier canonicalizing with `jq -cS`-style key sorting is a **second encoder**, tolerable only because the round schema is deliberately restricted to the subset on which the two coincide: object keys are ASCII, values are strings, integers, `null`, arrays, and objects — **no floating-point numbers, no non-ASCII keys**. That restriction is load-bearing, is pinned in `round.schema.json`, and is tested: the verifier's test suite carries at least one round body and its digest **produced by GIWRI's own JCS encoder**, so that drift between the shell canonicalization and the engine's is caught before a Waking-emitted round (§8) and a shell-verified round can disagree about the same bytes.

Every round after round 1 also carries `previous_round_digest`, which must equal the prior canonical round's digest in that review line.

Conceptually:

```text
canonical round 1 body
    -> R1

canonical round 2 body
    previous_round_digest = R1
    -> R2

canonical round 3 body
    previous_round_digest = R2
    -> R3
```

The digest is content identity for the round artifact. If the round was produced by a GIWRI Waking, its Waking identity remains a separate historical observation identity.

### 3.1.1 Who computes the digest: the candidate body and the add-round step

A reviewer — human or payload — never produces a final round. It produces a **candidate body**: every field of the round *except* the identities only the engine side knows. A sandboxed payload cannot know its own Waking identity (its environment carries only `GIWRI_SCOPE_*`, `GIWRI_SECRET_FILE_*`, and the helper path), cannot know the project-Capture identity of the tree it was handed, and cannot read a Git revision from a captured project that excludes `.git` (`boundary-summon-semantics.md`). So the fields `reviewer.waking`, `reviewed_snapshot.project_capture`, and `reviewed_snapshot.git_revision` are **attached by the add-round step** (§7), which is the trusted engine-side operation with access to the `awaken --events` stream and the worktree — and `round_digest` is computed **after** attachment, over the completed body. A candidate carries `round_digest: null` and the verifier refuses any round whose digest was computed over a body missing those fields.

The candidate *may* compute `previous_round_digest`, `plan.content_digest`, and `plan.review_content_digest` itself, since the prior rounds and the plan are in the tree it reviewed; add-round re-derives and checks them rather than trusting them.

This division is what keeps `run-round.sh` and `add-round` from disagreeing about who owns the digest: the payload owns the review content, the engine side owns provenance and identity.

### 3.2 Reviewed snapshot and plan identity

Each round identifies exactly what it reviewed.

The initial shell/manual format records:

```json
"reviewed_snapshot": {
  "git_revision": "<full 40-hex commit sha>"
}
```

`git_revision` is not optional in practice. CI has no access to a local CAS, so a round whose `git_revision` is `null` can be verified structurally but **its citations cannot be checked** — and a convergence claim resting on unchecked citations is exactly what this process exists to refuse. Therefore: add-round records the worktree's `HEAD` as `git_revision` and **refuses to add a round from a dirty worktree** (the captured bytes would not correspond to any commit); and `--require-converged` fails if any round in the line has a `null` `git_revision`. A round may still exist with `null` for local experimentation; it simply cannot underwrite a reviewed claim.

The GIWRI-native form additionally records the immutable project-Capture identity/digest supplied to the Waking:

```json
"reviewed_snapshot": {
  "project_capture": "<immutable captured tree/value identity>",
  "git_revision": "<optional corresponding full commit sha>"
}
```

The plan block contains:

```json
"plan": {
  "path": "agent-plans/2026-08-29-example-plan.md",
  "content_digest": "sha256:...",
  "review_content_digest": "sha256:..."
}
```

`content_digest` identifies the exact plan bytes reviewed.

`review_content_digest` addresses a repository-specific problem: implementation plans are required to mutate mechanically during execution (`Status`, `[ ] -> [x]`, and explicit deferred markers). Those bookkeeping changes should not force a new architecture review, while substantive plan changes must.

The review-content normalization therefore ignores **only** explicitly enumerated mechanical execution bookkeeping:

- the value of the top-level `**Status:**` metadata field;
- checklist marker state (`- [ ]` versus `- [x]`);
- the exact `_(deferred)_` marker attached to an existing checklist item.

It does **not** ignore changed prose, new/deleted checklist items, reordered requirements, changed commands, changed scope, changed tests, altered non-goals, or any other semantic content.

CI may therefore require the current plan's `review_content_digest` to match the digest of the latest converged review while still permitting ordinary checklist/status progress. Any substantive plan edit invalidates convergence and requires another review round.

The normalization algorithm is part of the verifier's versioned contract and is tested adversarially; it must never be a fuzzy Markdown semantic parser.

---

## 4. Round record

Illustrative round 1:

```json
{
  "schema": "plan-review-round/1",
  "round": 1,
  "round_digest": "sha256:...",
  "previous_round_digest": null,
  "reviewed_snapshot": {
    "git_revision": "0123456789abcdef0123456789abcdef01234567"
  },
  "plan": {
    "path": "agent-plans/2026-08-29-boundary-summons-plan.md",
    "content_digest": "sha256:...",
    "review_content_digest": "sha256:..."
  },
  "reviewer": {
    "kind": "agent",
    "reported_agent": "codex",
    "reported_model": "gpt-5.x-codex",
    "waking": null
  },
  "verdict": "findings",
  "transitions": [],
  "findings": [
    {
      "id": "r1-f1",
      "severity": "blocking",
      "summary": "Example factual defect",
      "evidence": [
        {
          "kind": "source",
          "path": "crates/example/src/lib.rs",
          "line": 48,
          "quote": "exact source text"
        },
        {
          "kind": "doc",
          "path": "docs/example.md",
          "section": "Relevant heading",
          "quote": "exact supporting text"
        }
      ],
      "recommendation": "fix",
      "proposal": "Concrete correction."
    }
  ],
  "questions": []
}
```

Illustrative later round:

```json
{
  "schema": "plan-review-round/1",
  "round": 2,
  "round_digest": "sha256:...",
  "previous_round_digest": "sha256:<round-1>",
  "reviewed_snapshot": {
    "git_revision": "fedcba9876543210fedcba9876543210fedcba98"
  },
  "plan": {
    "path": "agent-plans/2026-08-29-boundary-summons-plan.md",
    "content_digest": "sha256:...",
    "review_content_digest": "sha256:..."
  },
  "reviewer": {
    "kind": "human",
    "reported_agent": null,
    "reported_model": null,
    "waking": null
  },
  "verdict": "converged",
  "transitions": [
    {
      "finding": "r1-f1",
      "state": "resolved",
      "evidence": [
        {
          "kind": "doc",
          "path": "agent-plans/2026-08-29-boundary-summons-plan.md",
          "section": "Corrected section",
          "quote": "exact corrected text"
        }
      ]
    }
  ],
  "findings": [],
  "questions": []
}
```

### 4.1 Closed vocabularies

Initial fixed vocabularies:

```text
verdict       = findings | converged
severity      = blocking | should-fix | minor
recommendation = fix | reject | defer
transition    = resolved | reopened | rejected | deferred
evidence.kind = source | doc | command
reviewer.kind = human | agent | service | unknown
```

A stable finding id is introduced once and transitions over the whole history. Reopening does not create a new finding id merely because another round observed that the defect still exists.

### 4.2 Evidence classes

`source` evidence contains exact `path`, `line`, and `quote` and can be mechanically checked against the reviewed snapshot.

`doc` evidence contains exact `path`, `section`, and `quote`; the verifier checks both heading existence and quoted supporting text, not merely that a similarly named heading exists.

`command` evidence is **reproducibility evidence**, not something CI blindly executes. It records the command, the observation/output claimed, and where applicable a retained artifact/result reference. The verifier validates its structure and retained-reference linkage but does not execute arbitrary commands from PR-controlled JSON.

A future GIWRI-native round can point at retained Waking evidence for a command observation. Until then, command evidence is explicitly weaker than a mechanically checked repository quote.

### 4.3 Reviewer provenance

`reported_agent` and `reported_model` are descriptive/asserted metadata unless stronger provenance exists. A Waking identity proves that GIWRI authorized and observed a particular payload attempt under a pinned Runtime realization; it does not by itself cryptographically prove that a remote model service executed the marketing/model name reported by the payload.

The record therefore does not overload reported model strings as authority identity. GIWRI's existing Runtime/Waking/executor/principal evidence remains the stronger source for facts it actually records.

---

## 5. Finding-state reconstruction

The verifier reconstructs finding state across **all rounds**, not only `n-1`.

State starts when a finding id appears in `findings`:

```text
new finding -> open
```

Legal transitions are:

```text
open      -> resolved | rejected | deferred
resolved  -> reopened
rejected  -> reopened
deferred  -> reopened
reopened  -> resolved | rejected | deferred
```

A finding that is reopened becomes outstanding again under the same id until another legal closing transition appears.

A `converged` round is valid only when:

1. all earlier findings reconstruct to a non-open/non-reopened terminal state;
2. the current round contains no new findings;
3. the current round introduces no `reopened` transition.

The verifier rejects duplicate ids, impossible transitions, transitions against unknown findings, and histories whose final verdict disagrees with reconstructed state.

This keeps the durable review record distinct from one reviewer's recommendation. A finding may recommend `defer`; the history does not treat it as deferred until a corresponding transition records that decision.

---

## 6. Verifier (`scripts/verify-plan-review.sh`)

Shell, dependency-light (`jq`, `git`, standard hashing tools), with `scripts/verify-plan-review.test.sh` in the style of `architecture-check.test.sh`.

The verifier accepts a plan path or review-directory path and checks:

### Structure and identity

- round files are exactly the expected zero-padded sequence for the review line;
- each file is one JSON object matching `round.schema.json`;
- round numbers are contiguous;
- `round_digest` matches canonical round-body bytes under the versioned digest rule;
- each `previous_round_digest` links to the exact prior round;
- all closed vocabularies are respected;
- finding ids and lifecycle transitions are legal over the whole history.

### Reviewed content

For a Git-addressable review snapshot:

- `git_revision` must be a full commit SHA, not an arbitrary rev expression;
- the plan path exists at that exact revision;
- `plan.content_digest` matches the exact plan bytes there;
- the cited revision is reachable in the checkout — CI must check out with full history (`fetch-depth: 0`) or the verifier must fetch the exact SHA, because cited revisions are older than the PR head;
- `plan.review_content_digest` matches the verifier's narrow bookkeeping-normalization algorithm;
- each `source` citation's path/line/quote resolves at that exact revision;
- each `doc` citation's path contains the named heading and quoted supporting text at that exact revision.

For a GIWRI-native project-Capture review, `run-round.sh` performs the equivalent citation validation directly against the materialized immutable input tree before the round can become a valid output. The record retains the `project_capture` identity. Where a corresponding Git commit exists, the shell/CI verifier may additionally cross-check it; absence of Git metadata does not redefine what bytes the Waking reviewed.

### Convergence and current-plan freshness

`--require-converged` requires the final reconstructed review state to converge and every round in the line to carry a non-null `git_revision`, so that every citation the convergence rests on was actually checked.

`--require-current-plan` additionally computes the current plan's `review_content_digest` and requires it to equal the latest converged round's digest. Mechanical status/checklist progress remains legal; substantive changes require another review round.

### Security hardening

The scripts operate on PR-controlled JSON, so tests must cover hostile path/revision/string input. Requirements include:

- no `eval`;
- every shell expansion argument-safe and quoted;
- paths constrained to repository-relative plan/source/doc locations and rejected when they escape;
- Git revisions accepted only as the expected full-object spelling for this format;
- no execution of `command` evidence;
- no command substitution or path interpretation from record strings;
- deterministic diagnostics naming the offending round/id.

### What the verifier deliberately cannot prove

It does not decide:

- whether a finding is important;
- whether a maintainer's rejection/defer decision was wise;
- whether a `converged` reviewer missed something;
- whether a reported remote model name is authenticated;
- whether reproducibility evidence would reproduce on every machine.

The verifier establishes record integrity and checkable evidence, not review omniscience.

---

## 7. Current/manual append operation

Before the GIWRI-native Publish step exists, adding a round is a repository operation that creates one new immutable file rather than rewriting an array.

`scripts/plan-review-add-round.sh`:

1. validates the candidate round body;
2. reads the existing review directory;
3. requires the next exact round number;
4. fills/checks `previous_round_digest`;
5. computes/checks `round_digest`;
6. writes exactly one new `NNNN.json` with create-only semantics;
7. re-runs the full verifier.

It refuses to overwrite an existing round.

This physical shape is deliberately already compatible with future safe Publish: the orchestration changes, but one logical review round remains one immutable round artifact.

---

## 8. GIWRI-native one-round Ritual — after `project.capture`

Do **not** build a temporary `0.2.3` clone-based Ritual.

The review Ritual lives in the GIWRI project and reviews that project's captured files. Once the accepted `0.3.0` boundary work makes `project.capture` available to ordinary command Summons, the review Waking receives the captured project as an ordinary immutable input.

Conceptually:

```text
GIWRI project mutable files
        |
GraphInstance admission Capture
        |
        v
project.capture
        |
        v
review Summon
    /repo/    <- immutable project input
    /out/     <- private create scope
    Runtime   <- reviewer CLI/userspace + model secret + network
        |
        v
/out/round.json
        |
        v
harvested immutable round candidate
```

Illustrative target shape after `0.3.0`:

```toml
giwri_schema = "0.3.0"

[ritual]
name = "plan-review-round"
entries = ["review"]
default-runtime = "codex-reviewer"

[ritual.runtime.codex-reviewer]
source = { oci = "<digest-pinned reviewer image>" }
capabilities = ["network"]
secrets = [{ ref = "model", env = "OPENAI_API_KEY" }]

[ritual.summon.review]
command = ["/repo/workflows/plan-review/run-round.sh"]
input = [
  { from = "project.capture", target = "/repo/", access = "read" },
]
binding = [
  { kind = "create", path = "/out/" },
]
slots.round = { path = "/out/round.json", kind = "file" }
```

The exact reviewer adapter/image spelling is implementation evidence to pin later; the important architecture is:

- repository/project content arrives as immutable graph input, not by `git clone`;
- no `GIT_TOKEN` exists merely to let the reviewer read the repo it is already reviewing;
- network authority is for the remote agent/model service only;
- the only secret needed by a given reviewer Runtime is that review service's credential;
- the reviewer harness is part of/pinned by the Runtime realization rather than downloaded through unversioned `npx -y` on every Waking;
- output is one independently verifiable round object.

The current network grant is coarse rather than destination-filtered. Documentation must therefore say the Waking uses the minimum **currently expressible declared GIWRI authority**, not claim destination-level network least authority GIWRI has not implemented.

### Reviewer interchangeability

Different agent implementations remain different declared Runtimes/harnesses under one process contract. Until typed Ritual arguments and conditional selection exist, changing the selected/default reviewer Runtime is a Ritual-definition change and therefore a new RitualRevision; do not describe it as a free invocation-time switch on one pinned definition.

For acceptance testing, run independent round candidates against the **same exact project snapshot** with at least two reviewer Runtimes and validate each separately. Do not append two independent reviews as fake sequential rounds merely to prove provider interchangeability.

---

## 9. Future evolution: typed Ritual arguments

Typed named Ritual arguments are an explicit direction for this workflow, but they are a **separate architecture/implementation plan** and are not designed or implemented here.

The intended general capability is that a Ritual can declare named invocation parameters that are required or optional, typed, validated, pinned in effective GraphInstance configuration, and usable by graph/control/computation.

Examples of useful future argument shapes include:

```text
string
bool
integer / number
enum
```

with constraints/defaults where justified.

For plan review, natural future arguments include:

```text
plan                 string/path-like semantic argument
review_prompt        optional string
reviewer             enum { claude, codex, gemini, ... }
max_review_rounds    positive integer
workers              positive integer
```

More generally the same facility should support arguments such as worker counts, hard budgets, numeric values piped into computations, strings used as prompts, and enums that select declared control branches.

The intended separation is:

```text
Runtime definition
    executable machinery + ambient authority

Ritual argument
    semantic invocation parameter

GraphInstance effective configuration
    exact resolved argument values
```

Arguments must not be smuggled into Runtime `env` simply because processes eventually consume some of them.

A future parameterized review Ritual could use `reviewer` to select among declared reviewer branches/Runtimes and `max_review_rounds` as the hard recurrence budget without editing the Ritual definition for each invocation. The separate Ritual-arguments plan must settle argument identity, defaults, normalization, control predicates, interpolation/binding into Summons, reuse/fault-locus effects, and secret exclusions before this plan relies on that surface.

This plan records only the evolution direction so the temporary fixed configuration is not mistaken for the desired final ergonomics.

---

## 10. Agent-neutral repository instructions

`CLAUDE.md` is already largely generic in content. This plan moves the canonical instructions to `AGENTS.md` and leaves `CLAUDE.md` as a symlink for tool compatibility, provided repository/tooling checks demonstrate symlink behavior is acceptable in supported environments.

Any tool-specific instruction that is actually required should be isolated as an adapter note rather than redefining the general process.

`CONTRIBUTING.md` gains the requirement that an implementation plan claimed as reviewed has a review directory whose final state passes:

```text
verify-plan-review.sh --require-converged --require-current-plan
```

The contribution rule explicitly states that a human may perform the process without any agent tooling.

---

## 11. Implementation sequence

Every implementation slice is red-first. Shell scripts are tested by `.test.sh` companions following the `architecture-check.test.sh` precedent. No Rust changes are expected in this plan; if implementation discovers that Rust changes are required, stop and update/reauthorize the plan rather than silently broadening scope.

### R0 — process, immutable round schema, verifier

- [ ] Write failing `scripts/verify-plan-review.test.sh` cases first. Cover at minimum: valid multi-round convergence; a GIWRI-encoder-produced round body whose digest the shell canonicalization must reproduce; a round body containing a float or non-ASCII key refused by the schema; a round with `null` `git_revision` accepted structurally but refused under `--require-converged`; a round whose digest covers a body missing the engine-attached fields; malformed JSON/schema; missing/gapped/duplicate round files; bad `round_digest`; bad predecessor digest; unknown vocabularies; duplicate finding ids; impossible/unknown lifecycle transitions; reopened finding that remains outstanding; a false `converged` verdict; source quote mismatch; doc heading mismatch; doc quote mismatch; plan content-digest mismatch; review-content normalization accepting only status/check/deferred-marker bookkeeping; substantive prose/checklist change invalidating current-plan freshness; malicious path/revision/string inputs; and proof that `command` evidence is never executed.
- [ ] Write `workflows/plan-review/PROCESS.md` from §2.
- [ ] Write `workflows/plan-review/round.schema.json` for one round object, not a whole history array.
- [ ] Implement the canonical round-digest function and the narrowly specified plan review-content normalization once, with tests consumed by both verifier and add-round tooling.
- [ ] Implement `scripts/verify-plan-review.sh` with whole-history finding-state reconstruction and `--require-converged` / `--require-current-plan`.
- [ ] Implement `scripts/plan-review-add-round.sh` as create-only addition of one new immutable `NNNN.json` plus full re-verification: it takes a candidate body, attaches `git_revision` (refusing a dirty worktree) and, when given the `awaken --events` stream, `reviewer.waking` and `project_capture`, then computes `round_digest` over the completed body per §3.1.1.
- [ ] Add a reconstructed **fixture** from the payload-identity review only to the extent the historical rounds/citations can be represented truthfully. Label it reconstructed; do not call it Waking-produced or process-native evidence where it was not.
- [ ] Run the architecture checks and every changed/new shell test.

### R1 — contribution convention and agent-neutral instructions

- [ ] Move generic repository instructions to `AGENTS.md` and retain `CLAUDE.md` as a compatibility symlink only after a test/architecture check establishes that supported checkout/packaging environments preserve it acceptably; otherwise keep a minimal generated/checked compatibility file rather than assuming symlink portability.
- [ ] Add `workflows/plan-review/` to the repository instruction index.
- [ ] Add the verifier to the normal CI quality job. Every checked-in review directory verifies structurally; plans a PR claims as reviewed must pass `--require-converged --require-current-plan`.
- [ ] Add the human-executable contribution requirement to `CONTRIBUTING.md`.
- [ ] Record the future typed-Ritual-arguments dependency/direction in the workflow README or appropriate planning index without inventing its syntax here.
- [ ] Run the architecture checks and changed shell tests.

### R2 — GIWRI-native one-round Ritual, gated on `project.capture` implementation

**Prerequisite:** the accepted `giwri_schema = "0.3.0"` boundary-Summon/project-Capture work has landed and a command Summon can bind `project.capture` as ordinary immutable input.

- [ ] Re-read the landed `0.3.0` authored surface before writing Ritual syntax; do not copy the illustrative TOML above if implementation differs.
- [ ] Write `workflows/plan-review/run-round.sh` tests first using a fake reviewer adapter: exact project tree mounted at `/repo`; round number/predecessor derivation; review-content and source-citation validation against that immutable tree; brief assembly; refusal of malformed reviewer output; canonical round digest; one valid `/out/round.json` result.
- [ ] Define a small reviewer-adapter contract so the Summon invokes one stable harness interface while each Runtime image supplies the tool-specific implementation. Do not put arbitrary `REVIEWER="npx ..."` shell strings in Runtime `env`.
- [ ] Build the reviewer Runtime images — one per supported reviewer, each with a pinned CLI version and the reviewer-adapter contract installed — from a checked-in, reproducible build definition, and pin each by digest in the Ritual. This is real work with no other home: it is a prerequisite of the acceptance runs below, not a detail of them. Do not use mutable `node:...` plus unversioned `npx -y` as acceptance evidence.
- [ ] Declare only the model/service credential each reviewer Runtime needs. Do not add a repository token: project content is already an immutable graph input.
- [ ] Write `workflows/plan-review/ritual.toml` and README under the landed surface.
- [ ] Run one candidate review against one exact project snapshot with at least two distinct reviewer Runtimes. Treat them as independent candidate rounds for interchangeability evidence, not sequential rounds unless the second actually reviews a plan modified in response to the first.
- [ ] Record the Waking identities and project-Capture identity for the acceptance runs. Report agent/model names as asserted metadata unless stronger provider evidence exists.
- [ ] Run architecture checks and the normal repository validation appropriate to files changed by this slice.

### R3 — final reconciliation

- [ ] Re-read `PROCESS.md`, schema, verifier, README, contribution rule, and Ritual against the landed behavior.
- [ ] Verify that safe Publish can later create one new round artifact without changing the round format or requiring mutation of earlier files.
- [ ] Verify that future Vigils and bounded recurrence can wrap the same one-round operation without changing round semantics.
- [ ] Verify that the typed-Ritual-arguments direction remains a documented dependency rather than accidentally being approximated with Runtime `env` or definition edits.
- [ ] Run the full documentation/script validation gate; if any Rust changed unexpectedly, run the full Rust gate and update this plan's scope before claiming completion.

---

## 12. Non-goals and future boundary

- **No loop inside this plan's Ritual.** One GIWRI-native round per Activation is enough to prove the process. Multi-round orchestration waits for bounded recurrence/Vigils.
- **No typed Ritual arguments here.** They get a separate plan. This workflow is explicitly expected to evolve toward them.
- **No implementation or code-review workflow.** They reuse the process/record ideas through their own plans.
- **No GitHub scaffolding beyond CI verification.** The review evidence is repository data, not a board/template system.
- **No review-quality score.** Citation integrity is not judgment quality.
- **No agent-specific process definitions.** Tool-native wrappers may invoke the process; they may not redefine it.
- **No clone/token workaround for `0.2.3`.** The self-review Ritual waits for project inputs rather than baking in a temporary architecture we intend to delete.
- **No automatic execution of evidence commands in CI.** Reproducibility evidence remains data unless another explicitly authorized workflow executes it.
- **No claim of fine-grained network least authority before the graduated network grant exists.**

---

## 13. Completion boundary

Complete when all of the following are true:

- `PROCESS.md` can be followed by a human with no agent and yields valid immutable round records;
- each round has independent canonical content identity and links to its predecessor digest, computed by the add-round step over a body that already carries the engine-attached provenance, on a schema subset where the shell canonicalization provably matches GIWRI's JCS encoder;
- every round underwriting a converged claim names a full Git revision at which its citations were checked;
- the verifier reconstructs finding lifecycle across the whole review line, including reopenings, and refuses false convergence;
- repository evidence citations are mechanically checked against the exact reviewed snapshot where the available substrate permits it;
- the latest converged round binds to a `review_content_digest` that tolerates only mechanical plan-execution bookkeeping and becomes stale on substantive plan changes;
- a reconstructed historical fixture is labelled truthfully rather than presented as native Waking evidence;
- CI verifies checked-in review histories and requires current-plan convergence when review is claimed;
- the generic instructions are consumable as `AGENTS.md` with a tested compatibility path for Claude-specific discovery;
- after `project.capture` lands, the GIWRI-native review Summon consumes the GIWRI project's immutable captured files directly rather than cloning the repository;
- no repository token exists merely to read those project inputs;
- reviewer Runtime/harness versions used as acceptance evidence are pinned/inspectable rather than fetched unversioned during each Waking;
- at least two reviewer Runtimes can execute the same one-round process against the same captured project snapshot and emit independently valid round candidates;
- a Waking-produced round distinguishes immutable round content identity, Waking observation identity, project-Capture identity, and asserted reviewer/model metadata;
- later safe Publish can add a new round artifact without rewriting existing review history;
- later bounded recurrence/Vigils can orchestrate repeated rounds without changing `PROCESS.md` or round semantics;
- typed named Ritual arguments are explicitly recorded as the intended future parameterization mechanism for reviewer choice, prompts, worker counts, numeric computation inputs, and hard round budgets, without this plan inventing their syntax or identity rules.

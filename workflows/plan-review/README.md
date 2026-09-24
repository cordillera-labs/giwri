# Plan review workflow

Tooling and records for reviewing implementation plans under `agent-plans/`. The process itself — what a reviewer does, how findings live and close, when a review has converged — is [`PROCESS.md`](PROCESS.md) (`plan-review/1`). This file covers the mechanical side: the immutable round record, the verifier, the add-round tool, the trusted-verifier rule for CI, and the directions recorded for later milestones.

## Files

| path | role |
| --- | --- |
| `workflows/plan-review/PROCESS.md` | the process contract, `plan-review/1` |
| `workflows/plan-review/round.schema.json` | the round record shape `plan-review-round/1` (frozen) |
| `workflows/plan-review/round.v2.schema.json` | the round record shape `plan-review-round/2`, the add-round default |
| `scripts/verify-plan-review.sh` | verifies a plan's review history, a single candidate round, or prints the assessment table |
| `scripts/plan-review-add-round.sh` | trusted operator-side finalization of one candidate into the next round file |
| `scripts/lib/plan-review-content.sh` | the two plan fingerprints, both review-content definitions, and the review-history heading expression (one home, shared by verifier and add-round) |
| `scripts/lib/plan-review-limits.sh` | the pre-parse resource limits (one home) |
| `scripts/lib/plan-review-round.jq` | the single parse of a round file: schema-subset validation, record-count limits, cross-field rules, flat records |
| `scripts/verify-plan-review.test.sh`, `scripts/plan-review-add-round.test.sh` | challenge suites; every diagnostic named below is asserted there |
| `agent-plans/<plan>.review/NNNN-<sha256>.json` | the review history of `agent-plans/<plan>.md` |

## The round record

One round is one immutable UTF-8 JSON file. The review history of `agent-plans/<plan>.md` is the directory `agent-plans/<plan>.review/` holding `0001-<hash>.json`, `0002-<hash>.json`, and so on: one linear line, contiguous round numbers, a new round never rewriting an earlier one.

### Hash: the exact stored bytes, nothing else

`<hash>` is the SHA-256 of the file's exact stored bytes, and the next round's `previous_round_hash` is `sha256:<that hash>` (round 1 carries `null`). A round contains no self-hash field. The verifier hashes the bytes it read and compares them with the filename; it never reserializes a round to check its identity, so no field-exclusion rule, canonical JSON subset, float restriction, or key-order rule is needed. A formatting change is a different file with a different hash and is meant to be.

This fingerprint, and the two plan hashes below, are review-tool integrity values. None of them is a GIWRI `ContentDigest`, none uses GIWRI's canonical semantic encoding, and none is a new digest domain. When GIWRI later harvests a round file, that file receives GIWRI's ordinary raw-byte `file-content` identity under the existing storage law; the two identities answer different questions.

Because the hash is over exact bytes, line-ending normalization on checkout would break every round. `.gitattributes` therefore marks `agent-plans/*.review/*.json` and `workflows/plan-review/acceptance/**/*.json` as `-text`, and the verifier names that rule in its diagnostic when a round's only difference from its filename is CRLF line endings.

### Serialization convention (frozen for `plan-review-round/1` and `plan-review-round/2`)

Add-round writes a round exactly once as `jq --sort-keys --indent 2` output: UTF-8, LF line endings, one trailing newline, no `--ascii-output`. The convention exists for diff stability and readability, not for identity: verification never depends on it, and a hand-written round in any formatting is valid if its bytes hash to its filename.

### Fields

`round.schema.json` (`/1`) and `round.v2.schema.json` (`/2`) are normative. The `/1` outline:

```text
schema                 "plan-review-round/1"
process                "plan-review/1"
round                  integer >= 1
previous_round_hash    null (round 1) | "sha256:<64 hex>"
reviewed_snapshot      { project_capture: null | "tree:...", git_revision: null | <40 hex> }   (at least one)
plan                   { path, content_hash, review_content_hash }
reviewer               { kind: human|agent|service|unknown, reported_agent, reported_model, waking }
verdict                findings | converged
transitions[]          { finding, state: resolved|reopened|rejected|deferred, evidence[] }
findings[]             { id: r<round>-f<n>, severity: blocking|should-fix|minor, summary, evidence[], recommendation: fix|reject|defer, proposal }
questions[]            { id, summary, context? }
notes?                 free text
```

`plan-review-round/2` is `/1` plus two required fields and a wider path pattern; everything else, including the round-file hash, the serialization convention, the finding and transition shapes, the lifecycle, and the verdict rule, is identical:

```text
schema                 "plan-review-round/2"
process                "plan-review/1"
assessment             another-round | question-the-decision | simplify | close-the-class | split-the-plan
                       | spike-first | verify | freeze-and-execute | stop
reviewer.tier          high | mid                          (asserted, like reported_model)
plan.review_content_hash   computed under review-content/2 (below)
paths                  a segment may begin with a dot, including the first (.github/workflows/ci.yml)
(every other field exactly as plan-review-round/1)
```

`assessment` is the convergence assessment of round step 11 (`PROCESS.md`); the verifier checks membership only and relates it to no other field. `reviewer.tier` is asserted and unverified; a consumer may cap it with its own trust configuration.

Evidence is one of `source` (`path`, `line`, `quote`), `doc` (`path`, `section`, `quote`), or `command` (`command`, `observation`, `artifact: null | path`). Command evidence is recorded and shape-checked; **no tool in this repository executes it**, and the verifier suite proves that with a canary.

Every path (`plan.path`, a `source` or `doc` path, a `command` artifact) is repository-relative: no leading slash or dash, no empty, `.`, or `..` segment. Under `/1` the first segment may not begin with a dot; `/2` lifts only that restriction, so `.github/…` and `.gitattributes` can be cited with checked `source` evidence. The `.` segment stays refused because Git resolves `<rev>:./a` against the working directory rather than the tree root.

### Plan hashes and freshness

`plan.content_hash` is the SHA-256 of the exact plan bytes at the reviewed snapshot. `plan.review_content_hash` is the SHA-256 of the plan under a **review-content definition**, and the round's schema names which one (`scripts/lib/plan-review-content.sh` holds both):

| definition | used by | what it hashes |
| --- | --- | --- |
| `review-content/1` | `plan-review-round/1` | the whole plan after the narrow normalization |
| `review-content/2` | `plan-review-round/2` | the lines above the `## Review history` heading, trailing blank lines removed, after the same normalization |

The narrow normalization ignores exactly three pieces of execution bookkeeping — the `**Status:**` value, the `- [ ]`/`- [x]` marker, and the exact `_(deferred)_` marker on a checklist line — so that executing a plan does not invalidate its review while any substantive edit does. `review-content/2` also ignores the review-history section, which `PROCESS.md` makes strippable: recording a converged round there, or any other history entry, never invalidates the review. The heading is found by the same expression the layout check uses, and the layout check guarantees it is the one and last H2, so content cannot escape the fingerprint by moving below the cut.

A record's value always means its own schema's definition; a `/1` record carrying a `review-content/2` value is refused, and the reverse. **Freshness** (`--require-current-plan`) is nevertheless always judged under `review-content/2`, against the latest converged round:

- a `/2` round: `review-content/2` of the current plan equals the recorded value;
- a `/1` round that names a `git_revision`: `review-content/2` of the plan blob at that revision equals `review-content/2` of the current plan. Stage 6 has already proved the recorded `/1` value against that same blob, so the comparison is anchored in the immutable record through the reviewed bytes, and no record changes meaning;
- a `/1` round that names only a `project_capture`: no blob exists to re-derive from, so the recorded `review-content/1` value is compared as written.

### Candidate versus finalized round

A reviewer produces a **candidate body**: `schema`, `process`, `reviewer` (with `waking: null`, and under `/2` a `tier`), `verdict`, `assessment` (under `/2`), `transitions`, `findings`, `questions`, optional `notes`. It must not carry `round`, `previous_round_hash`, `reviewed_snapshot`, or `plan` — add-round owns those and refuses a candidate that asserts them, because they are the facts a reviewer cannot truthfully manufacture. `reviewer.tier` and `assessment` are the reviewer's to state and are not owned fields.

A candidate may omit `schema` and `process`; add-round then attaches `plan-review-round/2` and `plan-review/1`. A candidate that states `plan-review-round/1` is finalized as `/1` on a new line or on a line whose latest round is `/1`, and refused before anything is created on a line already on `/2` (`PROCESS.md`, "Moving a review line from `/1` to `/2`").

## Verifier

```text
scripts/verify-plan-review.sh [flags] <agent-plans/plan.md | agent-plans/plan.review/>
scripts/verify-plan-review.sh [flags] --candidate <label>-<sha256>.json
scripts/verify-plan-review.sh --assess <plan>
scripts/verify-plan-review.sh --all
```

Dependencies: bash, `jq` (1.7), GNU `awk`, `git`, `sha256sum` (or `shasum`). `GIWRI_REPO_ROOT` names the tree under verification (defaults to the enclosing Git toplevel); the schema and the jq program are always taken from the checkout that holds the script, never from that tree.

Stages, in order, for a review directory:

1. **Limits before any parse.** File count, per-file size, and total size via `find`/`stat`; then a bounded `awk` pass enforcing nesting depth and string length; no `jq` runs until every file has passed. Constants live in `scripts/lib/plan-review-limits.sh` (500 files, 1 MiB per file, 32 MiB total, depth 32, 8192-byte strings, 200 findings/transitions/questions per round, 50 evidence entries per finding).
2. **Names.** Every filename is `<NNNN>-<64 lowercase hex>.json`; duplicate numbers are refused by name alone.
3. **Identity and the single parse.** Each file's bytes hash to its filename; each is parsed exactly once by `scripts/lib/plan-review-round.jq`, which selects the schema whose `schema`/`process` pair equals the body's (refusing any other pair with a diagnostic that lists the supported ones), validates against it, applies the record-count limits, checks the cross-field rules, and emits flat records; the body's `round` must agree with the name.
4. **Line.** Rounds are contiguous from 1, each `previous_round_hash` equals the prior file's hash, and no `/1` round follows a `/2` round.
5. **Reconstruction.** Finding state is rebuilt across the whole line: ids are introduced once with the introducing round's prefix, every transition is legal from the current state, each round transitions a finding at most once, and each verdict agrees with the reconstructed state (`PROCESS.md`, "Finding lifecycle").
6. **Reviewed content.** For each Git-addressable round: the revision is a full 40-hex id reachable in the checkout (CI fetches full history), the plan exists there and both plan hashes re-derive (the review-content hash under the round's own definition), every `source` citation's line contains its quote, every `doc` citation's section exists and contains its quote, and the plan at that revision passes the layout check.
7. **Flags.** `--require-converged`: the latest verdict is `converged`. `--require-ci-verifiable`: every round names a `git_revision` (a Capture-only round is valid but not CI-checkable). `--require-current-plan`: the plan as it stands passes the layout check and is fresh against the latest converged round under the freshness rule above; there must be a converged round.

`--all` is the CI entry point and the whole contribution policy in one flag: every `agent-plans/*.review/` line under the repository root verifies structurally, and a line whose latest verdict is `converged` is a plan the tree claims as reviewed and must also pass the three `--require-*` checks. Each line is judged by a fresh invocation of the same script, so the per-line checks have one implementation. It takes no target and combines with no other flag.

`--assess` prints one row per round — verdict, new findings, blocking findings, premise failures (`rejected` transitions), open findings after the round, and the recorded `assessment` (`-` for a `/1` round) — and never fails verification. It is the derivable part of the `PROCESS.md` convergence assessment; the rest is read by hand.

The layout check is the `PROCESS.md` plan-layout rule: exactly one `## Review history` H2, last in the file; no line above it and no checklist line anywhere matching the residue lexicon (`REVIEW_RESIDUE_LEXICON` at the top of the verifier). The heading and the expression that finds it live in `scripts/lib/plan-review-content.sh`, shared with `review-content/2`.

Every record string is data. There is no `eval`, no command substitution over record content, paths are constrained to repository-relative locations before they reach `git`, and revisions are accepted only as full hex ids.

## Add-round

```text
scripts/plan-review-add-round.sh --plan <agent-plans/plan.md> --candidate <body.json>
    --git-revision <full 40-hex id> [--project-capture <tree:...>]
```

Add-round is trusted operator-side repository tooling, not an engine operation. It verifies the existing line, refuses a candidate that asserts an owned field or a `reviewer.waking`, attaches `schema`/`process` when the candidate omits them, refuses a `/1` candidate on a `/2` line, attaches the next round number, the prior file's hash, the reviewed snapshot, and the two plan hashes re-derived from the plan bytes **at the named revision** (the review-content hash under the round's schema's definition), serializes once under the frozen convention, hashes the bytes, creates `<NNNN>-<hash>.json` without ever overwriting, and re-runs the full verifier. A round that fails verification is removed again.

Only Git-addressable rounds can be finalized today. `--git-revision` is required and is never inferred from `HEAD` — a clean worktree after the review is not proof that `HEAD` is what was reviewed. `--project-capture` may be attached only beside a proposed revision that a pristine re-capture proves: the revision is checked out into a fresh detached worktree, `giwri --json capture` runs there (`GIWRI_BIN` names the binary), and the printed `tree:` must equal the proposed identity; a mismatch refuses the invocation, naming both trees, and creates nothing. Waking-backed finalization (`reviewer.waking`, retrieval of the recorded round slot through file-or-tree Publish) is the GIWRI-native phase of the plan and is refused here.

## Trusted verifier in CI

The repository under review is review **data**. It must not be able to redefine the checker that declares its own review valid in the same untrusted change. The rule, from the plan's trust-boundary section:

- Review verification runs in its own workflow, `.github/workflows/plan-review.yml`, on the `pull_request_target` event, so the workflow definition that runs is the base branch's, not the PR head's. The existing quality job runs on `pull_request` and executes the PR head's workflow file, which is exactly the shape this job must not have.
- The job checks out the base branch as the trusted tree (`persist-credentials: false`), then checks out the PR head **into a subdirectory as data only** — `persist-credentials: false`, no submodules, no LFS — and runs the **base-branch** verifier over it with `GIWRI_REPO_ROOT` pointing at that subdirectory. Nothing from the PR head is executed: not its scripts, not its workflow, not any cache, artifact, or generated tooling it could influence.
- `permissions: contents: read`; third-party Actions are pinned to immutable revision ids, never mutable tags; the job runs on a GitHub-hosted runner because it checks out untrusted content.
- Every checked-in review directory must verify structurally. A plan whose latest round is `converged` is being claimed as reviewed and must additionally pass `--require-converged --require-ci-verifiable --require-current-plan`. That is exactly `scripts/verify-plan-review.sh --all`, which the job runs after the verifier's and add-round's own challenge suites, so a verifier that has stopped recognizing its targets cannot pass anything.
- **Bootstrap.** A PR that changes `PROCESS.md`, the schema, the verifier, or this workflow is validated under the previously trusted base-branch version. Once merged it becomes the trusted version for later changes. A candidate change therefore cannot lower its own review gate, and a new `schema`/`process` value is refused by the old verifier rather than misread — the pair identifies the contract strongly enough that an old verifier never silently interprets a new one.
- `push` to `main` runs the same job over the trusted tree itself, so the base branch never carries a review directory it cannot verify.

The same rule applies to the GIWRI-native form: the reviewer Runtime image carries the review harness, and the review Summon invokes that harness, never an executable out of the reviewed `/repo` merely because the project contains one.

## Directions recorded for later milestones

These are documented directions with the plan's recommendation and reason, not syntax. Nothing here is implemented, and none of it changes what `plan-review-round/1` or `plan-review-round/2` means.

### Typed Ritual arguments and `max_review_rounds`

The automated ceiling of 10 rounds (`PROCESS.md`, "Convergence and automated budget") is today a fixed number. Its intended home is a typed Ritual argument — `max_review_rounds`, positive integer, tentative default `10` — alongside `plan`, `review_prompt`, `reviewer`, and `workers`, resolved into the GraphInstance's effective configuration rather than smuggled into Runtime `env`. The separate Ritual-arguments plan must settle argument identity, defaults, normalization, control predicates, binding into Summons, reuse/fault-locus effects, and secret exclusions before this workflow relies on that surface. Until then the fixed configuration is a placeholder, not the desired ergonomics.

### Cyclic/revenant slot references belong to M8

A revenant review Activation must consume the whole `.review/` directory of finalized rounds and the exact immutable project state as explicit immutable inputs. The authored syntax by which a cyclic Summon refers to output slots or values produced on prior visits is **not** defined by this workflow: M8 owns it, together with bounded recurrence and Vigils, and must make the causal predecessor explicit while preserving the prohibition on ambient producer-name/path/"latest" discovery. This workflow requires only the semantics — exact immutable predecessor values, acyclic artifact causality under recurring control — and deliberately invents no syntax ahead of that design.

### Schema-revision candidates for `plan-review-round/3`

`plan-review-round/2` carries the convergence assessment and the reviewer tier. Four process elements still have no field in either record (`PROCESS.md`, closing table). The candidates, each with the plan's recommendation:

1. **`response` object on closing/reopening transitions** — `{ "options": [..], "chosen": <index or label>, "reason": "..." }`, carrying the between-rounds options-and-reason requirement; the verifier would check presence and non-emptiness for `resolved`/`rejected`/`deferred`, nothing about quality. Recommended over a separate fold-record file family (a second linked artifact for little gain) and over prose in the revision note (what exists today, and what did not work), because it keeps one immutable artifact family and lets the verifier's structural checks extend without a second file format. Deliberately not frozen in `plan-review-round/1` or `/2`: the shape should be fixed only after the requirement has been run in prose.
2. **`introduced_by` on a finding** — the `previous_round_hash` of the fold that introduced the cited text, making second-order share derivable. Deferred to the same revision as `response`, for the same reason.
3. **`resolution: spike` on a question**, with a pointer to the spike slice in the plan — giving a spike proposal a place in the record instead of a `question` with prose `context`.
4. **A per-claim result shape for verification rounds** (`PROCESS.md`, "Verification round") — each claim the brief named, with a result of held, did not hold, or could not determine, and how it was checked. Today the results go in `notes` and a claim that did not hold becomes a `reopened` transition or a finding. The likelier shape is a distinct round kind rather than a third `verdict` value, because a verification round decides whether the evidence a prior round rested on is real, not whether the plan converges; a claim that did not hold still reopens a finding by id through the existing `reopened` transition. Not frozen for the same reason as `response`.

### Optional spike-approval Vigil (M8 input)

Vigils do not exist yet; the operator is the Vigil until M8. The spike branch in `PROCESS.md` is the natural first use of a Vigil that is *optional* rather than budget-triggered: the loop pauses, presents the spike proposal and the assessment that motivated it, and resumes with the spike's output bound as an ordinary immutable input to the revenant review — or continues without a spike if the Vigil declines. M8's Vigil design should carry this optional-branch use case alongside the budget-exhausted mandatory one. The authored form — a Summon that runs the spike as a Waking whose harvested output is bound into the next review visit — is the revenant-input problem above and is not designed here.

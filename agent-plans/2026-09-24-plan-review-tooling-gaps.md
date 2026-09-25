# Plan: plan-review tooling gaps — a freshness hash that ignores the history and the lifecycle header lines, dot-leading evidence paths, and an assessment and a reviewer tier in `plan-review-round/1`

**Date:** 2026-09-24
**Status:** Complete
**Scope:** Close four gaps that surfaced when the plan-review process was run in earnest on a corpbook plan, with one record format and one review-content hash. First, the plan freshness fingerprint covers the plan's strippable review-history section, so recording a converged review in that section invalidates the same review; the fingerprint now covers only the plan above that section. Second, the fingerprint covers the lifecycle header lines a tracker writes after review (`**Approved:**`, `**Branch:**`), so approving a plan makes it stale; the fingerprint now drops those lines. Third, the repository-path pattern refuses dot-leading segments such as `.github/`; the pattern now allows them while it still refuses traversal, absolute paths, empty segments, and a leading dash. Fourth, the record carries neither the convergence assessment nor a reviewer tier; `plan-review-round/1` now requires both as closed enums. The maintainer decided on 2026-09-24 to change `plan-review-round/1` in place rather than to add a second identifier, because four round files exist in total and re-recording them costs less than carrying two formats.
**Consumes:** `workflows/plan-review/PROCESS.md` (`plan-review/1`); `workflows/plan-review/round.schema.json` (`plan-review-round/1`); `workflows/plan-review/README.md`; `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (the 2026-09-20 revision of the convergence vocabulary), §3.4 (plan identity and review freshness), §3.5 (trusted tooling boundary), §12 (non-goals); `docs/engineering-rules.md` (checks need evidence that they bite); `AGENTS.md` (planning, plan review, shared invariants).
**Unblocks:** consumers that need the assessment and a tier without parsing prose (corpbook's plan tracker, branch `fix/tracker-reads-ritual-rounds`); reviewers citing workflow and dot-directory files with mechanically checked `source` evidence; recording a converged review in the plan, and approving it, without invalidating it.
**Does not implement:** the other schema-revision candidates recorded in the README (`response` on transitions, `introduced_by` on findings, `resolution: spike` on questions, a per-claim result shape for verification rounds); a new process identifier; any Rust or engine change; any change to the round-file hash, the serialization convention, the finding lifecycle, or the verdict rule; record versioning machinery; the corpbook tracker change and the corpbook re-recording themselves (§4 and §2.5 state what they must do).

## 0. The maintainer's decision of 2026-09-24

The first implementation of this plan added a second record identifier, `plan-review-round/2`, beside a frozen `plan-review-round/1`, with a second review-content definition and a rule that a review line moves from `/1` to `/2` and never back. The maintainer then collapsed that design to one format.

The reason is the size of the corpus. Four round files exist anywhere: `agent-plans/2026-09-23-plan-tracker-registry-image.review/` on corpbook branch `feat/plan-tracker-image`. No round file exists on corpbook `main`, on any other corpbook branch, or in this repository. Re-recording four files is cheaper than keeping two validators, two hash definitions, a line rule between them, and a dual reader in every consumer. Record versioning returns when a real corpus exists that needs a migration.

The decision:

- One identifier pair: `schema: "plan-review-round/1"`, `process: "plan-review/1"`. Its content is what the `/2` design defined: a required `assessment`, a required `reviewer.tier`, and the widened path pattern.
- One review-content hash, the definition that excludes `## Review history`. Freshness compares the recorded value with the current plan's value directly.
- The four corpbook rounds are re-recorded in the single format (§2.5). No `plan-review-round/2` identifier exists anywhere afterwards.

The dual-format design is kept under § Alternatives considered.

## 1. Why

### 1.1 Recording a converged review invalidates it

`PROCESS.md` makes the review-history section the one strippable part of a plan: the executor reads the plan with that section cut off, and everything a reviewer or a fold says about how the plan got here lives there. The freshness fingerprint (`plan.review_content_hash`, computed in `scripts/lib/plan-review-content.sh`) ignored only three pieces of execution bookkeeping — the `**Status:**` value, the checklist marker, and the `_(deferred)_` marker — and hashed the review-history section with everything else.

Observed on corpbook `agent-plans/2026-09-23-plan-tracker-registry-image.md`: after the line converged, the coordinator appended an entry for the converged round under the review-history heading and changed `**Status:**` to `Ready for Approval`. `verify-plan-review.sh --require-current-plan` then failed with "the current plan's review-content hash sha256:… is not the sha256:… reviewed". Reverting only the Status line did not help; restoring the file and changing only Status passed.

Reproduced on this branch's tooling in a fixture repository: one plan, one converged round finalized by `plan-review-add-round.sh`, then a Status change plus an appended `### ` entry under the review-history heading. The verifier answered:

```text
verify-plan-review: agent-plans/2026-01-01-p.md: --require-current-plan: the current plan's
review-content hash sha256:b47a56d9… is not the sha256:9777fab3… reviewed by converged
round N; substantive content changed after review
```

The process says the section is strippable; the tooling said it is substance. The tooling was wrong.

### 1.2 Approving a plan invalidates its review

corpbook's tracker approves a plan by writing an `**Approved:**` line into the plan header, and a plan header may carry a `**Branch:**` line that changes when the work moves. Both lines sit above the review history. The fingerprint normalized the `**Status:**` value and nothing else in the header, so the approval itself made the plan stale: `--require-current-plan`, and therefore `--all`, reported every approved plan as changed after review. corpbook's tracker plan already records this effect ("Its own `**Approved:**` line sits above the review history, so the plan it approved never matches the reviewed content again"). §2.1 states the test that confirms it on this tooling.

corpbook's approval canonical form excludes exactly the lifecycle lines the tracker writes (`Status:`, `Branch:`, `Approved:`, and `Reviewed:`, which the layout rule forbids anyway). The review-content hash should not disagree with it about which lines are lifecycle.

### 1.3 Evidence cannot cite a dot-leading path

`$defs.repository_path` in `round.schema.json` was

```text
^(?!(.*/)?\.\.?(/|$))[A-Za-z0-9_][A-Za-z0-9_.-]*(/[A-Za-z0-9_.-]+)*$
```

The first character class excludes `.`, so `.github/workflows/ci.yml` was refused, while `docs/.hidden` (a dot-leading segment that is not first) was already accepted. The negative lookahead already refuses `.` and `..` segments anywhere. The first-character exclusion therefore added no safety over the lookahead and the leading-dash exclusion; it only forced reviewers to cite workflow files with the weaker `command` evidence. The shell guard `is_repository_relative` in `scripts/verify-plan-review.sh` repeated the same first-character class.

### 1.4 The record carries neither the assessment nor a tier

Round step 11 requires a convergence assessment that recommends exactly one next step. The record had no field for it, so the assessment lived in prose in the review-history section, and corpbook's tracker (`plan-tracker/src/review-line.ts`) states that it "does not parse" that prose and falls back on the plan header to learn that a line is blocked. The record also carried no reviewer tier; the tracker derives one from an operator-maintained environment map (`plan-tracker/src/review-tier.ts`, values `high | mid`). Both belong in the record as closed vocabularies.

## 2. Design

### 2.1 One review-content hash

`scripts/lib/plan-review-content.sh` holds one definition of `plan.review_content_hash`. It hashes the lines the executor reads, after normalizing the lines that change during execution and approval:

1. Take every line above the first `## Review history` heading. The heading is detected by one expression (`grep -nxE` over the heading text followed by optional trailing whitespace), and the layout check calls the same function, so the two agree about where the section starts. The layout check guarantees exactly one such heading and no H2 after it.
2. Normalize each line:
   - a `**Status:** ` line keeps its label and loses its value;
   - a line that starts with `**Approved:**` or `**Branch:**` is removed;
   - a checklist marker `- [x]` becomes `- [ ]`;
   - the exact `_(deferred)_` marker on a checklist line is removed.
3. Remove trailing blank (whitespace-only) lines.
4. Hash the result with SHA-256.

A plan without the heading hashes whole after steps 2 to 4; the layout check refuses such a plan wherever freshness is consulted.

**Freshness.** `--require-current-plan` computes this hash for the current plan and compares it with the `plan.review_content_hash` the latest converged round recorded. A Capture-only round is compared the same way; its recorded value has the same meaning.

**Stage 6.** For each Git-addressable round, the verifier re-derives the hash from the plan blob at the reviewed revision under the same definition and compares it with the recorded value.

**The lifecycle lines.** The removed set is `Approved` and `Branch`. `Status` keeps its line and loses its value, as before. `Reviewed:` is not in the set, because the layout check already refuses it as review residue; a plan that carries it never reaches the freshness comparison. The line is removed rather than value-normalized, because the tracker adds an `**Approved:**` line after review; a value normalization would still see a new line. Any text on a removed line is invisible to freshness. The set is therefore the two lines a tracker writes and nothing wider; a line that only contains `**Approved:**` later in its text stays substance.

**Confirmed before the fix.** On 2026-09-24 a fixture plan gained an `**Approved:** …` header line and a Status change. Under the previous `review-content/2` definition its hash changed (`c9df4bd3…` to `0ac999f1…`), so `--require-current-plan` would report the approved plan as stale. The Step 10 cases were red against the previous library for the same reason.

### 2.2 Dot-leading segments are allowed

The pattern for `$defs.repository_path` is

```text
^(?!(.*/)?\.\.?(/|$))[A-Za-z0-9_.][A-Za-z0-9_.-]*(/[A-Za-z0-9_.-]+)*$
```

— the old pattern with `.` added to the first character class. What it still refuses, and why each refusal matters:

| input | refused by | why it must stay refused |
| --- | --- | --- |
| `..`, `../x`, `a/../b`, `a/..` | the lookahead | traversal out of the reviewed tree |
| `.`, `./a`, `a/./b` | the lookahead | Git resolves `<rev>:./a` relative to the working directory, not the tree root (`gitrevisions`), so a `./` path reaching `git cat-file` would name a different file than the record claims |
| `/abs` | the first character class | absolute path |
| `a//b`, `a/`, the empty string | the `+` on later segments and the required first character | empty segment |
| `-x` | the first character class | argument-shaped path |

What it newly accepts: `.github/workflows/ci.yml`, `.gitattributes`, `.config/x`, and a first segment such as `...` or `.-x` that is a legitimate file name and not a traversal. Probed with jq 1.7 (Oniguruma, the verifier's engine) over the table above: every refusal holds and every acceptance passes. The lookahead is also valid in JavaScript, the corpbook consumer's regex engine.

The same pattern governs `plan.path` and a `command` artifact path, because all three share `$defs.repository_path`. The shell guard `is_repository_relative` uses the same first character class.

### 2.3 The record shape

```text
schema          "plan-review-round/1"
process         "plan-review/1"
assessment      another-round | question-the-decision | simplify | close-the-class | split-the-plan
                | spike-first | verify | freeze-and-execute | stop
reviewer.tier   high | mid
paths           a segment may begin with a dot, including the first
(every other field as before)
```

**`reviewed_snapshot` (at least one identity).** A snapshot names a `project_capture`, a full 40-hex `git_revision`, or both. The schema states this rule with an `anyOf` on `$defs.reviewed_snapshot`, so a consumer that reads the schema reads the rule. Before 2026-09-24 the rule lived only in a cross-field check in `plan-review-round.jq`, and the schema admitted a snapshot with both values null (corpbook PR #270 review, RRC-F1).

Nothing else changes: the round-file hash, the serialization convention, the candidate/owned-field split, the finding and transition shapes, the lifecycle, and the verdict rule are identical. Unknown fields stay refused.

**`assessment` (top-level, required).** It records the recommendation round step 11 already requires, as a closed enum whose tokens are the `PROCESS.md` vocabulary spelled in the record's kebab-case style. The verifier checks membership only and imposes no cross-field rule between `assessment` and `verdict`: `PROCESS.md` says the recommendation is advisory and the maintainer decides, and the parent plan's non-goals say the verifier never fails a history because a signal moved the wrong way. `--assess` prints an `assessment` column.

**`reviewer.tier` (required).** An asserted attribute of the reviewer, recorded beside `reported_agent` and `reported_model` and exactly as weak as they are: the reviewer, or whoever writes the candidate, states it; nothing verifies it. The values are relative to the project's own dispatch policy:

- `high` — the reviewer class the project uses when a plan needs its strongest review;
- `mid` — the project's ordinary reviewer.

A consumer may cap the asserted value with its own trust configuration; the documented rule is that the effective tier is the lower of the asserted tier and the tier the consumer's configuration grants that reviewer identity. The tier vocabulary is `high | mid`, the maintainer's decision (§6).

**Candidates.** A candidate may omit `schema` and `process`; add-round attaches the one supported pair. A candidate that states another pair is refused by the re-verification, and no file is kept.

### 2.4 The assessment vocabulary

`PROCESS.md` carries nine recommendations: the seven it listed before, plus **simplify** (driven by the `mechanism added per fold` signal) and **verify** (the next round is a verification round), with **close the class** renamed to **close the class by construction** and the rule that one clean pass stops the line. An enum in the record is closed, so all nine are frozen together.

The token for `close the class by construction` is `close-the-class`: the "by construction" wording is guidance about how to close it, not a different recommendation. The token for `stop / Vigil` is `stop`.

**The process identifier stays `plan-review/1`.** `PROCESS.md`'s own rule is that a change to the steps, the lifecycle, or the verdict rule is a new process value. None of those change.

### 2.5 Re-recording the existing rounds

The four corpbook rounds are rewritten in the new format on `feat/plan-tracker-image`. Each keeps its reviewed snapshot, findings, transitions, verdict, and reviewer identity. Each gains `reviewer.tier: "high"`, because `claude-opus-5-5` reviewed all four, and an `assessment` read from that plan's own review-history entry for the round. A round whose entry names no recommendation stops the rewrite; nothing is guessed. The review-content hash, the file hashes, the filenames, and the `previous_round_hash` chain are recomputed. The result passes this verifier with `--require-converged --require-ci-verifiable --require-current-plan`.

### 2.6 Documentation

- `PROCESS.md`: the versions table names one record shape; the tier is described as asserted and cappable; the "not carried" table lists the assessment and the tier as carried.
- `README.md`: the files table, the fields outline, the one review-content definition, the freshness rule, the candidate defaults, and the schema-revision candidates for a later record revision.
- `AGENTS.md` index line and `CONTRIBUTING.md` name the one schema file.
- The parent plan's §12 non-goal points at this plan.

## 3. Bootstrap and sequencing

The `plan-review` workflow runs the **base branch's** verifier over a pull request's tree. This change carries no round file under `agent-plans/`; its tests build fixtures in temporary repositories. Once merged, the new verifier is trusted.

A round file in the old shape (no `assessment`, no `tier`) is refused by the new verifier, and a round in the new shape is refused by the old verifier. Both are the intended fail-closed outcome: the four corpbook rounds move to the new shape together with corpbook's tracker (§4), and no other round exists.

## 4. What a consumer changes

Stated for corpbook's `plan-tracker/src/review-line.ts`, `review-tier.ts`, `review-content.ts`, and `review-freshness.ts`.

1. **Accept exactly one pair**: `(plan-review-round/1, plan-review/1)`. Every other pair stays a fault, and unknown fields stay a fault (`.strict()`).
2. **The validator** requires a top-level `assessment` from the nine-value enum, a `reviewer.tier` from `high | mid`, and uses the widened repository-path regex `^(?!(.*\/)?\.\.?(\/|$))[A-Za-z0-9_.][A-Za-z0-9_.-]*(\/[A-Za-z0-9_.-]+)*$` for `source.path`, `doc.path`, `command.artifact`, and `plan.path`.
3. **Tier**: the effective tier is the lower of the asserted `reviewer.tier` and the tier the operator configuration grants that reviewer identity. An unmapped identity stays at the floor (`mid`).
4. **Assessment** (optional use): the latest round's `assessment` may drive a `Blocked` state. The mapping is the consumer's decision; the record only supplies the value.
5. **Hash**: a consumer that re-derives `plan.review_content_hash` uses the one definition of §2.1, and compares freshness directly.

## 5. Non-goals

- No `response`, `introduced_by`, `resolution: spike`, or per-claim verification-round field. They stay candidates for a later record revision.
- No record versioning machinery: no second schema file, no per-schema hash selection, no line rule between record shapes.
- No cross-field rule between `assessment` and `verdict`, and no gate on the assessment.
- No verification of `reviewer.tier`; it is asserted metadata.
- No new process identifier.
- No change to the round-file hash, the serialization convention, the resource limits, or the trusted-verifier workflow's trust shape.

## 6. Decisions requested from the maintainer

1. Authorization to execute this plan. **Decided 2026-09-24:** the maintainer authorized this plan.
2. §2.4: fold the parent plan's 2026-09-20 vocabulary into `PROCESS.md` and freeze nine assessment values, or freeze seven. **Decided 2026-09-24:** nine.
3. §2.3: a three-level tier enum, or `high | mid`. **Decided 2026-09-24:** `high | mid`, with no third level.
4. Keep `process` at `plan-review/1`, or introduce `plan-review/2`. **Decided 2026-09-24:** `plan-review/1`, the plan's recommendation, accepted with the authorization.
5. Two record identifiers, or one. **Decided 2026-09-24:** one. The maintainer collapsed the record to a single `plan-review-round/1` format with one review-content hash, and directed that the four existing rounds be re-recorded (§0).

## 7. Implementation checklist

Steps 1 to 9 built the two-format design that § Alternatives considered describes. Steps 10 to 15 replace it with the single format of §0. The ticked items of Steps 1 to 9 record work that was done; Step 10 onwards removes the parts of it that the single format does not keep.

### Step 1 — failing tests first

Every test reads the diagnostic, not only the exit code (`docs/engineering-rules.md`). Fixtures are synthetic and built in temporary repositories; none is committed under `agent-plans/`.

`scripts/verify-plan-review.test.sh` — the freshness fingerprint:

- [x] A `/1` line converged at a Git revision; afterwards the Status value changes and a `### ` entry is appended under the review-history heading. `--require-current-plan` passes. (Red today: reproduces §1.1.)
- [x] The same line, plus one changed sentence above the review-history heading. `--require-current-plan` fails with the freshness diagnostic.
- [x] The same line, plus changed text inside one checklist item. It fails.
- [x] The same line, plus added or removed blank lines immediately above the review-history heading. It passes.
- [x] The same line, plus an H2 added after the review-history section. It fails with the layout diagnostic, not the freshness one: content cannot escape the fingerprint by moving below the cut as a new section.
- [x] Both pairs of the above repeated on a `/2` line.
- [x] A `/1` round whose recorded `review_content_hash` is the `review-content/2` value is refused at stage 6, naming `review-content/1`; a `/2` round carrying the `review-content/1` value is refused, naming `review-content/2`.
- [x] A capture-only converged `/1` round keeps today's freshness behaviour: an unchanged plan passes, a history append fails (there is no revision to re-derive from).
- [x] A mixed line whose latest converged round is `/1` and whose later rounds are `/2` `findings` rounds uses the `/1` round's revision for the comparison.
- [x] Content-library unit cases: `review-content/2` of a plan equals that of the same plan with a longer history section; the heading expression accepts trailing spaces on the heading line exactly as the layout check does; a line that carries the heading text inside a paragraph, rather than as the whole line, is not a cut.

`scripts/verify-plan-review.test.sh` — dot-leading paths:

- [x] A `/2` round with `source` evidence at `.github/workflows/ci.yml` (the fixture repository carries that file) verifies, including the quote check at the revision.
- [x] A `/2` round with `doc` evidence at a dot-leading path and a `command` artifact at a dot-leading path verifies.
- [x] A `/2` round is refused with the pattern diagnostic for each of `..`, `../x`, `a/../b`, `a/..`, `.`, `./a`, `a/./b`, `/abs`, `a//b`, `a/`, the empty string, and `-x`, one row per member.
- [x] A `/2` round accepts `...` and `.-x` as a first segment.
- [x] A `/1` round citing `.github/workflows/ci.yml` is still refused with the `/1` pattern diagnostic.

`scripts/verify-plan-review.test.sh` — `plan-review-round/2`:

- [x] A multi-round `/2` line converges; `--assess` prints the assessment of each round in a new column.
- [x] A `/2` round is refused for a missing `assessment`, an `assessment` outside the enum, a missing `reviewer.tier`, a `reviewer.tier` outside the enum, and an unknown extra field, one diagnostic per case.
- [x] The pairs `(plan-review-round/2, plan-review/2)` and `(plan-review-round/3, plan-review/1)` are refused with a diagnostic listing both supported pairs.
- [x] A line `/1`, `/1`, `/2`, `/2` verifies; a finding introduced in a `/1` round is resolved in a `/2` round.
- [x] A line `/1`, `/2`, `/1` is refused, naming both rounds; a line `/2`, `/1` is refused.
- [x] `--candidate` verifies an unlinked `/2` round.
- [x] `--all` over a tree holding one `/1` line and one mixed line reports both correctly.
- [x] Every existing case still passes unchanged. Completed 2026-09-24; one fixture moved its added checklist item from below the review-history heading into the checklist, because that section is not substance under `review-content/2`.

`scripts/plan-review-add-round.test.sh`:

- [x] A candidate without `schema`/`process` becomes a `/2` round with `process` `plan-review/1` and a `review-content/2` hash.
- [x] A `/2` candidate becomes a `/2` round; a `/1` candidate on a new line becomes a `/1` round with a `review-content/1` hash.
- [x] A `/1` candidate on a line whose latest round is `/1` is accepted; on a line whose latest round is `/2` it is refused and no file is created.
- [x] A candidate stating `/2` but missing `assessment` is refused by the re-verification, and no file is kept.
- [x] `reviewer.tier` in a candidate is accepted and is not an owned field.

### Step 2 — the content library

- [x] Move the review-history heading expression into `scripts/lib/plan-review-content.sh` as the one definition; the verifier's layout check calls it.
- [x] Add `review-content/2` beside `review-content/1`, and a single entry point that takes the definition as an argument; keep the existing function names as the `/1` path so no caller changes meaning silently.

### Step 3 — the schema

- [x] Add `workflows/plan-review/round.v2.schema.json`: `/1`'s definitions plus `assessment`, `reviewer.tier`, and the widened `repository_path`, using only the keywords the jq subset validator supports.
- [x] Leave `workflows/plan-review/round.schema.json` byte-identical.

### Step 4 — the one parse

- [x] `scripts/lib/plan-review-round.jq` selects the schema by the body's pair from the slurped set, refuses an unsupported pair listing the supported ones, and emits `schema`, `assessment`, and `tier` in the `meta` record.

### Step 5 — the verifier

- [x] Pass both schemas to the jq program; read the widened `meta` record.
- [x] Stage 6 re-derives the plan hash under the round's own definition.
- [x] Add the no-move-back line rule.
- [x] Apply the §2.1 freshness rule in `--require-current-plan`.
- [x] Widen `is_repository_relative`'s first character class; keep the `.` and `..` segment refusals.
- [x] Add the assessment column to `--assess`.
- [x] Update the usage header.

### Step 6 — add-round

- [x] Default an omitted `schema`/`process` to `plan-review-round/2` + `plan-review/1`.
- [x] Derive the plan hash under the definition of the round's schema.
- [x] Refuse a `/1` candidate on a line whose latest round is `/2`, before anything is created.
- [x] Update the usage header.

### Step 7 — documentation

- [x] `PROCESS.md`: fold the parent plan's 2026-09-20 vocabulary (§2.4); versions table; line rules; assessment and tier recorded in `/2`; tier asserted and cappable; the "not carried" table.
- [x] `README.md`: files table, `/2` fields, both review-content definitions and the freshness rule, candidate defaults, candidates renamed to `plan-review-round/3` with the verification-round per-claim shape added.
- [x] `AGENTS.md` index line and `CONTRIBUTING.md` name both schema files.
- [x] The parent plan's §12 `/2` non-goal points at this plan.

### Step 8 — CI

- [x] Add `scripts/plan-review-add-round.test.sh` beside the verifier's suite in `.github/workflows/plan-review.yml`; today no gate runs it.

### Step 9 — validation

- [x] Run `bash scripts/verify-plan-review.test.sh` and `bash scripts/plan-review-add-round.test.sh`; both pass.
- [x] Run `bash scripts/verify-plan-review.sh --all` over this tree; it passes.
- [x] Run `bash scripts/agent-instructions-check.test.sh`, `bash scripts/agent-instructions-check.sh`, `bash scripts/rules-check.test.sh`, and `bash scripts/rules-check.sh`; all pass.
- [x] Run `shellcheck` over every changed shell file where it is installed. Completed 2026-09-24: `shellcheck` is not installed on this host, so it did not run.
- [x] Confirm no Rust file changed; if one did, stop and update this plan's scope before running the Rust gate.

### Step 10 — single format: failing tests first

`scripts/verify-plan-review.test.sh`:

- [x] Every fixture round carries `assessment` and `reviewer.tier` under `plan-review-round/1`, and records the one review-content hash.
- [x] Delete the cases that exist only for two formats: the cross-definition refusals, the Capture-only `/1` freshness exception, the mixed-line cases, the no-move-back cases, the per-schema definition lookups, and the refusal that lists two supported pairs.
- [x] The history case: a converged line gains a Status change and a history entry, and `--require-current-plan` passes; a changed sentence, a changed checklist item, and an H2 after the history each fail with their own diagnostic; added or removed blank lines above the heading pass.
- [x] A Capture-only converged line is fresh while only its history grows, and stale after a changed sentence.
- [x] The lifecycle header lines: after convergence, the current plan gains `**Approved:** …` and `**Branch:** …` lines, and `--require-current-plan` passes; `--all` reports the line as claimed. A changed `**Scope:**` line fails. (Red before Step 11: confirms §1.2.)
- [x] Content-library cases: the hash ignores the history section, trailing spaces on the heading, blank lines above the heading, the three bookkeeping normalizations, and `**Approved:**` and `**Branch:**` lines; it does not ignore a `**Scope:**` line or an `**Approved:**` text that does not start a line.
- [x] Dot-leading paths: `.github/workflows/ci.yml`, a dot-leading `doc` path, a dot-leading `command` artifact, `...`, and `.-x` verify; the twelve refused members of §2.2 each fail with the pattern diagnostic.
- [x] The assessment enum and the tier enum: a missing `assessment`, a value outside each enum, a missing `reviewer.tier`, and `reviewer.tier` `mid` each give their own result; `--assess` prints each round's assessment.
- [x] Strict fields: an unknown top-level field and an unknown `reviewer` field are refused.
- [x] The pair: `(plan-review-round/2, plan-review/1)` and `(plan-review-round/1, plan-review/2)` are refused, and the diagnostic names the one supported pair.

`scripts/plan-review-add-round.test.sh`:

- [x] Every candidate carries `assessment` and `reviewer.tier`.
- [x] A candidate without `schema`/`process` becomes a `plan-review-round/1` round under `plan-review/1`, carrying the one review-content hash of the reviewed bytes, the candidate's tier, and its assessment.
- [x] A candidate stating `plan-review-round/2` is refused by the re-verification, and no file is kept.
- [x] A candidate missing `assessment` is refused by the re-verification, and no file is kept.
- [x] Delete the `/1`-after-`/2` case.

### Step 11 — the content library

- [x] Keep one review-content definition in `scripts/lib/plan-review-content.sh`: the lines above the heading, normalized, with `**Approved:**` and `**Branch:**` lines removed and trailing blank lines removed. Remove `plan_review_content_definition` and `plan_review_review_content_hash_under`.

### Step 12 — the schema and the parse

- [x] Fold `round.v2.schema.json` into `round.schema.json` under the `plan-review-round/1` identifier, and delete `round.v2.schema.json`.
- [x] `scripts/lib/plan-review-round.jq` validates against the one schema, refuses any other pair naming the one supported pair, and emits `assessment` and `tier` in the `meta` record.

### Step 13 — the verifier and add-round

- [x] The verifier reads one schema, re-derives the one hash at stage 6, compares freshness directly, and drops the no-move-back rule.
- [x] Add-round derives the one hash, attaches the one pair when a candidate omits it, and drops the no-move-back refusal.
- [x] Update both usage headers.

### Step 14 — documentation

- [x] `PROCESS.md`, `README.md`, `AGENTS.md`, `CONTRIBUTING.md`, and the parent plan's §12 non-goal describe one record shape and one review-content hash, and name no `plan-review-round/2`.

### Step 15 — validation

- [x] Reproduce §1.1 end to end in a throwaway repository with add-round: a history entry appended after a converged round keeps `--require-current-plan` green; a substantive edit turns it red. Completed 2026-09-24: the history append verified with exit 0, and the edit failed with the freshness diagnostic.
- [x] With no global Git identity (`GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1`), run `agent-instructions-check.sh`, `agent-instructions-check.test.sh`, `alias-check.test.sh`, `rules-check.sh`, `rules-check.test.sh`, `ci-classify.test.sh`, `verify-plan-review.test.sh`, `plan-review-add-round.test.sh`, and `verify-plan-review.sh --all`; all pass. Completed 2026-09-24: all pass; `--all` finds no review line in this tree.
- [x] Confirm no Rust file changed.

### Step 16 — the schema states the snapshot rule

- [x] Failing test first: the both-null case in `verify-plan-review.test.sh` expects the schema's `anyOf` diagnostic, and a line whose snapshots name both a capture and a revision verifies with `--require-ci-verifiable`.
- [x] `round.schema.json`: `$defs.reviewed_snapshot` carries `anyOf` over a string `project_capture` and a string `git_revision`.
- [x] `plan-review-round.jq`: the subset validator understands `anyOf`; the cross-field check for a both-null snapshot is removed, because the schema now states it.
- [x] Run the Step 15 checks again; all pass.

## Alternatives considered

### Two record identifiers (the design of Steps 1 to 9)

The first design kept `plan-review-round/1` frozen and added `plan-review-round/2` with the assessment, the tier, the widened path pattern, and a second review-content definition. Each record's hash meant the definition its schema named: `review-content/1` hashed the whole plan after the three bookkeeping normalizations, and `review-content/2` hashed the plan above the history heading. Freshness was always judged under `review-content/2`. For a `/1` round that named a revision, both sides were re-derived under `/2`: the plan blob at the reviewed revision and the current plan. A Capture-only `/1` round had no blob, so its recorded `/1` value was compared as written. A review line could move from `/1` to `/2` at a round boundary and never back, add-round defaulted new candidates to `/2`, and a candidate could still state `/1` so that a consumer that could not yet read `/2` kept working.

The reasoning was that a record's field keeps exactly the meaning its identifier gave it when it was written, which is what an immutable fact requires, and that freshness is a derived projection, so computing it under the current definition changes no record. It also fixed every existing converged `/1` line without a new review round. The cost was two validators, two hash definitions, a selection rule, a line rule, and a dual reader in every consumer, all carried indefinitely. With four rounds in existence, the maintainer judged that cost larger than re-recording the four files, and chose one format (§0). The design becomes the right one again when a corpus exists that cannot be re-recorded.

### Accept both hash values for one identifier

A record could carry either definition's value and the verifier would accept a match against either. A field would then no longer name one value, and a reader could not tell which definition produced it without trying both. Rejected in both the two-format and the single-format design.

### Keep the first-character path restriction and add a dedicated evidence kind for dot-directories

It adds a second path law for no safety gain, since the lookahead already carries the safety.

### Normalize the value of `**Approved:**` and `**Branch:**` rather than remove the line

This mirrors the `**Status:**` treatment. The tracker adds the `**Approved:**` line after review, so the reviewed plan has no such line and a value normalization still differs by one line. Removing the line is the only form that makes an approval leave freshness intact.

## Review history

No review rounds yet.

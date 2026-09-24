# Plan: plan-review tooling gaps — a freshness hash that ignores the history, dot-leading evidence paths, and a `plan-review-round/2` record with an assessment and a reviewer tier

**Date:** 2026-09-24
**Status:** Complete
**Scope:** Close three gaps that surfaced when the plan-review process was run in earnest on a corpbook plan. First, the plan freshness fingerprint covers the plan's strippable review-history section, so recording a converged review in that section invalidates the same review; the fingerprint becomes versioned by record schema, and freshness is always judged under the definition that excludes what `PROCESS.md` calls strippable, re-derived from immutable reviewed bytes for records written under the old definition. Second, the repository-path pattern refuses dot-leading segments such as `.github/`; a new record revision widens it while still refusing traversal, absolute paths, and empty segments. Third, a new record identifier, `plan-review-round/2`, carries the convergence assessment as a closed enum and an asserted reviewer tier as a closed enum, so consumers stop reading prose; `plan-review-round/1` stays frozen, valid, and verifiable forever, and a review line may move from `/1` to `/2` at a round boundary and never back.
**Consumes:** `workflows/plan-review/PROCESS.md` (`plan-review/1`); `workflows/plan-review/round.schema.json` (`plan-review-round/1`); `workflows/plan-review/README.md`; `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (the 2026-09-20 revision of the convergence vocabulary), §3.4 (plan identity and review freshness), §3.5 (trusted tooling boundary), §12 (non-goals); `docs/engineering-rules.md` (checks need evidence that they bite); `AGENTS.md` (planning, plan review, shared invariants).
**Unblocks:** consumers that need the assessment and a tier without parsing prose (corpbook's plan tracker, branch `fix/tracker-reads-ritual-rounds`); reviewers citing workflow and dot-directory files with mechanically checked `source` evidence; recording a converged review in the plan without invalidating it.
**Does not implement:** the other schema-revision candidates recorded in the README (`response` on transitions, `introduced_by` on findings, `resolution: spike` on questions, a per-claim result shape for verification rounds); a new process identifier; any Rust or engine change; any change to the round-file hash, the serialization convention, the finding lifecycle, or the verdict rule; the corpbook tracker change itself (§4 states what it must do).

## 1. Why

### 1.1 Recording a converged review invalidates it

`PROCESS.md` makes the review-history section the one strippable part of a plan: the executor reads the plan with that section cut off, and everything a reviewer or a fold says about how the plan got here lives there. The freshness fingerprint (`plan.review_content_hash`, computed by `plan_review_normalize` in `scripts/lib/plan-review-content.sh`) ignores only three pieces of execution bookkeeping — the `**Status:**` value, the checklist marker, and the `_(deferred)_` marker — and hashes the review-history section with everything else.

Observed on corpbook `agent-plans/2026-09-23-plan-tracker-registry-image.md`: after the line converged, the coordinator appended an entry for the converged round under the review-history heading and changed `**Status:**` to `Ready for Approval`. `verify-plan-review.sh --require-current-plan` then failed with "the current plan's review-content hash sha256:… is not the sha256:… reviewed". Reverting only the Status line did not help; restoring the file and changing only Status passed.

Reproduced on this branch's tooling in a fixture repository: one plan, one converged round finalized by `plan-review-add-round.sh`, then a Status change plus an appended `### ` entry under the review-history heading. The verifier answers:

```text
verify-plan-review: agent-plans/2026-01-01-p.md: --require-current-plan: the current plan's
review-content hash sha256:b47a56d9… is not the sha256:9777fab3… reviewed by converged
round N; substantive content changed after review
```

The process says the section is strippable; the tooling says it is substance. The tooling is wrong.

### 1.2 Evidence cannot cite a dot-leading path

`$defs.repository_path` in `round.schema.json` is

```text
^(?!(.*/)?\.\.?(/|$))[A-Za-z0-9_][A-Za-z0-9_.-]*(/[A-Za-z0-9_.-]+)*$
```

The first character class excludes `.`, so `.github/workflows/ci.yml` is refused, while `docs/.hidden` (a dot-leading segment that is not first) is already accepted. The negative lookahead already refuses `.` and `..` segments anywhere. The first-character exclusion therefore adds no safety over the lookahead and the leading-dash exclusion; it only forces reviewers to cite workflow files with the weaker `command` evidence. The shell guard `is_repository_relative` in `scripts/verify-plan-review.sh` repeats the same first-character class.

### 1.3 The record carries neither the assessment nor a tier

Round step 11 requires a convergence assessment that recommends exactly one next step. `plan-review-round/1` has no field for it, so the assessment lives in prose in the review-history section, and corpbook's tracker (`plan-tracker/src/review-line.ts`) states that it "does not parse" that prose and falls back on the plan header to learn that a line is blocked. The record also carries no reviewer tier; the tracker derives one from an operator-maintained environment map (`plan-tracker/src/review-tier.ts`, values `high | mid`). Both belong in the record as closed vocabularies. The tracker refuses any schema/process pair other than `plan-review-round/1` + `plan-review/1` and any unknown field (`roundFileSchema` is `.strict()`), so adding fields to `/1` would break it; they need a new identifier.

## 2. Design

Each decision states the options, the recommendation, and its reason, as `PROCESS.md` asks of a fold.

### 2.1 The freshness fingerprint is versioned by record schema

Two definitions exist, each named once in `scripts/lib/plan-review-content.sh`:

| definition | used by records of | what it hashes |
| --- | --- | --- |
| `review-content/1` | `plan-review-round/1` | the whole plan after the three bookkeeping normalizations (today's `plan_review_normalize`) |
| `review-content/2` | `plan-review-round/2` | the plan **above** the review-history heading, with trailing blank lines removed, after the same three bookkeeping normalizations |

**The rule the freshness check applies.** `--require-current-plan` always judges freshness under `review-content/2`, which is exactly what `PROCESS.md` says the executor reads:

- latest converged round is `/2`: compare `review-content/2` of the current plan with the recorded `plan.review_content_hash`;
- latest converged round is `/1` and names a `git_revision`: compute `review-content/2` of the plan blob at that revision and compare it with `review-content/2` of the current plan. Stage 6 has already proved the recorded `/1` value against the same blob under `review-content/1`, so the comparison is anchored in the immutable record through the reviewed bytes;
- latest converged round is `/1` and names only a `project_capture`: there is no blob to re-derive from, so the check compares `review-content/1` values exactly as today. Add-round cannot produce such a round, so this preserves today's behaviour rather than extending it.

**Stage 6 checks each record against its own definition.** A `/1` round's recorded hash is re-derived under `review-content/1` and a `/2` round's under `review-content/2`. The two are never interchangeable within one identifier: a `/1` record carrying a `review-content/2` value is refused.

**The cut.** The heading is detected by the same expression the layout check uses today (`grep -nxE` over `REVIEW_HISTORY_HEADING` followed by optional trailing whitespace). That expression moves from `verify-plan-review.sh` into the content library, and both the layout check and `review-content/2` call it, so the two cannot disagree about where the section starts. The layout check already guarantees exactly one such heading and no H2 after it, so "from the heading to the end of the file" is the section and nothing else. Everything below the heading is, by the layout rule, material the executor never reads; the fingerprint covers exactly what the executor reads. Trailing blank lines above the heading are removed so that the spacing before the section is not substance. A plan without the heading hashes whole; the layout check refuses such a plan at every point where freshness is consulted.

**`review-content/2` is strictly more permissive than `review-content/1`, and only by the strippable section.** The heading line is neither a Status line nor a checklist line, so the bookkeeping normalization never moves it; the `/2` hash is therefore a function of the `/1`-normalized text. Two plans equal under `/1` are equal under `/2`. Two plans equal under `/2` differ at most below the heading or in trailing blank lines above it.

Options considered:

1. **Version the definition by record schema and re-derive `/2` freshness for `/1` records from the reviewed revision** (recommended). A record's field keeps exactly the meaning its identifier gave it when it was written, which is what an immutable fact requires. Freshness is a derived projection over immutable facts (the reviewed bytes and the current plan), so computing it under the current definition changes no record; this is the "mutable-looking state is a derived projection" rule from `AGENTS.md`. It also fixes every existing converged `/1` line at once — including the corpbook line that exposed the gap — without a new review round.
2. **Accept both forms for `/1`.** New `/1` records could carry either definition's value and the verifier would accept a match against either. A `/1` field would then no longer name one value, and a reader could not tell which definition produced it without trying both: that is the silent reinterpretation the version pair exists to prevent. It also does not help existing converged `/1` lines, whose recorded `/1` value cannot equal a `/2` hash of anything.
3. **Change `review-content/1` in place.** Every committed `/1` round would fail stage 6 on its next verification. Refused outright.

### 2.2 Dot-leading segments are allowed in `/2` only

The `/2` pattern for `$defs.repository_path` is

```text
^(?!(.*/)?\.\.?(/|$))[A-Za-z0-9_.][A-Za-z0-9_.-]*(/[A-Za-z0-9_.-]+)*$
```

— the `/1` pattern with `.` added to the first character class. What it still refuses, and why each refusal matters:

| input | refused by | why it must stay refused |
| --- | --- | --- |
| `..`, `../x`, `a/../b`, `a/..` | the lookahead | traversal out of the reviewed tree |
| `.`, `./a`, `a/./b` | the lookahead | Git resolves `<rev>:./a` relative to the working directory, not the tree root (`gitrevisions`), so a `./` path reaching `git cat-file` would name a different file than the record claims |
| `/abs` | the first character class | absolute path |
| `a//b`, `a/`, the empty string | the `+` on later segments and the required first character | empty segment |
| `-x` | the first character class | argument-shaped path |

What it newly accepts: `.github/workflows/ci.yml`, `.gitattributes`, `.config/x`, and a first segment such as `...` or `.-x` that is a legitimate file name and not a traversal. Probed with jq 1.7 (Oniguruma, the verifier's engine) over the table above: every refusal holds and every acceptance passes. The lookahead is also valid in JavaScript, the corpbook consumer's regex engine.

The same pattern governs `plan.path` and a `command` artifact path, because all three share `$defs.repository_path`.

The shell guard `is_repository_relative` widens its first character class to match. It stays schema-agnostic: it is the Git-safety law applied to every path that reaches `git`, and the `/2` pattern satisfies it. The schema remains the per-version gate, so a `/1` round citing `.github/…` is still refused, by its schema, with today's diagnostic.

Options considered:

1. **Widen only in `/2`** (recommended). `/1`'s pattern is frozen, and corpbook's reader mirrors it "character for character". Every reader that knows `/1` can read every `/1` record only if `/1` never changes. A reviewer who needs a dot-leading path writes `/2`, which becomes the default (§2.4), and an existing line may move to `/2` at its next round boundary.
2. **Widen `/1` in place.** Old records stay valid, but new `/1` records would be refused by every reader already deployed while claiming the same contract identifier. That is the reinterpretation the version pair forbids, in the opposite direction.
3. **Keep the pattern and add a dedicated evidence kind for dot-directories.** It adds a second path law for no safety gain, since the lookahead already carries the safety.

### 2.3 `plan-review-round/2`: the record shape

`/2` is `/1` plus two required fields and the widened path pattern. Nothing else changes: the round-file hash, the serialization convention, the candidate/owned-field split, the finding and transition shapes, the lifecycle, and the verdict rule are identical.

```text
schema          "plan-review-round/2"
process         "plan-review/1"
assessment      another-round | question-the-decision | simplify | close-the-class | split-the-plan
                | spike-first | verify | freeze-and-execute | stop
reviewer.tier   high | mid
(every other field exactly as plan-review-round/1)
```

**Where the schema lives.** `workflows/plan-review/round.schema.json` stays byte-identical and keeps meaning `/1`; `workflows/plan-review/round.v2.schema.json` is added with its own `$id`. The name avoids the spelling `round-` followed by a digit, because the layout check's residue lexicon matches that spelling, and a plan that names the file above its review-history section would then fail its own layout check. A frozen contract's file never moves or changes, because consumers and documents cite it by path. The duplication between the two files is deliberate: JSON Schema's `$ref` in this validator subset resolves only within one document, and a frozen document must not depend on a live one.

**`assessment` (top-level, required).** It records the recommendation round step 11 already requires, as a closed enum whose tokens are the `PROCESS.md` vocabulary spelled in the record's existing kebab-case style. The verifier checks membership only and imposes no cross-field rule between `assessment` and `verdict`: `PROCESS.md` says the recommendation is advisory and the maintainer decides, and the parent plan's non-goals say the verifier never fails a history because a signal moved the wrong way. `--assess` gains an `assessment` column (`-` for a `/1` round).

**`reviewer.tier` (required).** An asserted attribute of the reviewer, recorded beside `reported_agent` and `reported_model` and exactly as weak as they are: the reviewer, or whoever writes the candidate, states it; nothing verifies it. The values are relative to the project's own dispatch policy:

- `high` — the reviewer class the project uses when a plan needs its strongest review;
- `mid` — the project's ordinary reviewer.

A consumer may cap the asserted value with its own trust configuration; the documented rule is that the effective tier is the lower of the asserted tier and the tier the consumer's configuration grants that reviewer identity. It sits inside `reviewer` rather than at top level because it describes the reviewer, not the round, and a consumer that already reads `reviewer` finds it there.

The tier vocabulary is `high | mid`, the maintainer's decision (§6). It mirrors the one consumer today, so that consumer reads the value with no mapping. A third level for a light or mechanical pass was considered and not adopted; a project that needs one later adds it in a new record revision. A free string was rejected because the brief and the consumer both need a closed set.

### 2.4 Line rules across the schema boundary

- **A line may move from `/1` to `/2` at any round boundary, and never back.** Along a line, the schema of each round is the same as or newer than the round before. The verifier refuses a `/1` round that follows a `/2` round and names both rounds. Reason: once a line records the assessment, a consumer reading its trend expects every later round to carry it, and moving back buys nothing, because every `/2` reader reads `/1`.
- **No other chain rule changes.** `previous_round_hash` is the stored-bytes hash of the prior file whatever its schema, finding ids and transitions reconstruct across the boundary unchanged (a finding introduced in a `/1` round may be resolved in a `/2` round), and the `process` value is `plan-review/1` on both sides.
- **`/2` is the default for new lines.** A candidate may omit `schema` and `process`; add-round then attaches `plan-review-round/2` and `plan-review/1`. A candidate that states `plan-review-round/1` is honoured on a new line or on a line whose latest round is `/1`, so an operator whose downstream reader does not yet read `/2` can keep producing `/1`; it is refused on a line already on `/2`. Refusing new `/1` lines outright was considered and rejected: corpbook reviews its plans with this tooling, and its tracker refuses `/2` until it changes, so a hard refusal would stop corpbook starting review lines until that change lands.

### 2.5 The assessment vocabulary is synchronized before it is frozen

`PROCESS.md` on this branch lists seven recommendations. The parent plan's 2026-09-20 revision (§2, "Convergence assessment", and the new subsections "Closing a class by construction" and "Verification round") lists nine: it adds **simplify** (driven by the new `mechanism added per fold` signal) and **verify** (the next round is a verification round), renames **close the class** to **close the class by construction**, and adds the rule that one clean pass stops the line. That revision reached the plan but not `PROCESS.md`.

An enum in a frozen record is closed, so any value added after `/2` ships needs `/3`. Options:

1. **Fold the parent plan's revision into `PROCESS.md` first and freeze all nine values** (recommended). The vocabulary is already the maintainer's stated direction on this branch; freezing seven would force `/3` as soon as `PROCESS.md` catches up. The fold carries the signal row, the two new recommendations, the construction-first wording of close-the-class, the verification-round subsection, and the one-clean-pass stopping rule. Under `/2` a verification round is recorded as an ordinary round: a claim that did not hold becomes a `reopened` transition or a finding, and the per-claim results go in `notes`. The per-claim record shape stays a `/3` candidate.
2. **Freeze the seven values `PROCESS.md` lists today.** Faithful to the letter of "the current vocabulary", but it makes `/2` obsolete on arrival.

The token for `close the class by construction` is `close-the-class`: the "by construction" wording is guidance about how to close it, not a different recommendation. The token for `stop / Vigil` is `stop`.

**The process identifier stays `plan-review/1`.** `PROCESS.md`'s own rule is that a change to the steps, the lifecycle, or the verdict rule is a new process value. None of those change: the verification round is a different brief for an ordinary round, not a new step, and new recommendation values are not a verdict rule. Should the maintainer read the assessment vocabulary as part of process identity, the alternative is `plan-review/2`, and every consumer would then accept `(plan-review-round/2, plan-review/2)` instead of `(plan-review-round/2, plan-review/1)`. §6 lists this as a decision for the maintainer.

### 2.6 The verifier reads each record under its own contract

- The jq program receives both schemas (`--slurpfile schemas`) and selects the one whose `schema` and `process` constants equal the body's. It still parses each file exactly once. An unsupported pair is refused with a diagnostic that lists every supported pair.
- The `meta` record gains the `schema` value, `assessment`, and `reviewer.tier` fields, the last two empty for `/1`. Nothing else reads the file again.
- Stage 6 derives the plan hash under the round's own definition (§2.1); the freshness check applies §2.1's rule; the line stage applies §2.4's no-move-back rule.
- `--candidate` accepts either schema.

### 2.7 Documentation

- `PROCESS.md`: the versions table names both record shapes and their review-content definitions; a new subsection states the line rules of §2.4; the convergence section carries §2.5's fold; the "not carried" table moves the assessment row to "carried by `/2`" and adds the tier; a sentence states that `reviewer.tier` is asserted like `reported_model` and that a consumer may cap it.
- `README.md`: the files table lists `round.v2.schema.json`; the fields outline shows `/2`; the hash section defines both review-content definitions and the freshness rule; the candidate section shows that `schema`/`process` may be omitted and what add-round then attaches; the "Schema-revision candidates" section is renamed to `plan-review-round/3` and gains the verification-round per-claim shape.
- `AGENTS.md` index line and `CONTRIBUTING.md` name both schema files.
- The parent plan's §12 non-goal "No `plan-review-round/2` schema here" gains one clause pointing at this plan, so the two plans do not read as contradictory.

## 3. Bootstrap and sequencing

The `plan-review` workflow runs the **base branch's** verifier over a pull request's tree. The change that introduces `/2` is therefore judged by a verifier that refuses `/2`. The change must carry no `/2` round file under `agent-plans/`; its tests build `/2` fixtures in temporary repositories, so this costs nothing. Once merged, the new verifier is trusted and `/2` rounds may appear.

For corpbook: its tracker must read `/2` (§4) before any corpbook line moves to `/2`. Until then, corpbook reviewers state `"schema": "plan-review-round/1"` in their candidates (§2.4 allows it), and corpbook still gains the §2.1 freshness fix immediately, because that fix is verifier-side and applies to `/1` lines.

## 4. What a `/1`-only consumer changes to read `/2`

Stated for corpbook's `plan-tracker/src/review-line.ts` and `review-tier.ts`; any consumer with the same shape makes the same changes.

1. **Accept exactly two pairs**: `(plan-review-round/1, plan-review/1)` and `(plan-review-round/2, plan-review/1)`. Dispatch on `schema` to a per-version validator. Every other pair stays a fault, and unknown fields stay a fault (`.strict()` on both validators).
2. **A `/2` validator** equal to the `/1` validator plus: top-level `assessment: z.enum(['another-round','question-the-decision','simplify','close-the-class','split-the-plan','spike-first','verify','freeze-and-execute','stop'])`, required; `reviewer.tier: z.enum(['high','mid'])`, required; and the `/2` repository-path regex `^(?!(.*\/)?\.\.?(\/|$))[A-Za-z0-9_.][A-Za-z0-9_.-]*(\/[A-Za-z0-9_.-]+)*$` for `source.path`, `doc.path`, `command.artifact`, and `plan.path`. The `/1` validator keeps the `/1` regex unchanged.
3. **The no-move-back line rule**: a `/1` round after a `/2` round in one line is a fault. Chain hashing, numbering, and lifecycle reconstruction are unchanged and run across the boundary as before.
4. **Tier**: for a `/2` round, the effective tier is the lower of the asserted `reviewer.tier` and the tier the operator map grants that reviewer identity. The record and the tracker share the same two values, so no mapping is needed. An unmapped identity stays at the floor (`mid`), so a missing map still fails closed. For a `/1` round the map alone decides, as today.
5. **Assessment** (optional use): the latest round's `assessment` may replace the header fallback in `resolveLineState`, for example `stop` reading as `Blocked`. The mapping is the consumer's decision; the record only supplies the value.
6. **No hash change** for the tracker, which does not re-derive plan fingerprints. A consumer that does re-derive `plan.review_content_hash` selects `review-content/1` or `review-content/2` by the round's `schema`, and judges freshness under `review-content/2` (§2.1).

## 5. Non-goals

- No `response`, `introduced_by`, `resolution: spike`, or per-claim verification-round field. They stay candidates for `plan-review-round/3`, for the reason the README already gives: the shape is fixed only after the requirement has been run in prose.
- No change to `plan-review-round/1`'s schema file, pattern, or review-content definition. Its records mean what they meant.
- No cross-field rule between `assessment` and `verdict`, and no gate on the assessment.
- No verification of `reviewer.tier`; it is asserted metadata.
- No new process identifier (see §2.5 and §6).
- No change to the round-file hash, the serialization convention, the resource limits, or the trusted-verifier workflow's trust shape.

## 6. Decisions requested from the maintainer

1. Authorization to execute this plan. **Decided 2026-09-24:** the maintainer authorized this plan.
2. §2.5: fold the parent plan's 2026-09-20 vocabulary into `PROCESS.md` and freeze nine assessment values (recommended), or freeze the seven `PROCESS.md` lists today. **Decided 2026-09-24:** the maintainer chose nine. `PROCESS.md` already carries `simplify`, `verify`, the `mechanism added per fold` signal and the verification-round section. This plan's documentation step folds the remaining two parts of the revision: the construction-first wording of close-the-class and the one-clean-pass stopping rule.
3. §2.3: a three-level tier enum with a level for a light pass, or `high | mid`. **Decided 2026-09-24:** the maintainer chose `high | mid`, with no third level. §2.3 and §4 state the two-value enum.
4. §2.5: keep `process` at `plan-review/1` for `/2` records (recommended), or introduce `plan-review/2`. **Decided 2026-09-24:** the maintainer stated no preference, so the plan's recommendation applies. `/2` records keep `process: plan-review/1`. This default was accepted with the authorization.

## 7. Implementation checklist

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

- [x] `PROCESS.md`: fold the parent plan's 2026-09-20 vocabulary (§2.5); versions table; line rules (§2.4); assessment and tier recorded in `/2`; tier asserted and cappable; the "not carried" table.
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

## Review history

No review rounds yet.

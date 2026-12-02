# Plan: Execution-understanding commands for the pull model

**Date:** 2026-11-28
**Status:** Complete
**Scope:** Read-only CLI questions that explain a recorded 0.6 run in the terms a Ritual author thinks in: Summon names, visit paths and facts. The questions are:
- why a Summon ran, or did not run, in each scope;
- where an Activation's inputs came from, transitively;
- which Activations used a fact;
- why a loop exhausted, or a group resolved or stopped;
- one Summon's static neighbourhood.

Every answer is a derived projection over immutable recorded facts and the pinned definition. Nothing is stored, and no record family, record schema or execution identity changes.
**Consumes:** the derived frontier (`ConsumerScheduler::frontier`, its `assess` non-admission reasons, `quiescent`, `unclaimed`); `why activation`'s recorded-admission rendering; `PinnedRun` / `pinned_definition`; the static topology document; the `RuntimeOverlay` branch selection (one branch per leaf continuation).
**Unblocks:** an IDE or desktop "explain this node" interaction built on the same JSON documents.
**Does not implement:** any write, re-run or "what if" evaluation; streaming; source locations (plan 5.7); expansions and Gathers beyond what 0.6 already runs; the desktop UI.

## 1. Why

Removing the push model (plan 6.6) removed `inspect`, `why edge`, `why summon` and `why skipped-if`. Their questions assumed that a producer routes to a successor, which no longer happens. The questions users still need answered are about consumers and facts. Today they are either missing or need a record id that users do not have:

| User question | Today |
|---|---|
| Why did Summon X run, or not, here? | Only through `why activation <uuid>`; the reason something did not run appears only inside `report`'s claimant list |
| Where did this input come from? | One level only (`why activation` pins) |
| What used this output? | Missing |
| Why did this loop exhaust, or this group stop or resolve? | No `why` question for `Exhaustion`, `GroupResult` or `GroupStop` |
| What could claim each of X's outcomes, and what does X depend on? | Only by reading the whole `graph --json` |
| Can I paste an id that `report` printed? | No: `report` prints `activation:<uuid>` and `why` takes a bare UUID |

## 2. Principles (binding)

1. **Pull.** A Summon names none of its consumers, and a fact does not know who uses it.
   - "What used this fact" is computed only from consumers' recorded admissions: their anchors, evidence and pinned positions.
   - Before the branch is quiescent the answer is "so far", and the output says so. This is the same rule as `unclaimed` (decision log, slice 6).
2. **One computation.**
   - Non-admission reasons come from the frontier's `assess`. Admissions come from `why activation`'s recorded rendering, and branch selection comes from `report`'s.
   - No new classifier may disagree with `report`, the overlay or the reference model.
3. **Recorded, not recomputed.** An admitted Activation is explained by its `AdmissionDecision`. Only the frontier explains a non-admission.
4. **Monotone wording.** No status stated from absence before quiescence. The slice 5 and 6 rules apply.
5. **Versioned JSON.** Every new answer has a `--json` form as a `giwri-protocol` type with its own schema number, plus a text form derived from it.

## 3. Surface

All questions take a GraphInstance (`graph_instance:<uuid>`) or, where unambiguous, a fact id. All accept the typed ids that `report` and the overlay print, and the bare UUIDs accepted today.

### 3.1 `giwri why summon <name> --instance <graph_instance:…>`
For each selected branch, list every scope (visit path, `""` for the root) in which `<name>` could be claimed:
- **Admitted:** the Activation id, visit path, alternative, anchors, evidence, pins (as `why activation` renders them), and its settled result or `active`/`held`.
- **Not admitted:** the frontier's claimant class and its first failed check:
  - `unselected`
  - `no_occurrence`
  - `condition_false` (naming the fact)
  - `not_continuing`
  - `visit_budget`
  - `state_unavailable`
  - `input_unavailable` (naming the input)
  - waiting on a named producer
- **Never reachable in this branch:** one line naming the static reason (for example, its loop was never entered).

An unknown name is refused against the pinned definition, not the file on disk.

### 3.2 `giwri why activation <id> --trace`
Walk pins backward from the Activation through each pinned fact's producer Activation, to root sources:
- invocation values
- the admission Capture or an explicit Capture
- state seeds
- visit counters

Shared ancestors are shown once, so the output is a DAG, not a tree. Depth is unbounded, but every node is visited once; loops are bounded by recorded visits. Each step names the input position, the slice or field, the resolution kind (`given`, `walked`, `exited_loop`, …) and the producing Activation's visit path.

### 3.3 `giwri why fact <id>` (an Activation, or `<activation>.<slot>`)
**Forward use:** every Activation in the selected branches that anchored on the fact, cited it as evidence, or pinned it, with the position. A slot reference restricts the answer to pins of that slot.
- On a non-quiescent branch, the header states `so far: branch not quiescent` and lists the live claimants that could still claim it, taken from the frontier.
- On a quiescent branch, an unused fact is reported as the leaf `report` classifies it as.

### 3.4 `why exhaustion <id>`, `why group-result <id>`, `why group-stop <id>`
- **`why exhaustion`:** the loop, the visit at the budget, the `again` decision that hit it, and who claimed the exhaustion, or that it is an unhandled leaf at quiescence.
- **`why group-result`:** the cohort, its members' final records, the counted outcome set (including `vacuous`), the criteria that held, and its claimants.
- **`why group-stop`:** the stopping member and its fate, the cancelled and held members, and the result it led to.

### 3.5 `giwri graph <path> --summon <name>`
A static neighbourhood view from the static topology document:
- the Summon's inputs and their producers;
- its gate outcomes;
- for each outcome and disposition, the claimants that could claim it;
- its loop and group membership;
- the `check` reports that name it.

The JSON is a filtered view of the static document: the same types, with the same node ids.

### 3.6 Typed ids everywhere
- Every `why` question accepts `<kind>:<uuid>` and refuses a kind that doesn't match its question with a dedicated code.
- `report`, overlay and `why` output print ids in that typed form, so any printed id can be pasted back.

## 4. Non-goals
- No consumer index or reverse-edge store. Forward use is computed on demand, at present scale; record the scan cost and the `FUTURE_SCALING_CONCERNS.md` trigger if it is material.
- No re-evaluation of a condition against hypothetical facts.
- No push vocabulary in names or output: route, edge, skipped, successor.
- No change to admission, records, the reference model or execution identity.

## 5. Implementation checklist

### Phase 1 — Tests first (red)
- [x] 1.1 **`why summon`.** Over real in-process `awaken` runs, each test must fail before the implementation:
  - admitted once;
  - admitted per visit (`review#1`, `review#2`);
  - not admitted for each frontier reason (`condition_false` naming the fact, `input_unavailable` naming the input, `visit_budget`, `unselected`, waiting on a named producer);
  - held (unsafe ambiguous Waking);
  - the reason equals `report`'s claimant miss for the same scope;
  - an unknown name refused against the pinned definition after the file is edited;
  - text and JSON agree.
- [x] 1.2 **`--trace`.**
  - Reaches every root source kind (invocation, Capture, state seed, visit counter).
  - Shared ancestors appear once.
  - Loop state traces through `previous` across visits and ends at the `initial` seed.
  - A resumed branch traces across the continuation boundary.
  - The trace is deterministic (two reads byte-identical).
- [x] 1.3 **`why fact`.**
  - Forward use lists exactly the anchors, evidence and pins recorded by consumers; compare against a brute-force scan in the test.
  - Before quiescence, the "so far" header and the live claimants appear.
  - At quiescence, an unused fact is reported as `report`'s leaf class.
  - A slot reference filters to that slot.
  - A fact outside the selected branches is refused.
- [x] 1.4 **`why exhaustion` / `group-result` / `group-stop`.**
  - The exhausted loop is handled, and is unhandled at quiescence.
  - A counted group covers all, any, at-least and fewer-than, plus vacuous.
  - A stopped fail-fast group shows its cancelled and held members.
  - Wrong-kind and unknown ids are refused.
- [x] 1.5 **`graph --summon`.**
  - The neighbourhood is a subset of the full document with identical node ids.
  - The claimants per outcome match the full document.
  - The `check` reports naming the Summon are included.
  - Unknown names are refused.
- [x] 1.6 **Typed ids.**
  - Every id printed by `report`, the overlay and each new question round-trips as input to the matching `why` question.
  - A kind mismatch is refused with the new code.
  - Bare UUIDs are still accepted.
- [x] 1.7 **Pull invariants.**
  - No output of any new question contains push vocabulary (a test greps rendered text for the §4 word list).
  - Forward use never consults any producer-side record.

### Phase 2 — Shared derivation
- [x] 2.1 Expose per-scope claimant assessment from `ConsumerScheduler::frontier` keyed by (scope, Summon) without changing its results.
- [x] 2.2 One branch-level pin walker used by both `--trace` (backward) and `why fact` (forward), over the recovered projection's admissions.
- [x] 2.3 A typed-id parser shared by all `why` questions; `report`/overlay printers use the same formatter.

### Phase 3 — Questions
- [x] 3.1 `why summon` (text + JSON protocol type, schema 1).
- [x] 3.2 `why activation --trace`.
- [x] 3.3 `why fact`.
- [x] 3.4 `why exhaustion`, `why group-result`, `why group-stop`.
- [x] 3.5 `graph --summon`.

### Phase 4 — Docs
- [x] 4.1 Document each question in the CLI docs and `docs/authored-surface-schema.md` (or the doc that owns CLI explanation surfaces), with the pull rule for forward use.
- [x] 4.2 `examples/README.md`: a walkthrough of debugging the `feature-loop` example with `report` → `why summon` → `--trace` → `why fact`.
- [x] 4.3 Decision-log entry recording format choices and any scan-cost note.

### Phase 5 — Validation
- [x] 5.1 Run the repository gate:
  - architecture rules;
  - `cargo fmt --check`;
  - pedantic Clippy with warnings denied;
  - full workspace tests;
  - `scripts/duplication.sh`;
  - `scripts/coverage.sh`: 100% lines and functions, ≥99% regions;
  - `scripts/portable-check.sh` and `scripts/dylint.sh`.

  Fix any failures, then `cargo clean` the worktree's own build tree per CLAUDE.md hygiene.

  Gate green at `cd06e99c` (2026-11-28): fmt, clippy, rules, tests, duplication (production 445 lines, unchanged from the base `d826e091`), coverage (lines and functions 100%, regions 99.06%); `portable-check.sh` and `dylint.sh` pass. The build directory is the shared `CARGO_TARGET_DIR`, so the worktree has no `target/` of its own to clean.

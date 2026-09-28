# Plan review round 6 — `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`

**Plan:** `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` ("Capture as an explicit allowlist, with unmapped-path reporting")
**Snapshot:** `1866f7e` ("Plan: a project has a durable identity (#105)", `main`), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. Plan and tree are the same commit, so every citation below is on the snapshot the plan must be true of.
**Round:** 6. Rounds 1–5 were folded between 2026-09-05 and 2026-09-06 (`d9a128c`, `49e3687`, `2501b0a`); **their round records are not in the repository**, so the outstanding state was reconstructed from the plan's `**Date:**` revision note, its `(fifth review)` / `(owner direction, 2026-09-06)` parentheticals, and the fold diffs, rather than from step-4 round files. This round is therefore a **full fresh pass** and records no lifecycle transitions against prior findings — there is nothing citable to transition.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "Plan layout" and "Convergence assessment")
**Verdict:** `findings` — 6 new findings (2 blocking, 3 major, 1 minor) and 3 layout/residue findings folded into P6, 2 questions.

The design survives this round intact. Every decision, every relation, every type split and every invariant argument I checked held against the tree — including the ones that are easy to get wrong (the JCS member position of `reserved`, the leftover-member refusal that makes presence a safe writer discriminator, the `Capture::default()` census, the `capture_within_at` selection substitution that would otherwise be a second "capture nothing" hazard). What does not hold is the plan's arithmetic and its inventories: **PR #104 and PR #105 landed under it on 2026-09-09 and 2026-09-10, and the fifth fold's numbers were taken before both.** All six findings are that.

---

## New findings

### P1 — The proposed `0.5.0` mapping row is wrong in two of its three domain columns, and the prose justifying it is false at the snapshot — **blocking**

The plan (line 49, and again in the phase-2 and phase-5 checklist items at lines 219 and 262) proposes appending

> the row `| 0.5.0 | 0.4.0 | 0.0.1 | 0.2.0 |` — the project domain moves `0.1.0 → 0.2.0` (minor …), and `DomainSchemas.project` moves off the `0.1.0` it has held in every row so far

Three separate errors, measured on `1866f7e`:

1. **The ritual column.** The table's columns are `giwri_schema | ritual | fault_overlay | project` (`docs/authored-surface-schema.md:91-92`). The proposed row reads ritual `0.4.0`. The plan's own sentence two clauses later says "`[ritual]` (`0.3.1`) … stay where they are", and the current row is `| 0.4.0 | 0.3.1 | 0.0.1 | 0.2.0 |` (`docs/authored-surface-schema.md:102`; `crates/giwri-definition/src/document.rs:390-408`). The row contradicts its own justification. Under it every normalized-Ritual identity would be claimed to have moved — the exact property the table exists to make false.
2. **The project column.** `0.4.0` already took the project domain to `0.2.0` (`document.rs:400-404`), because `[project] id` was the first breaking `giwri.toml` change. This plan's break is the *second*, so the project domain moves `0.2.0 → 0.3.0`. The plan proposes to re-declare `0.2.0`, which would put two different `giwri.toml` surfaces under one domain version — a frozen-row violation, since `SCHEMA_TABLE`'s doc says "a published row's domain versions are frozen, because they are what already-computed normalized identities were taken under" (`document.rs:135-138`).
3. **The prose.** "`DomainSchemas.project` moves off the `0.1.0` it has held in every row so far" was true before `1866f7e` and is false on it (`docs/authored-surface-schema.md:106`: "`0.4.0` is the first row that moves the `giwri.toml` surface since `0.1.0`").

The correct row is `| 0.5.0 | 0.3.1 | 0.0.1 | 0.3.0 |`. **Recommendation: fix.** This is not a wording defect — the plan hands the executor a literal table row and a literal `DomainSchemas` struct to write, both wrong, and the table is append-only, so the error is expensive to undo after it lands. No alternative is defensible: the rule at `crates/giwri-definition/src/grammar/documents.rs:19-21` and the freeze law at `document.rs:135-138` between them determine every number in the row.

### P2 — The `SourceRootEvidence::reserved` section is versioned against the same wrong number, and its validation item is now vacuous — **blocking**

Section heading (line 63) "`SourceRootEvidence` records the resolved reserved set (project domain `0.2.0`)"; line 65 "always emitted by records written from `0.2.0` on and absent … on every established `0.3.x` record"; "The `0.2.0` project-domain bump is for the authored surface". Line 51 likewise: "`None` is the recorded whole-root default of established `0.3.x` observations". Two consequences:

- Every one of those `0.2.0`s is P1's number and inherits P1's error: the bump is `0.3.0`.
- More seriously, **"`0.3.x` record" is no longer the set the plan means.** After #105 the accepted constant is `0.4.0` (`grammar/documents.rs:23`) and the workspace's `giwri.toml` fixtures declare it — e.g. `crates/giwri-engine/src/instance_recovery.rs:1116` and `:1181` both parse `giwri_schema = "0.4.0"`. A `CaptureRecord` written today is a `0.4.0` record with no `reserved` member and no `include` member when the author omitted one. So the decode-compatibility class the plan must preserve is "every record written before `0.5.0`", not "every `0.3.x` record", and the phase-6 validation item at line 275 — "confirm no established `CaptureRecord` fixture bytes changed (the `reserved` member is absent on every `0.3.x` fixture)" — **cannot fail as written**, because there are no `0.3.x` fixtures left to check. A validation item that passes vacuously is worse than a missing one.

**Recommendation: fix**, by replacing every "`0.3.x`" in this plan with "pre-`0.5.0`" (or "`0.4.0` and earlier") and every project-domain "`0.2.0`" with "`0.3.0`". `defer` is not available: the vacuous item is in the gate step, and the whole safety argument for the new optional member is "presence distinguishes the writers", which is a statement about *which* writers.

### P3 — Decision 1's reserved-grammar inventory has been overtaken: the authored-grammar plan is `Complete` and did four of the things this plan says it will do — **major**

`agent-plans/2026-09-05-authored-grammar-centralization.md` is `**Status:** Complete`. Against `1866f7e`, decision 1 (line 21) says:

| plan's claim | snapshot |
| --- | --- |
| "`giwri-cli/src/project_resolution.rs:32` [declares] its own `PROJECT_MARKER`" | no `PROJECT_MARKER` anywhere in `crates`; `project_resolution.rs:28` reads `use giwri_definition::grammar::documents::PROJECT_MANIFEST;` |
| "This plan creates `crates/giwri-definition/src/reserved.rs` holding … the project manifest name (`PROJECT_MANIFEST = "giwri.toml"`)" | already defined at `grammar/documents.rs:10`, whose doc comment already anticipates this plan: "the reserved-name grammar re-exports this constant rather than restating it" |
| "`scripts/rules-check.sh` gains a scan that says so (with a `rules-check.test.sh` fixture), so the grammar cannot re-fragment" | already there: `scripts/rules-check.sh:362-369` runs `code_outside_comments_naming` over the production region (`:172-191`), with the message "the project manifest name is spelled in code; import giwri_definition::grammar::documents::PROJECT_MANIFEST" |
| "`ENGINE_RESERVED_CAPTURE_SEGMENTS` is in `giwri-definition/src/scope.rs` and imported by `anchored_walk.rs`" | half true. It is still at `scope.rs:32`, but `anchored_walk.rs` moved to `crates/giwri-threshold/` in #104 and imports nothing from `giwri-definition`. The sole importer is `crates/giwri-engine/src/reserved_name_policy.rs:11` — which the plan's own "Interacts with" paragraph (line 9) states correctly. **The plan contradicts itself between line 9 and line 21.** |

Two unticked checklist items are also already done: line 227 (`# [rituals.build]` → `# [ritual.build]`) — `crates/giwri-cli/src/init_command.rs:85` already writes `# [ritual.build]`; and line 233 (the `giwri.toml` literal sweep), whose scan is the rules-check rule above. Line 231 still instructs the executor to "replace … `project_resolution.rs:32` `PROJECT_MARKER` with imports", which is an edit with no target.

**Recommendation: fix.** Rewrite decision 1's fragmentation table from the tree (what actually remains is `publish.rs:2240 ENGINE_ROOT` and the prose restatements; the manifest half is finished), reconcile line 21 with line 9, tick or drop the two landed items, and drop the `PROJECT_MARKER` clause. `reject` is not available — the Decision record is what an executor reads for *why*, and it currently argues from a state that no longer exists. Not blocking only because the phase-2a checklist is largely current and the substance (one reserved module, imported everywhere) is unchanged.

### P4 — The fixture-semantics migration inventory is 24% short and omits four files, all in the crate the break lands in — **major**

Phase 2, line 222: "Today there are 53 `[project]` sites across 16 files", followed by the enumerated list. Measured on `1866f7e`:

```
grep -rn "\[project\]" crates --include='*.rs' | wc -l   ->  70
grep -rln "\[project\]" crates --include='*.rs' | wc -l  ->  20
```

The four files the plan does not name are `crates/giwri-definition/src/document.rs`, `crates/giwri-definition/src/error.rs`, `crates/giwri-definition/src/grammar/project_config.rs`, and `crates/giwri-definition/src/grammar/tests.rs` — three of them created or grown by the two plans that landed since the fifth fold, and all four in `giwri-definition`, the crate whose parser this plan makes reject an omitted `[capture]`. Since the item calls itself "a semantic change, not a string bump", the enumeration is its scope statement, not colour.

**Recommendation: fix** — re-run the census as part of the item rather than carrying a number, exactly as the plan already does for the eighteen whole-root statements ("the phase-2 item re-runs it rather than trusting the list", line 151). That is the same defence applied to the same class of claim, and it is the reason this is major rather than blocking: an under-counted sweep fails the gate loudly rather than landing wrong.

### P5 — The two "Interacts with (2026-09-09)" paragraphs and the "Sequenced after" line narrate plans that have landed, and are now false as written — **major**

Both `agent-plans/2026-09-09-anchored-walk-to-threshold.md` and `agent-plans/2026-09-09-project-identity.md` are `**Status:** Complete` and are in the snapshot. The plan's paragraphs are still written in the future/conditional:

- Line 9: "`…anchored-walk-to-threshold.md` **moves** the descriptor mechanism out of `crates/giwri-engine/src/anchored_walk.rs` into `giwri-threshold` … The two are compatible **in either order** and neither blocks the other". The move has happened (`crates/giwri-threshold/anchored_walk.rs` exists; `crates/giwri-engine/src/anchored_walk.rs` does not), so there is no order left to be compatible with, and the paragraph's whole stated purpose — "the pointer is here so neither plan is executed in ignorance of the other" — has expired.
- Line 10: "adds a **required** `[project] id` … and **lands first** at `0.4.0` by owner decision". It landed.
- Line 5, `**Sequenced after:**` "…which **takes** `0.4.0` first by owner decision on 2026-09-09".

This is also the step-10 layout defect in its purest form: three paragraphs above the cut whose entire content is the narrative of how the plan got here. Under the `## Review history` rule they are history, and a mechanical strip would leave the executor with a `Sequenced after` line pointing at completed work.

**Recommendation: fix** — collapse all three into one present-tense sentence of design ("this plan starts from a `0.4.0` tree in which the descriptor walk lives in `giwri-threshold` and `ReservedNamePolicy` is the reserved-segment importer") and move the narrative below a new `## Review history` section (see P6). `defer` is defensible only if the plan is executed immediately, which the owner's bar makes unlikely.

### P6 — Step 10: the plan has no `## Review history` section, and review residue is distributed through the design and the checklist — **minor**

The plan predates the rule, so this is expected rather than a regression, but it is a finding like any other. Above the cut, on `1866f7e`:

- Line 3, the `**Date:**` line, is a five-clause round narrative ("revised the same day after review; … after second review; … after third review; … after fourth review and owner direction …; … after fifth review").
- Decision 2 (line 18) and decision 8 (line 32) carry "(owner direction, 2026-09-06)" and "Restated 2026-09-06 after the fourth review falsified the earlier framing"; decision 8 also carries "Rule (fifth review):".
- Six checklist items carry a round attribution inline — lines 165, 194, 224, 245, 246 all end in "(fifth review)". Checklist items are required to be reference-free.
- Lines 227 and 233 carry `_(carried by … tick here when either plan lands it)_`, a pointer into another plan's execution state.
- Line 151's "the count is the `grep` result … on the day of writing" is the same shape.

**Recommendation: fix**, folded with P5: add `## Review history` as the last top-level section, move the Date narrative, the "(nth review)" attributions and the carried-item notes into it, and leave each design sentence stating its rule and its justification without the round that produced it. This is cheap and it is the mechanical precondition for the eventual Ritual strip.

---

## Questions

**Q1 — Should the machine-local `unmapped` policy reach `giwri-engine` at all, given that the only two sites that can refuse are in `giwri-cli`?** Decision 4 threads `UnmappedPolicy` into `capture`/`capture_at` and gives them a new `AdmissionCaptureFailure` type, and the type split is the right instinct. But the refusal decision is a pure function of the walk's `HostWarning::UnmappedRoot` set, which the plan already surfaces on `CaptureOutcome::host_warnings()` — and under `Refuse` the record must not be written, so the check has to happen *inside* `capture_at` and not after it. I could not falsify the plan's shape and I am not raising it as a finding; but the plan's own sentence "`giwri-engine` receives an already-resolved `UnmappedPolicy` value; nothing below the CLI knows a config file exists" (line 78) sits oddly beside decision 4's insistence that local policy is a CLI outcome and not a recorded fact. Worth one sentence saying why the policy crosses the crate boundary rather than the walk returning the roots and the CLI refusing before it commits.

**Q2 — Does `instance_recovery` need a policy at all?** The plan lists "the in-crate callers `instance_recovery.rs:1118`, `:1181`" as passing `UnmappedPolicy::Warn` alongside "the `publish.rs:3509` test". Measured: `crates/giwri-engine/src/instance_recovery.rs:1119` and `:1183` are both inside `#[test] fn` bodies (`a_completed_boundary_capture_is_resolved_by_its_own_observation`, `a_capture_with_no_boundary_cause_belongs_to_no_activation`), as is `publish.rs:3517` (the file's `#[cfg(test)]` opens at `:2825`). All three are tests, so `capture()` has **no production caller in `giwri-engine`** and the whole `UnmappedPolicy` threading is for `capture_at` and its two CLI callers. That simplifies the item; it does not change it. Not a finding, because the plan's instruction (pass `Warn`) is correct either way.

---

## What was verified and held

Design substance, all on `1866f7e`:

- **The relation's three consumers and every name the plan builds on.** `capture_walk.rs`: `Participation` `:217`, `trait Boundary` `:237`, `CaptureBoundary` `:248` with `new(&Capture)` `:255` and `participation` `:269`, `RefinedBoundary` `:309` with `new(grant, selection)` `:317`, `conjoin` `:335`. Six `preserve_*` entries at `:368,391,416,434,485,511`, every one taking `&ContentStore<P>` — the plan's "no listing-only traversal exists today" is exact, and it is the strongest argument in the plan.
- **Decision 8 in full.** `capture_refinement.rs`: `grant_reaches` `:166` and `grant_authorizes` `:193` read `grant.include` alone; `validate_refinement` `:208` checks `SourceExcluded` at `:215-220` and `IncludeExcluded` at `:234-239`, both **before** `grant_authorizes` at `:239`; the test `a_selection_include_re_importing_a_project_exclude_is_refused` is at `:378`. The fourth review's correction stands and the plan states it correctly.
- **The `Capture::default()` census.** Exactly three in the workspace: `project.rs:355` (the default the flip removes), `slot_observation.rs:461`, `publish_mutation.rs:655`. The plan says "grep returns exactly three today" and it does; the derive-removal-as-compile-error argument is sound.
- **The whole-root spelling gap.** `LogicalPath::new` rejects `.` — `crates/giwri-domain/src/path.rs:66-78` canonicalizes it away and returns `LogicalPathError::Empty`. There is genuinely no include entry meaning "the root", so `WholeRoot` is necessary rather than stylistic.
- **A hazard the plan does not need to handle, and correctly does not.** `capture_within_at` (`capture.rs:872-877`) already substitutes the selection source for an empty authored `include`, so the selection side of `RefinedBoundary` does not acquire the "capture nothing" hazard when `include` loses its `Option`.
- **The `reserved` member's encoding claims.** `CaptureRecord::to_canonical_bytes` `:354-368` emits `authority, id, source, tree, [git], [selection]`, and `SourceRootEvidence` holds `root, include: Option<Vec<String>>, exclude` (`:96-100`) with `new(root, config)` at `:105-121`. JCS sorting does put `reserved` between `include` and `root`. The forward-compat argument holds too: `CaptureRecord::decode` reads `source` through `BodyReader::object` (`record_encoding.rs:374-383`), which calls `nested.close()` and refuses leftover members, so an older build reading a `0.5.0` record refuses cleanly rather than silently dropping `reserved`. `CANONICAL_RECORD_SCHEMA = 1` at `document_normalization.rs:106`, applied by `body`/`body_with_schema` at `record_encoding.rs:58-67`.
- **`ExcludeIndex` stability.** `read_optional_patterns` (`project.rs:248-260`) pushes in authored order with no sort and no dedupe, and `CaptureWarning::location` (`:232`) is a free-form string, so the plan's `capture.exclude[i]` correspondence is real.
- **The reporting seam.** `CaptureOutcome::warnings()` is `&[CaptureWarning]` (`capture.rs:441`) populated from `config.capture.useless_narrowing()` at `:952`; `capture_warning_report::capture_warnings` already takes `&ProjectConfig` (`:17`), so the `useless_narrowing` move costs that module nothing. `SANDBOX_HELPER_SHADOWED_CODE` exists as the coded-warning-outside-the-match precedent (`error_code.rs:47`), and `every_capture_and_publish_infrastructure_exec_error_kind_has_a_stable_code` is at `error_code.rs:1116`. `ExecErrorKind::GraphInstanceAdmission` is at `exec_error.rs:58` with its `Display` arm at `:284`.
- **The admission/Summon split by call site.** `capture_at` at `capture_command.rs:133` and `awaken_command.rs:469`; `capture_within_at` only at `awaken_command.rs:1146`, whose `Err(failure) => failed(self, …)` catch-all (`:1168`) is exactly the arm the type split protects. `project_resolution::capture_failure` is at `:219` with the five-arm match the plan describes; `publish_command.rs`'s `capture` import at `:463` is below its `#[cfg(test)]` at `:307`, so "only inside its test module" holds. `execute.rs`'s `#[cfg(test)]` opens at `:655`, so its pre-flight vector is production and untouched, as claimed.
- **The machine-local surface against the identity invariants.** No repository code reads `XDG_CONFIG_HOME` or any config file today — the only mention is `hermetic_store_tooling.rs:107`, which names it as something *scrubbed* — so "the repository's first machine-local configuration file" holds. `PASSED_VARIABLES` is `["HOME", "NIX_SSL_CERT_FILE"]` at `:646`, so `GIWRI_CONFIG` is excluded by absence and the plan is right that the work is a regression guard, not a scrub entry. No `GIWRI_CONFIG` exists yet. Nothing in the design lets the policy reach `SourceRootEvidence`, `AuthorityContext`, or any digested byte, which is what `docs/causal-history-and-convergence-semantics.md` and `docs/decentralized-project-state.md` require of a value that converges nowhere; the plan's "absence, not conflicting facts, so histories still join" is the correct reading.
- **The documents it reconciles.** `docs/boundary-summon-semantics.md` §0 `:30` and §"`giwri.toml` remains the single authority" `:91` say what the plan quotes. `docs/authored-surface-schema.md:55` is the single preservation-first *Capture* sentence and it does settle the question the other way, as the plan says. `docs/persistence-schema-freeze-requirements.md:314` does carry the "portable external source/root/scope evidence" clause the phase-5 item points at. `DEFERRED.md:490-497` holds the deferred entry with the prerequisite `:495` and the `Until then` clause `:496` the plan strikes — all present and open.
- **The eighteen-statement count.** `grep -Ei "preservation-first|whole-root|whole root"` over the four named files returns exactly 18 today (project.rs 7, capture_refinement.rs 3, capture_walk.rs 3, capture.rs 4, init_command.rs 1). The **total** holds; the per-file split does not (the plan says project.rs 6 and init_command.rs 2), and every cited line number in that paragraph and elsewhere has drifted by +1 to +37 (`slot_observation.rs:460→461`, `publish_mutation.rs:654→655`, `project.rs:338→355`, `:54→71`, `publish.rs:2234→2240`, `instance_recovery.rs:1118→1119`, `:1181→1183`, `publish.rs:3509→3517`, `preserve_*` all +1, `project_resolution.rs:221→219`). Because the plan already instructs the executor to re-run that grep, I record the drift here rather than as a finding; the fix for P3/P4 should re-derive the line numbers in the same pass.
- **`giwri status` does not collide.** `crates/giwri-cli/src/cli.rs` top-level commands are `Init, Validate, Inspect, Why, Ritual, Awaken, Reclaim, Capture, Publish`; the existing `Status` at `:271` is a `ritual` subcommand. The bare form is free.
- **Descent and shallowest-node are stated consistently.** Decision 2 (line 18), the Classification algorithm (lines 115-124) and the checklist (lines 189-191) agree that the walk descends by default and stops only at engine-reserved names and excluded subtrees, and that reporting names the shallowest unmapped node. The `include = []` case (line 118) reads as a third stop but is not one — the relation answers `Excluded`, so it falls under the excluded-subtree rule, and the ordering puts reserved paths and reserved ancestors ahead of it. The one asymmetry: line 109 extends the shallowest-node rule to *included* roots, which neither decision 2 nor the algorithm states. Worth one word; not a finding.

One checklist item is doubtful rather than wrong: line 189's "assert with a directory the test makes unreadable as a file but listable". A directory has no "unreadable as a file" state distinct from unlistable — `r` is listability. The intended assertion (no file under an unmapped directory is opened) is achievable with a mode-`000` regular file, and should be respelled that way; as written the item names a filesystem state that does not exist. No other item is impossible or unbounded: the largest, the fixture migration, is bounded by the census in P4, and the `conjoin` table is explicitly four-by-four.

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | Not reconstructible for rounds 1–5 (no round records). This round: 2, both the same arithmetic error propagated through three sites. |
| **New findings per round** | 6, down from the plan's own account of five folds' worth. Every one is bookkeeping; none touches a decision. |
| **Second-order share** | **0 of 6 by the process's definition** — no finding cites text introduced by the fifth fold. But the more useful reading is that 6 of 6 are *drift-order*: they cite text the fifth fold wrote correctly and that #104 and #105 then falsified. The defect source has moved from the folds to the tree. |
| **Checklist item count** | **93** (92 unticked, 1 ticked). Round 5 recorded ~92, so growth has **stopped** — the split trigger named in the process ("monotonic growth round over round") has not fired this round. |
| **Premise failures** | None known; I found no plan claim that was true and that I mistakenly called false, and every claim I could check I checked in its surrounding code. |
| **Findings per decision** | Decision 1 draws P3 and half of P5; decision 1's `0.5.0` surface draws P1 and P2. Two against one decision, below the "question the decision" threshold of three — and both are its *inventories*, not its rule. |
| **Unmeasured premises** | None. Nothing in this plan turns on something nobody has measured; no spike is warranted. |

**Recommendation: split the plan.**

Not because the item count is growing — it is not — but because 93 items is three times the process's own ~30-item slice guidance, and this round supplies the argument the round 2–5 series did not have: **a plan this size goes stale faster than it can be executed.** Two unrelated plans landed under it in two days and produced every finding in this round. A 93-item plan will not be executed in less than that, so the same class of defect will reappear *mid-execution*, where it is much more expensive than in a review round.

The seam is already visible in the plan's own structure, and the first slice is behaviour-preserving:

1. **One relation, one reserved grammar** — decisions 2, 7 and 8; phases 0 and 2a; `grammar/reserved.rs`, `capture_disposition.rs`, the `capture_refinement` re-expression, the `useless_narrowing` move. No schema bump, no authored-surface break, no fixture migration, and it closes the `DEFERRED.md` entry on its own. ~25 items. This slice can be reviewed and executed against today's tree and would shrink both others.
2. **The allowlist flip** — decisions 1 and 5; the `0.5.0` row (with P1's numbers), `include: Vec`, `WholeRoot`, the fixture-semantics migration, `SourceRootEvidence::reserved`, `giwri init`. ~35 items, and it is where the whole schema-arithmetic risk concentrates.
3. **Unmapped reporting** — decisions 3 and 4; `HostWarning`, `AdmissionCaptureFailure`, the machine-local config, `classify_root`, `giwri status`. ~30 items, and the only slice whose surface is new rather than changed.

Failing a split, the minimum before execution is P1 and P2 folded (the arithmetic is wrong in five places and lands in an append-only table) and P3–P5 re-derived from the tree in one pass. On the owner's stated bar — no blocking findings — this round does not clear it.

# Plan: Value-selector outcome contracts on the 0.6 runtime

**Date:** 2026-11-29
**Status:** Complete
**Scope:** `giwri awaken` and `giwri resume` run a gate whose outcome labels come from a JSON value it produced (`outcomes.<label> = { value = "<slot>.<field…>", <comparison> }`) as well as one whose labels come from its exit code. One outcome contract and one classifier serve both selector families: the live Waking, exact-reuse eligibility, and the reuse key all read the same contract. A value-selected resolution is recorded in the existing `ActivationResolution` schema 4, with `outcome_selection = { kind = "value" }`. Admission, recovery and `why`/`report` already read only the recorded label set, so they do not change. The shipped examples `bounded-review` and `feature-loop` go back to the specimens' JSON verdicts.
**Consumes:** the classifier policy in `docs/conditional-admission-record-freeze.md:25-48` and `docs/conditional-outcomes-and-causal-eligibility.md:28-35`; the authored rules in `docs/authored-surface-schema.md:452-458`; plan `2026-11-07-consumer-declared-admission.md` §4.2 (`:595-607`), the specimens §2.2 (`:166-169`) and §2.3 (`:279-282`, `:367-370`, `:391-394`), and fixture 11 (`:1493-1500`); the exact-reuse decisions in `2026-11-08-consumer-admission-decision-log.md:593-600`; the reference classifier `spikes/admission-model/src/classification.rs:71-166`.
**Unblocks:** the value-selector half of the `DEFERRED.md` entry "Examples waiting on 0.6 runtime features" (`DEFERRED.md:32-38`); the stdout-selected part of fixture 11 (plan `:1336`); closing the open-question row at plan `:1824`.
**Does not implement:** runtime Expansion/Gather or the `feature-loop` fan-out (the other half of that DEFERRED entry), a new selector grammar or comparison operator, any change to validation, any change to admission, cohort counting or the scheduler, a record schema bump, or showing *how* a label was selected in `why`/`report` output.

## 1. Where things stand

**The surface and validation are finished.** The grammar parses a value selector into `GateSelector::Value { path, comparison }` (`crates/giwri-grammar/src/gate_outcome.rs:19-25, 74-80`). Validation refuses mixed selector families. It requires the selector's source to be a common slot (no outcome's `slots` list may name it) and to have a declared shape whose field supports the comparison (`crates/giwri-ritual/src/gate_validation.rs:40-91`). Normalization already records the selector canonically (`crates/giwri-ritual/src/consumer_normalization.rs:276-302`). The static result alphabet already counts value gates (`crates/giwri-ritual/src/admission_results.rs:356-410`, `consumer_cohort.rs:244-260`).

**Where awaken refuses.** `OutcomeContract::new` returns `OutcomeSetExitError::NonExitSelector` for any non-exit selector (`crates/giwri-engine/src/activation.rs:277-300`). The CLI calls it while it queues a job and turns the error into `UnsupportedExecution` (`crates/giwri-cli/src/awaken_command/consumer.rs:1119-1123`, `:101-103`). The classifier makes the same refusal (`crates/giwri-engine/src/exit_gate_classification.rs:63-75`), and an engine test pins it (`waking.rs:6397-6414`). Strictly, this is not "before writing anything" as `docs/authored-surface-schema.md:22` claims. `refuse_unsupported` (`consumer.rs:115-160`) does not check outcome contracts, so the refusal comes at job construction. Once the refusal is gone, the discrepancy no longer matters.

**How exit classification works today.** `classify_exit_outcome_set` does the following (`exit_gate_classification.rs:63-150`):
- It collects every label whose code set contains the exit.
- An unclaimed nonzero exit is `execution_failed` with `unclaimed_exit`.
- Otherwise the required slots are the common slots plus the slots of every selected label. `classify` picks the first unsatisfied slot in canonical order (`terminal.rs:962-999`), and a resolved result gets `OutcomeSelectionEvidence::Exit { exit_code }`.

The Waking path builds a schema-4 resolution with `with_exit_outcome_set` (`waking.rs:1475-1549`). Substitution does the same (`waking.rs:960-990`).

**Recording is already ready for value selection.**
- `OutcomeSelectionEvidence::Value` exists (`exec_records/activation_resolution.rs:141-146`) and is encoded as `{"kind":"value"}` (`:503-519`).
- Schema 4 decodes `outcomes` together with either kind of selection (`:576-612`, `:650-680`).
- The terminal-group check already refuses value selection on a nonzero exit (`exec_records/admission.rs:650-676`).
- Recovery tests already build value-evidence resolutions (`instance_recovery/tests.rs:1871`, `:2642`).
- The only gap is a builder: `with_value_outcome` (`:283-289`) writes the schema-3 singleton, and there is no set-valued value builder.

**Admission, recovery and rendering never look at the selector.**
- `settled_result` reads the recorded label set (`consumer.rs:1886-1950`).
- Every `why`/`report`/overlay surface reads `outcomes()` (for example `why_execution_command/overlay.rs:135`, `understanding.rs:564`).
- No CLI surface renders `outcome_selection`.

**The reference model needs no change.** `spikes/admission-model/src/classification.rs` models value selectors only as `Equals`. Its rules (`:71-132`) are the ones adopted below:
- A nonzero exit on a value gate is `execution_failed` with `nonzero_exit`.
- No match is a successful empty set.
- Overlapping labels union their labels and their slot requirements.
- A missing common slot is `contract_failed`.

`compatible_reuse` (`:151-166`) re-classifies the source's observation under the requested contract. Admission verdicts depend only on labels. `record.rs:532-580` renders every recorded gate as an exit selector, and no specimen changes its verdict (plan `:1824`). So `reference_model_expectations.toml` is not re-recorded, and agreement is shown by porting `spikes/admission-model/tests/outcome_classification.rs` into the engine.

## 2. Semantics (from the documents, not new decisions)

For a gate whose outcomes all use `value` selectors:

| Observation | Disposition / detail | Outcome set | Source |
| --- | --- | --- | --- |
| Exit 0, common slots valid, ≥1 comparison holds | `resolved` | every matching label, sorted; required slots = common ∪ the `slots` of every matching label | authored-surface `:454-455`; record-freeze `:27-41` |
| Exit 0, common slots valid, no comparison holds | `resolved` | `[]` (authoritative empty set) | authored-surface `:455`; record-freeze `:27-30`; spike test `value_classification_with_no_matching_labels_is_successful_empty_set` |
| Exit 0, several labels match | `resolved` | all of them; a missing slot of any of them → whole result `contract_failed` | authored-surface `:454-455`; record-freeze `:37-41` |
| Selector source slot absent | `contract_failed`, `slot_missing` | none | record-freeze `:34-37`; spike `missing_selector_common_slot_is_contract_failure_not_empty_selection` |
| Source not valid JSON, or outside its declared shape (wrong type, missing or unexpected field, out of range) | `contract_failed`, `slot_adapter_failed` | none | authored-surface `:358`; the JSON adapter already refuses these at observation (`slot_observation.rs:537-556`) |
| Nonzero exit | `execution_failed`, `nonzero_exit` | none | authored-surface `:455` ("A `value` selector requires exit 0"); conditional-outcomes `:32`; spike `nonzero_value_gate_and_unclaimed_exit_have_no_label_set` |
| Timeout, signal, never launched, stdio ceiling | the existing physical detail | none | `terminal.rs:978-993`, `waking.rs:1473-1474` |

**"Wrong type" cannot reach selection.** A selector's field must exist in a declared shape (`gate_validation.rs:75-87`). An object shape requires every field and refuses extra ones (`json_shape.rs:35-38`), and the adapter validates the shape before the value becomes a candidate. So by the time selection runs, every projected field is present and of its declared scalar type. The type and presence failures in the brief therefore all become `slot_adapter_failed` on the source slot. This plan adds **no new detail code**.

**One comparison and one projection.** Selection uses `ValueComparison::accepts` (`crates/giwri-grammar/src/value_comparison.rs:73-89`). `observed_condition.rs:74-85` currently has a private copy, `compares`, which is deleted in favour of `accepts`. Projection through `<field…>` uses the one helper that `when` value tests already use (`observed_condition.rs:61-70`). It is made crate-visible and shared, not copied.

**The open question at plan `:1824` is closed by existing law, not by a new choice.** Validation already refuses a selector that reads another outcome's specific slot (`gate_validation.rs:63-74`), and an absent selector source is `contract_failed` (table above). Phase 7 records this.

**Record and identity impact:**
- `ActivationResolution`, `WakingResult`, `ReuseDecision`, `AdmissionDecision`: **no schema change.** A value-selected resolution is schema 4 with `outcomes` and `{"kind":"value"}`, which every reader already accepts.
- `CANONICAL_RECORD_SCHEMA`, normalization, `RitualRevision` identity: unchanged.
- **Reuse key: content changes, layout does not.** A value-classified Activation's `outcomes` key member needs a value-selector spelling (Owner decision 1). Unclassified and exit-classified keys stay byte-identical, so `REUSE_KEY_LAYOUT` stays 3, by the same reasoning as decision log `:595`. A value-gated key has never existed, because awaken refused value gates.

## 3. Owner decisions

**Owner answers (2026-11-29, "Execute it"):** all three recommendations below are approved as written. (1) The reuse key spells a value selector as `{label: {"comparison": <normalization's exact_comparison_record>, "slots": [...], "value": "<slot>.<field…>"}}`, reusing normalization's encoder; the exit spelling is unchanged and `REUSE_KEY_LAYOUT` stays 3. (2) Value-selection evidence is `{"kind":"value"}` with no stored copy of the compared value; no schema bump. (3) Reuse lookup keeps today's check order (classification before residency); a value-selected source whose verdict JSON is no longer resident is `source_absent`.

1. **How the reuse key spells a value selector.** Recommendation: `{label: {"comparison": <comparison record>, "slots": [sorted outcome-specific slots], "value": "<slot>.<field…>"}}`.
   - The comparison record is built by the normalization's own `exact_comparison_record` (`crates/giwri-ritual/src/condition_normalization.rs:15-44`), made `pub` and called from the key, not re-encoded.
   - The path is spelled by one `Display` for `OutputPath`, which the normalization (`consumer_normalization.rs:284-289`) then also uses.
   - The exit spelling stays `{"exit": [...], "slots": [...]}`. `REUSE_KEY_LAYOUT` stays 3, and no existing key changes.
   - Alternative: key the whole normalized `gate_outcome_record` for both families. That would re-identify every existing exit-classified key, and it gains nothing.
2. **What value-selection evidence records.** Recommendation: keep `{"kind":"value"}` with no copy of the compared value. The witness is the source slot's value, which is already in the same record's `slot` map, together with the pinned definition. Reuse re-derives the label set from that recorded value instead of trusting a stored verdict. This satisfies record-freeze `:90-95` ("an exit/value selection witness bound to the exact selector contract") without a schema change. Please confirm. If you want the compared field values recorded, that is a schema-5 change and a separate plan.
3. **Order of the residency and classification checks in reuse lookup.** Today `find_substitution` checks classification (`reproduced`) before residency (`first_absent_value`) (`crates/giwri-engine/src/reuse_lookup.rs:296-304`). Re-deriving a value classification must load the source slot's JSON. Recommendation: keep today's order. For a value-selected source, a non-resident source value counts as absent (`absent = true`, so the miss reason is `source_absent`), exactly like any other absent value. Exit-source behaviour is unchanged. Alternative: move the residency check first for every source. That is simpler, but in one edge case it changes the recorded miss reason for exit sources from `no_source` to `source_absent`.

## 4. Design

- **`OutcomeContract`** (`activation.rs:258-345`) becomes selector-family neutral.
  - `new` becomes infallible. Validation already guarantees one family and common selector sources, so `NonExitSelector` becomes unreachable and is deleted. The CLI's `.refused_at` at `consumer.rs:1121` goes with it.
  - `selectors` holds `BTreeMap<Name, (GateSelector, BTreeSet<Name>)>`.
  - A new `selector_sources()` returns the slot names value selectors read.
  - `classify_exit(code)` becomes the single canonical `select(code, values: &BTreeMap<Name, CanonicalJson>) -> Option<(labels, required)>`:
    - Exit family: as today.
    - Value family: `None` for a nonzero code. Otherwise every label whose projected field `accepts` holds. A source missing from `values` matches nothing, and the slot is still required as a common slot, so the result is `contract_failed`, never an empty set.
  - The live classifier and reuse re-derivation both call `select`.
- **The classifier** `classify_exit_outcome_set` becomes `classify_outcome_set(attempt, observations, contract, values)` (renamed with its result type, re-exported from `lib.rs:500`).
  - It runs physical failures first, then a value gate's nonzero exit through `classify` (`nonzero_exit`), then `contract.select`, then the required-slot check. It keeps `DuplicateObservation`.
  - Evidence is `Exit { exit_code }` or `Value`.
  - It stays pure: the caller supplies `values`.
- **The Waking** (`waking.rs:1475-1549`) loads the canonical JSON of each satisfied `selector_sources()` candidate before classification. It loads through the same content store that just preserved it. A load failure is the existing observation-failure path, not a contract failure.
- **The resolution builder.** `with_exit_outcome_set(set, code)` is replaced by one `with_outcome_set(set, OutcomeSelectionEvidence)`. It is used by the Waking, substitution, and the test helpers (`waking.rs:987`, `:1545`, `reuse_lookup.rs:651`, `cli …/reuse_tests.rs:182`).
- **Reuse.**
  - In `reuse_lookup.rs`, `Classification` (`:96`) becomes `(BTreeSet<Name>, OutcomeSelectionEvidence)`.
  - `reproduced` (`:359-385`) accepts a schema-4 source with `Value` evidence when `contract.select(0, values loaded from the source's recorded slots)` reproduces exactly the recorded labels and the resolved slot names. Witnesses then count (values, labels, evidence).
  - `record_substitution` (`reuse_decision.rs:619-662`) is unchanged.
- **The reuse key** (`reuse_key.rs:170-263`): `outcome_contract_value` encodes each label by family, as in Owner decision 1.

## 5. Implementation checklist

### Phase 1 — Tests first (red)

- [x] 1.1 **Classifier unit tests** (`crates/giwri-engine/src/admission_conformance/consumer_outcome_set_classification.rs`). Value family:
  - no match → `resolved`, `[]`, `Value` evidence;
  - one match;
  - overlap → union of labels and slots;
  - a missing selected outcome-specific slot → `contract_failed` `slot_missing`, no set;
  - a missing source → `contract_failed` `slot_missing`, no set;
  - a source refused by the adapter (malformed JSON; a shape violation) → `slot_adapter_failed`, no set;
  - nonzero exit → `execution_failed` `nonzero_exit`, no set;
  - timeout and signal → their physical detail;
  - `eq` on boolean, string and enum; `in`; `lt`/`le`/`gt`/`ge` at the boundaries; a nested `a.b.c` path;
  - `DuplicateObservation` still refused.
  
  The existing exit-family tests stay unchanged and green. The test pinning `NonExitSelector` (`:198-199`) is replaced.
- [x] 1.2 **Reference-model agreement** (new `crates/giwri-engine/src/admission_conformance/consumer_value_outcome_reference.rs`). Port every case of `spikes/admission-model/tests/outcome_classification.rs:45-180` that the production surface can express, with the same inputs. Assert the same disposition, detail, labels and exposed slots. For `compatible_reuse`, assert that reuse is not allowed across a renamed label or a forged label set, and that canonical reordering is allowed. Cases the surface refuses statically (`selector_cannot_depend_on_outcome_specific_slot`) are asserted against `validate_consumer_gate`.
- [x] 1.3 **`OutcomeContract` and reuse-key tests** (`activation.rs` and `reuse_key.rs` tests):
  - `new` accepts a value contract;
  - `select` for both families;
  - the canonical bytes of a value contract's `outcomes` member are pinned;
  - the existing exit-classified and unclassified key digests are pinned unchanged;
  - two value contracts that differ only in comparison, operand, path or outcome-specific slots give different keys;
  - authoring order does not change the key.
- [x] 1.4 **Waking tests** (`waking.rs` tests). A value-gated plan runs, and its schema-4 `ActivationResolution` decodes with `outcomes` and `Value` evidence. `record_terminal`'s group check accepts it. Replace `a_non_exit_selector_is_refused_before_any_process_runs` (`:6397-6414`) with this test. A value gate's nonzero exit records `execution_failed` and no resolution.
- [x] 1.5 **Reuse engine tests** (`reuse_lookup.rs`, `reuse_decision.rs`):
  - a value-classified source is found and lends its labels with `Value` evidence;
  - a source whose recorded labels the requesting contract does not reproduce is skipped (`no_source`);
  - a source with different resolved slots is skipped;
  - a non-resident source value → `source_absent` (Owner decision 3);
  - two sources with equal values but different evidence count as two witnesses;
  - the substituted resolution is schema 4 with the source's labels and `Value` evidence.
- [x] 1.6 **Shared projection and comparison regression** (`observed_condition.rs` tests): the existing `when` value-test cases pass through `ValueComparison::accepts` and the shared projection helper.
- [x] 1.7 **CLI in-process tests** (`crates/giwri-cli/src/awaken_command/consumer/`):
  - `condition_tests.rs:55-66`: the fixture goes back to `value` selectors, the comment "Value-selected outcomes are not executed yet" is removed, and its assertions are unchanged.
  - `reuse_tests.rs`: through the `record_substitution` seam, a value-gate hit admits its consumers the way a fresh result would, and the branch resumes settled.
  - `resume_tests.rs`: an interrupted value gate is relaunched once on `resume` and classified from its own new verdict. A resume of the settled child does no work.
- [x] 1.8 **Real-binary tests** (new `crates/giwri-cli/tests/consumer_value_outcome_execution.rs`, with fixtures under `tests/fixtures/`):
  - (a) a file JSON verdict routes the `when` consumers of the selected label only;
  - (b) a **stdout** JSON slot selects the outcome (fixture 11, "a stdout-selected outcome"); done 2026-11-29 after the owner allowed a stdout JSON slot (decision log, 2026-11-29 guarded-input entry), with a malformed and a shape-violating stdout verdict refused as for a file;
  - (c) two value labels co-hold, and each consumer is admitted exactly once;
  - (d) no match → `resolved` with an empty set, both label consumers are excluded, and the leaf appears only at quiescence;
  - (e) malformed JSON, and separately a shape violation → `contract_failed` `slot_adapter_failed`, no labels;
  - (f) a missing verdict → `slot_missing`;
  - (g) nonzero exit → `execution_failed` `nonzero_exit`;
  - (h) a matching label's outcome-specific slot is missing → `contract_failed`;
  - (i) `reuse = "exact"` on a value gate runs, and its `ReuseDecision` records a key and the `weak_runtime_identity` miss (decision log `:599`);
  - (j) `giwri resume` of the settled run reports no work, and `giwri why activation` on the gate prints its recorded label set.
- [x] 1.9 **The shipped examples, as tests** (`crates/giwri-cli/tests/bounded_review_execution.rs`, `feature_loop_execution.rs`, `feature_loop_overlay.rs`):
  - assert that each value gate's resolutions carry `Value` evidence and the scripted labels: `decide`; `plan_check`, `review_api`, `review_core` and `review`;
  - update any pinned slot or target names (for example `notes.md` → `notes.json`);
  - assert that the walkthrough leaves and visit counts are unchanged.
  
  These fail until Phase 6.

### Phase 2 — One contract, one classifier

- [x] 2.1 Make `OutcomeContract` family neutral (§4): an infallible `new`, `select`, `selector_sources`. Delete `OutcomeSetExitError::NonExitSelector`, its `Display` arm and its test.
- [x] 2.2 Replace `classify_exit_outcome_set` with `classify_outcome_set` and rename `OutcomeSetExitClassification`/`OutcomeSetExitError` to match. Update `lib.rs` re-exports and every caller.
- [x] 2.3 Make the projection helper shared. Delete `observed_condition::compares` in favour of `ValueComparison::accepts`.

### Phase 3 — Live classification and recording

- [x] 3.1 In `waking.rs`, load the JSON of satisfied selector-source candidates and classify through `classify_outcome_set`. Record the result with `with_outcome_set(set, evidence)`.
- [x] 3.2 Replace `ActivationResolution::with_exit_outcome_set` with `with_outcome_set(set, OutcomeSelectionEvidence)` at every caller.
- [x] 3.3 In `consumer.rs:1119-1123`, drop the `.refused_at` around `OutcomeContract::new`.

### Phase 4 — Exact reuse

- [x] 4.1 Reuse key: add the value spelling decided in Owner decision 1. Make `exact_comparison_record` `pub` and add `Display for OutputPath`, which the normalization then also uses.
- [x] 4.2 Reuse lookup: generalize `Classification`; make `reproduced` re-derive value evidence through `OutcomeContract::select`, reading source values with the trusted content-store load; apply the residency rule from Owner decision 3; make substitution lend the evidence it found.

### Phase 5 — Static model check (no code change expected)

- [x] 5.1 Confirm that `command_failure_dispositions` (`consumer_cohort.rs:244-260`), the result alphabet (`admission_results.rs:356-410`) and the reference-model conformance suite still pass unchanged. A divergence here is a finding: stop and report it. Do not adjust anything to absorb it.

### Phase 6 — Examples back to JSON verdicts

- [x] 6.1 `examples/bounded-review/ritual.toml:63-77`: `decide` writes its assessment and exits 0. Change `outcomes.revise`/`outcomes.done` to `{ value = "assessment.verdict", eq = … }` as in §2.2. Remove the comment at `:63-65`. In `README.md:24-27`, remove the paragraph about claiming exit codes.
- [x] 6.2 `examples/feature-loop/ritual.toml`:
  - `plan_check` gains `slots.verdict` (`{ ready: boolean }`) and `ready`/`revise` value selectors (`:84-91`, §2.3 `:279-282`);
  - `review_api` and `review_core` write `notes.json` (`{ approve: boolean }`) with `approve`/`changes` value selectors (`:156-174`, §2.3 `:367-370`);
  - `review`'s inputs read the `.json` notes;
  - `review` uses `decision.accept` selectors, with `feedback` still specific to `revise` (`:182-199`, §2.3 `:391-394`);
  - all scripted gates exit 0, and the test suites keep their exit selectors, as in the specimen.
  
  In `README.md:28-30`, remove the "Value selectors" note and keep the fan-out note.
- [x] 6.3 Run both example walkthroughs from their READMEs with the release binary. Update any printed outcome lines that changed.

### Phase 7 — Documentation

- [x] 7.1 `docs/authored-surface-schema.md`: remove "value-selector outcome contracts" from the refusal list (`:22`); remove the examples' exit-code workaround sentence (`:25`); replace `:460` with the runtime statement (both families classify, value selection is recorded as `{kind = "value"}`, reuse re-derives it).
- [x] 7.2 `docs/conditional-admission-record-freeze.md:222`: note on the "Selector classification" row the real-binary tests from 1.8 that now prove the value half.
- [x] 7.3 `DEFERRED.md:32-38`: remove the *Value selectors* bullet. Keep the *Fan-out* bullet. Retitle and reword the entry so it tracks only the fan-out.
- [x] 7.4 Decision log (`agent-plans/2026-11-08-consumer-admission-decision-log.md`): add an entry recording the owner answers from §3, the record/identity statement from §2, and the closure of plan `:1824`. In the consumer-admission plan, update the progress notes at `:1336` (the stdout-selected part of fixture 11 is done) and `:1433`, and mark the row at `:1824` resolved.

### Phase 8 — Validation

- [x] 8.1 Run `scripts/rules-check.sh`.
- [x] 8.2 Run `cargo fmt --all --check`.
- [x] 8.3 Run `cargo clippy --workspace --all-targets -- -D warnings -W clippy::pedantic` (or as `scripts/check.sh` invokes it).
- [x] 8.4 Run `cargo test --workspace`, plus the spike suite `cargo test --manifest-path spikes/admission-model/Cargo.toml`, which should be unchanged.
- [x] 8.5 Run `scripts/duplication.sh` (the classifier and reuse paths must not duplicate selection).
- [x] 8.6 Run `scripts/coverage.sh`: 100% lines and functions, and the documented region floor. Removing `NonExitSelector` and `compares` must leave no uncovered arm.
- [x] 8.7 Run `scripts/portable-check.sh`.
- [x] 8.8 Run `scripts/dylint.sh`.
- [x] 8.9 Run gates setsid-detached and poll with one background until-loop. After the final gate, run `cargo clean` in a disposable worktree. Set `**Status:** Complete` only when every non-deferred item is ticked.

## 6. Non-goals

- Expansion/Gather and the `feature-loop` fan-out.
- New comparison operators, non-scalar comparisons, or selectors over opaque (shape-less) JSON. Validation keeps refusing them.
- Mixing exit and value selectors on one gate. It stays refused.
- Any `why`/`report` text explaining *which* comparison selected a label. The recorded label set is what is rendered today. Add this only if a reader asks for it.
- Retiring the schema-3 singleton `with_value_outcome`/`with_exit_outcome` builders and decoders. That is outside this plan.
- Any change to admission, the scheduler, cohort counting, or the reference model.

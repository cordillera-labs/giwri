# Plan: Ritual composition, first slice — Alcoves, fills, static flattening

**Date:** 2026-12-05
**Status:** Complete
**Scope:**
- **What it adds.** A shared parent Ritual declares typed empty places (Alcoves). Project-owned Rituals restate the contract and fill them through a `fill` map in `giwri.toml`.
- **How it composes.** Each fill must first be valid on its own. Then one pure composer in `giwri-ritual` flattens the parent and its fills into one ordinary `ConsumerRitual`, and the existing validator validates it. Refusals are located in the file whose text is wrong.
- **What a run pins.** A composed GraphInstance pins every component text and a flattened-definition identity in its effective configuration snapshot. Reclamation keeps those texts, and resume never re-resolves a fill.
- **First-class fills.** A fill is checked, recorded and awakened on its own like any Ritual.
- **Conformance.** The example splits a feature loop into a parent plus `build` and `test` fills, and its execution matches a hand-written inline twin (DB-04).
- **Surface.** The change is additive and optional, with no `giwri_schema` bump.
**Consumes:** [`docs/ritual-composition-and-alcoves.md`](../docs/ritual-composition-and-alcoves.md) §2, §4, §5, §8 and §11 (owner decisions of 2026-12-05). Also the owner rulings of 2026-12-05 on review 1: tree-only contract inputs; Q1 approved with conditions; Q2 approved.
**Unblocks:** the dogfood SDLC loop (note §3); [`2026-12-05-alcove-graph-why-origin.md`](2026-12-05-alcove-graph-why-origin.md) (component-origin display, split out under §11.12).
**Does not implement:**
- **Contract and fill surface:**
  - `file` and `json` contract inputs (DEFERRED.md: they need a standalone-source design);
  - `standalone` sources other than `project.capture`;
  - conditional (`with`) contract outputs;
  - contract variance;
  - `collection` values.
- **Deferred owner decisions:** authority ceilings (§11.8); fill arguments and loops (§11.6); invocation-time fills and parent defaults (§11.2).
- **What a fill may contain:**
  - nested composition (a fill that declares Alcoves);
  - a fill with a fault overlay or metadata;
  - Alcoves in expansions or groups;
  - reading a contract input anywhere but an input's `from`, or reading one with `optional = true`.
- **Anchoring:** implicit anchoring of fill entries. A fill entry that reads no contract input is anchored only by the Alcove's `when` or `after`; without either it is refused.
- **Strict-cleanliness at fill nodes:** a `side_branch_per_visit` or `continuation_only_on_final_visit` report that exists only once a fill sits in a parent loop cannot be acknowledged by anyone in this slice. It leaves the composed graph unacknowledged under `check --strict` (DEFERRED.md; pinned by a test).
- **Status and history:**
  - the `ritual status` structured contract comparison (completed by `2026-12-08-human-cli-presentation-and-ritual-contract-status.md`; no contract-only digest);
  - per-component RitualRevision linking of a run (runs link the parent only);
  - recording each fill text's relation to the admission Capture (the parent's `matches_loaded_text` has no fill counterpart).
- **Display (second plan):**
  - component-origin display;
  - mapping non-refusal `check` reports to files;
  - `--json` static topology and overlay documents for composed definitions, which this slice refuses (§5).

## Design

### 1. Authored surface (additive)

**Parent: `[ritual.alcove.<name>]`.**

```toml
[ritual.alcove.build]
when             = { producer = "plan_check", outcome = "ready" }  # optional, as on a Summon
after            = ["implement"]                                   # optional, as on a Summon
input.source     = { kind = "tree", from = "implement.work" }      # tree only in this slice
output.artifacts = { kind = "tree" }                               # file | tree | json (+ shape)
output.log       = { kind = "file" }
outcomes         = ["pass", "fail"]
```

**Fill: `[ritual.contract]`.**

```toml
[ritual.contract]
input.source     = { kind = "tree", standalone = "project.capture" }
output.artifacts = { kind = "tree", from = "compile.dist" }
output.log       = { kind = "file", from = "compile.log" }
outcomes         = ["pass", "fail"]
result           = "compile"
```

**Where the declarations live (I11).** The `[ritual]` reader returns the Alcove or contract declarations *beside* the `ConsumerRitual`, and `ConsumerRitualDocument` holds them in one field, `composition: Option<CompositionDeclarations>`. That field is an enum, `Alcoves(BTreeMap<Name, Alcove>) | Contract(ImportedContract)`, so a document that declares both is unrepresentable and is refused at parse.

`ConsumerRitual` is unchanged, and `ValidatedConsumerRitual::validate(ConsumerRitual)` keeps its signature, so no `ConsumerRitual` literal needs an edit.

**The plain path refuses composition (review 2, nit 7).**
- `ConsumerRitualDocument.ritual` becomes private, with a borrowing `ritual()` accessor for identities and inspection.
- The only owned extraction is `into_plain(self) -> Result<ConsumerRitual, DefinitionError>`. It refuses a document that carries `composition` with `composition_requires_fills`, located at `ritual.alcove` or `ritual.contract`.
- A future `validate(document.into_plain()?)` therefore cannot silently drop Alcoves.
- Only the composer reads the declarations, through `composition()`.
- The churn is mechanical: the 13 `validate(document.ritual)` test call sites become `into_plain()`, and the other field reads become `ritual()`.

**Shared contract type.** `AlcoveContract { inputs: BTreeMap<Name, ValueContract>, outputs: BTreeMap<Name, ValueContract>, outcomes: BTreeSet<Name> }` is parsed by one reader on both sides:
- The parent's `Alcove` adds per-input `from`, and optional `when` and `after`. Both are pushed down onto the fill's entries (§3 step 6). `after` lets a parent anchor a fill with no outcome to write a `when` against, which keeps Capture Summons in fills usable (note §8: their natural home).
- The fill's `ImportedContract` adds per-input `standalone`, per-output `from`, and `result`.

Exact matching (§11.4) is `alcove.contract == fill.contract`, and a mismatch names the first differing member. Inputs must be `tree`; a `file`, `json` or `collection` input is refused at its key. Outputs may be `file`, `tree` or `json`, with an optional `shape`.

`with` is dropped from outputs. Aliasing makes the validator check conditional-slot deliverability directly on the real slot.

**Reserved names (I1, I5).** These rules apply to a document that declares Alcoves or a contract:
- **No `/` in names.** Every construct, Runtime and Alcove name must be free of `/`, refused at its key. Namespaced names are therefore unique by construction: `<alcove>/<name>` with neither part containing `/`. The visitor's inserts `assert!` uniqueness all the same.
- **Reserved member names.** Contract and Alcove member names may not be `state`, `iteration` or `disposition`, the same rule as Summon slots (`ritual.rs:1239`).
- **The `contract` producer.** In a fill, `contract` is a claimed producer name. Outside fills it stays an ordinary name, so no existing document changes meaning.

**`giwri.toml`: `fill` on `[ritual.<alias>]`.** The value maps an Alcove name to the alias of another bound Ritual, for example `fill = { build = "build", test = "test" }`. The project parser checks what is local to `giwri.toml`: each key is a `Name`, and each value names another bound alias, not the stanza's own. Anything else is `invalid_fill` at `ritual.<alias>.fill.<key>`.

**Normalization.** The parent's normalized definition covers its Alcoves, and a fill's covers its contract. Absent declarations add no members, so every existing identity stays byte-identical.

### 2. A fill on its own (note §10.6, §11.10; Q2 approved)

Every contract input declares a required `standalone` source, and in this slice that source is `project.capture` (B3, owner ruling A).

**Standalone runs.** The composer substitutes `contract.<name>` with `project.capture` and drops the contract. The result is an ordinary Ritual that `check`, `ritual record` and `awaken` all accept. A standalone run pins one text, since the flattening is a pure function of it.

**Entries.** A fill's `entries` matter only standalone.
- **The validator's rule** (`consumer_ritual_validation.rs:386-391`): a Summon *waits* if any first-visit alternative has a requirement, and the entries are exactly the Summons that do not wait. Reading `project.capture` is not waiting.
- **The fill's anchor points.** Every alternative of an entry is requirement-free. A non-entry has at least one alternative with a requirement.
- **No mixed alternatives in fills.** A requirement-free alternative of a Summon that has other alternatives would need a fixed-value predicate. A fill cannot write one: it has no `invocation.*`, and `contract.*` appears only as an input `from`. So in a fill, a non-entry requires some fill fact in *every* alternative.
- **Composition** uses this (§3, step 6). It drops the fill's `entries` and `name`, and the parent's entries are the composed graph's.

**Fill-local rules hold standalone too (review 2, N4).** These checks depend only on the fill's own text, so standalone mode runs them before it substitutes anything:
- `invalid_contract`: step 3 without the Alcove equality;
- `read_beyond_contract`: step 5. A direct `project.capture` read is indistinguishable after substitution, so the check must come first.

A fill that `check`, `ritual record` or `awaken` accepts on its own is therefore composable up to Alcove equality.

**Standalone validity is a precondition of composing (I8).** It guarantees that every command Summon resolves to a Runtime of its own fill, that its acknowledgements are fresh standalone, and that its entries are exactly its anchor points. It also lets push-down read the validator's own admission model instead of re-deriving requirements.

### 3. The composer (`giwri-ritual`, one canonical implementation)

`Composition::compose(root: &str, fills: &BTreeMap<Name /*alcove*/, &str>) -> Result<Composition, CompositionRefusal>` takes **texts**, as `DocumentIdentity::compute` does. Live and pinned loading both call it, and nothing else flattens.

A root with no composition declarations is *plain*: the flattened Ritual is the parse, and its identity is its normalized definition. A fill root is *standalone* (§2). A parent is *composed*, and goes through these steps:

1. **Preconditions** (`unsupported_composition`). Refused:
   - a fill that is itself a parent;
   - a fill that declares `[ritual.argument]`, which also excludes fill loops, since `max_visits` accepts only an invocation source;
   - a fill with `[fault_overlay]` or `[metadata]` (I9).

   Each fill must also validate standalone; its own refusal is reported, located in the fill.
2. **Fill resolution.** An Alcove with no fill is `missing_fill`, and a fill key naming no Alcove is `unknown_alcove`.
3. **Contract.** Equality failures are `contract_mismatch`, in the fill. `invalid_contract`, also in the fill, covers:
   - `result` naming no fill Summon, group or Gather whose declared outcome labels equal the contract's;
   - an output `from` naming no slot of a fill producer;
   - a body read of an undeclared contract input;
   - any use of `contract.*` other than as a Summon input's `from`, including `evidence-from`, Publish `from`, `when`, value tests, `contract.disposition`, `contract.state.*` and `contract.iteration.*` (I5, I6);
   - a `contract.*` input with `optional = true` (review 2, N3). Optional reads of bound sources can create `timing_dependent_input` reports at fill nodes, which nobody could acknowledge.

   Everything in this step except the Alcove equality also runs in standalone mode (§2).
4. **Parent references to an Alcove** (`invalid_alcove_reference`, in the parent). Refused: `{ exhausted = "<alcove>" }`, `<alcove>.state.*`, `<alcove>.iteration.*`, and any name beginning `<alcove>/`, the last being an imported internal. What remains is aliased:
   - `<alcove>.<output>` becomes the output's `from` slot;
   - `<alcove>.disposition`, `{ producer = "<alcove>", … }`, `after = ["<alcove>"]` and an acknowledgement keyed `<alcove>` become the result producer. `after` therefore means "after the result producer", not "after the whole fill".
5. **Reads beyond the contract** (`read_beyond_contract`, §11.7): a fill body that reads `invocation.*` or `project.capture`. Namespacing isolates every other name, because it renames every fill reference, declared or not.
6. **Rewrite**, in one renaming visitor:
   - **Namespacing.** Every fill construct, Runtime and acknowledgement key becomes `<alcove>/<name>`.
   - **Default push-down.** This applies to each fill **command** Summon; boundary Summons get neither default (I8).
     - **Runtime.** A Summon with no `runtime` gets its fill's `default-runtime` explicitly. Standalone validity guarantees the fill declares one, so the parent's default can never leak in.
     - **Diagnostic capture.** A Summon with no `diagnostic-capture` gets, explicitly, `summon.effective_diagnostic_capture(fill.diagnostic_capture, fill_runtime)`. That is computed per Summon with the fill's resolved Runtime, through the one canonical derivation (`giwri-grammar/src/ritual.rs:1338-1348`) (review 2 N7; review 3 N8).
       - **Why not the fill's Ritual-level value.** Writing that value (or `retain`) as the explicit Summon value would put it in the derivation's first arm and skip the second, in which a secret-bearing Runtime discards. A composed fill Summon on a credential-bearing Runtime would then durably retain stderr.
       - **Result.** Pushing down the already-derived effective value keeps the secret rule. A fill behaves the same standalone and composed, and the parent's Ritual-level value never reaches it.
   - **Aliasing**, as in step 4.
   - **Input substitution.** `contract.<name>` becomes the parent's bound source, itself already aliased. The bound source's contract, from the existing `input_contract`, must be `Some` and `tree`; otherwise the result is `alcove_binding_mismatch`, in the parent at the Alcove input (I6).
     - **Refused:** a disposition source (`input_contract` gives `None`), and JSON sources. Invocation arguments are JSON only (`argument.rs:38`), so no `invocation.*` binding passes.
     - **Accepted:** a tree-kind state source (`<entry>.state.x`), as note §8 intends, and `project.capture`.
     - **Outputs.** Each output's `from` slot is checked against the output contract with `validate_value_contract_compatibility`.
   - **Admission push-down (I7).** The Alcove's `when` is conjoined (`all`) onto exactly the fill's `entries`, and its `after` is appended to theirs.
     - **Why entries.** Standalone validity makes the entries the fill's anchor points (§2). A Summon whose only fill dependency is optional is one, and so is a Capture Summon, so both are covered.
     - **Why that suffices.** Every other fill Summon requires a fill fact in every alternative: fills cannot write fixed-value predicates, and they have no loops. So each is causally after a pushed-down entry.

   An entry that still waits for nothing after substitution and push-down surfaces from the validator as `invalid_entry` at a fill node, and is reported as `unanchored_imported_summon`, in the fill. That happens when the Alcove has neither `when` nor `after` and either the entry reads no contract input (a Capture Summon) or the Alcove's inputs are all bound to `project.capture`. The fix is the parent's: add `when` or `after` to the Alcove.

   The visitor destructures every struct exhaustively, with no `..`. The one string-typed reference, a `timing_dependent_input` qualifier (`ReportQualifier::Named`), is parsed as a value path and rewritten explicitly, with its own test (I4). Every other `Named` qualifier is a label and is left as written.
7. **Acknowledgements (B2, note §8; review 2 N1–N3).** The visitor records each flattened acknowledgement entry's origin: component, authored key and whether it was aliased. Entries are merged by union. Then the validator runs through a crate-private `validate_composed(flattened, exempt)`, which differs from `validate` only in which stale acknowledgements it refuses.
   - **Fill entries on the result producer are dropped.** A fill's `unhandled_outcome` and `unhandled_failure` entries keyed on its result producer exist only to keep it strict-clean standalone. Composed, the result's outcomes and dispositions are the Alcove's, and only the parent may acknowledge them (note §8). Without this drop, a fill's acknowledgement would hide a parent's genuinely unhandled `build: fail`, and the parent's strictness would depend on the fill (N1).
   - **Other fill entries keep strict staleness.** They are about internal reports that composition cannot remove: the parent cannot name or claim internals, and fills have no loops. They are fresh by the standalone precondition, so there is no fill exemption.
   - **Parent entries keyed `<alcove>`** are checked abstractly against the contract when parsed: only contract outcome labels and dispositions. Composed, such an entry that matches no report is refused as stale **only when the parent's own claimants alone cover the case**: the result producer's case has claimants whose `component_of` is the parent, and they cover it without any fill-component claimant (N2; review 3 N9).
     - **Exempt** (marks nothing): the case is claimed only by fill-internal nodes, or the case is absent under this fill. Which cases exist depends on the kind of the fill's result producer, for example whether a disposition case exists for a group, so refusing on absence would make one parent stale under one fill and fresh under another.
     - **Still caught:** an acknowledgement left behind after the parent added its own handler. When both the parent and the fill claim the case, the parent's claimants alone cover it, so the entry is stale.
   - **Parent `timing_dependent_input` qualifiers naming `<alcove>.<output>`** are checked abstractly: the output is in the contract, and the keyed parent node reads it optionally. They stay exempt from composed staleness. Whether such a read is timing-dependent depends on whether the output's producer is a fail-fast member, which the contract hides. So the same parent must validate under a fail-fast fill and under a single-Summon fill.
   - **Plain parent entries** about parent nodes keep today's strict rule.
   - **Reports only composition creates** at fill nodes (`side_branch_per_visit`, `continuation_only_on_final_visit` when an Alcove sits in a parent loop) have no acknowledger in this slice. No new acknowledgement form is added (N3; DEFERRED.md). `timing_dependent_input` at fill nodes cannot arise, because optional `contract.*` reads are refused (step 3).

   An exempt entry that matches nothing marks nothing. The origin map also locates acknowledgement refusals (I10).
8. **Identity (Q1 approved with conditions).** The **flattened-definition identity** is the `normalized-definition` digest of the flattened Ritual, from the existing normalizer refactored to take `&ConsumerRitual` plus `&DomainSchemas`. It answers "would these execute identically?". It is never used to associate a run with a RitualRevision: association keeps using the parent's normalized definition, unchanged. It never alone identifies a document that carries component labels (second plan).
9. **Located refusals, simplified.** `CompositionRefusal { code, component: Root | Fill(alcove) | Project, location, message }`, with no secondary location.
   - **Validator refusals** are relocated through the origin map: constructs are mapped by namespace, and acknowledgements by their recorded origin. A location in a fill has its prefix stripped.
   - **Messages** keep flattened names such as `build/compile`, and the file prefix says where to edit. The rendering guide states this.
   - **`missing_fill`** is located at `giwri.toml` `ritual.<alias>` when the parent is bound. Otherwise it is located at the parent's `ritual.alcove.<name>`, and its hint depends on the case:
     - with no project, "pass `--project`";
     - with a project where the parent is unbound, "bind it in `giwri.toml` with a `fill`".

**Origin.** A node's component is a function of its name and the Alcove set (`Composition::component_of`), which is exact because parents and fills cannot use `/`.

### 4. Pinning and retention (`giwri-engine`)

**Schema 3 of `EffectiveConfigurationSnapshot`.** It is schema 2 plus `composition = { flattened_definition, fills: [{ alcove, definition_text }] }`, sorted by Alcove.
- **No locators (I3).** It pins no alias, path or Grimoire. Renaming an alias changes no identity, and nothing later resolves through live `giwri.toml`.
- **Who writes it.** Only composed runs. Plain and standalone runs keep their exact schema 2 bytes. The decoder accepts 1, 2 and 3, each only in canonical spelling.

**One constructor (I2).** `with_invocation_values(entries, selection, values, composition: Option<PinnedComposition>)` is the only builder. `admit_execution_root_with_invocation` rebuilds the snapshot through it from `effective_configuration.composition()`, so schema 3 round-trips the equality check. It also takes the component texts and checks them:
- each text's digest equals its entry;
- the composition is recomputed with `giwri_ritual::Composition::compose` (`giwri-engine` already depends on `giwri-ritual`), and its flattened-definition identity must equal the pinned one, so a wrong composition can never be admitted and then fail to load (review 2, nit 4).

It preserves the texts in the same admission as the parent text.

**One reference list (B1).** `EffectiveConfigurationSnapshot::content_references()` returns argument values and fill `definition_text`s. It does *not* return `flattened_definition`, which is an identity and not a CAS object. The local CAS reclamation walk (`local_cas_reclamation/reference_walk.rs`) uses it in place of its inline `arguments()` walk, so a reclaim keeps every pinned fill text.

### 5. CLI: one loader, live and pinned

`document_loading` gains the canonical loader:

- **Live.** Read the root, find its binding (`binding_for_path`), read each fill alias's bound path, then `compose`.
  - **`awaken`** always has a project.
  - **`validate`, `graph` and `check`** use `--project` when it is given.
  - **`ritual record`** (review 2, N6) records a fill after standalone validation. A parent is recorded two ways:
    - **Fill bound** in the recording project: after validating the composition.
    - **No fill bound,** as in the shared parent's own repository: after parse plus the parent-local checks (review 3 N10):
      - the grammar rules;
      - the step-4 Alcove-reference refusals;
      - the abstract acknowledgement checks of step 7;
      - `alcove_binding_mismatch`, checking each Alcove input's bound source against its tree contract with the same `input_contract` derivation;
      - the plain validator's reference checks over the parent's own nodes.

      In those reference checks, parent references to an Alcove resolve against its contract as an *abstract producer*: `build.<output>` against the contract outputs (kind and shape), and `{ producer = "build", … }`, `build.disposition` and `after = ["build"]` against its outcome labels and dispositions. They therefore succeed, or are refused, without a fill.

    Graph-level validity of a parent always needs a fill, so `awaken`, `validate`, `graph` and `check` keep `missing_fill`. A recorded parent revision claims only what was checked, and `definition-revision-store.md` says so.
- **Pinned.** Branches on the snapshot.
  - **Schema 1 or 2** (plain or standalone): `compose(root, {})`, which handles both modes.
  - **Schema 3:** load the fill texts by digest, `compose`, and refuse unless the recomputed flattened-definition identity equals the pinned one.

  This replaces `pinned_definition`, which `PinnedRun::load` (resume, report and explain) and the overlay's `definition_document` use.
  - **`--json` refused for composed definitions (review 2, N5).** The static document and the overlay document of a composed definition are refused until the second plan. As things stand, an overlay's static document is "`giwri graph <definition_text>`", keyed by `normalized_definition` (`giwri-protocol/src/overlay.rs:34-40`). For a composed run that key names the parent alone, and two fills would yield different documents under it. Text-mode `graph` and `why` are unaffected.
  - **`graph <definition-text digest>`** of an Alcove-bearing text is refused with a pointer to the GraphInstance form.
  - **Left alone:** the `why` association check (`why_execution_command.rs:2312`). It uses `pinned_document` to parse the parent text only, which still works, and it must not gain a fill-text failure mode.
- **Rendering.** `<file>: <location>: <message>`, where the file is the component's bound path, `giwri.toml` for `Project`, or `fill <alcove> (pinned <digest>)`. In JSON it is a `file` member beside `location`.

### 6. Conformance example: `examples/composed-feature-loop/`

This is a new Ritual in feature-loop's shape, not a mechanical split, and its README says so.

- **Order of authoring (design check, I13).** Write `inline.ritual.toml` (names `build/compile`, `test/unit_tests` and so on; explicit `runtime = "build/busybox"`; pushed-down `when`s) and get it through `giwri check --strict` first. Only then split it into `sdlc.ritual.toml`, `build.ritual.toml` and `test.ritual.toml`.
- **Known adjustment.** In feature-loop, `escalate` reads `test_shards.disposition` as required. A `build` that fails on every visit means `test` never runs, so `escalate` reads `build.disposition` and `test.disposition` optionally, plus the build log.
- **Acknowledgements.** The parent acknowledges `implement`'s optional timing-dependent reads through `test.<output>`, which exercises the abstract check. The `build` fill acknowledges `compile: unhandled_outcome = ["fail"]` for its standalone strictness, and composition drops that entry because `compile` is the result producer (N1). The parent's `again` handles `build: fail`.
- **Harness (review 2, nit 6).**
  - `shipped_example::on_the_local_runtime` asserts one busybox source per file. It gains a per-file form, applied to each of the three component files and to the twin, whose three Runtimes each name busybox once.
  - `every_shipped_example_loads…` (`document_loading.rs:347`) reads only `examples/*/ritual.toml`. It also loads every example `giwri.toml` with fills through the live loader, plus each fill standalone.
  - `EXAMPLES` in `graph_command/tests.rs` gains the new example.
- **The split.** Parent Alcoves are `build` (tree `source` in; `artifacts` and `log` out; `pass`/`fail`) and `test` (tree `source` and `artifacts` in, the latter bound to `build.artifacts`; three reports out; `when = build pass`). Each fill has its own `busybox` Runtime, `entries`, and `standalone = "project.capture"`. `giwri.toml` binds all three with `fill = { build = "build", test = "test" }`.

`examples/feature-loop` is unchanged. The twin is a **regression oracle**: it encodes the composer's spelling choices. The independent evidence is execution-trace equivalence.

### 7. Doc amendments (note §10, review nits)

| Doc | Amendment |
| --- | --- |
| `authored-surface-schema.md` | New § *Alcoves and imported Rituals*: Alcove; contract; `contract.<name>` only as an input `from`; `standalone`; `result`; reserved forms; no `/` in composing documents; `after` meaning the result producer; acknowledgement rules; first-slice limits. § *`giwri.toml`*: `fill`, a binding pinned per run by text only. § *Two authored files*: the second execution-affecting configuration. § *Entries*: a fill's entries are its standalone roots and its composed push-down points. § *Admission*: an Alcove's `after`. § *Runtimes*: each fill's default applies to its own command Summons. § *Loops*: fills cannot loop yet. § *Deliberately open*: ceilings, fill arguments, file/json inputs, variance, `with`. |
| `roadmap.md`, `technical-spec.md` | The first slice is in V1; broader composition stays in Milestone 11. |
| `git-interoperability-and-lifecycle-hooks.md` § *Recursion* | Alcoves invert who names the import and keep the one-graph rule. |
| `definition-bundling-and-continuation-semantics.md` | DB-INV-05/DB-04 hold at the flattened-definition identity, and DB-04 is exercised by `examples/composed-feature-loop`. §4: the first multi-file form. |
| `workflow-definition-lineage.md` (~line 280) | A composed GraphInstance pins several texts through its snapshot. One parent revision elaborates differently under different fills. |
| `execution-identity-and-environment.md` | Configuration schema 3: `composition` carries no locator. The flattened-definition identity is not a revision association. |
| `storage-validation-and-verification.md` § *Local CAS reclamation* | The configuration's typed references include pinned fill texts. |
| `ritual-revision-tethering-semantics.md` | A composed run links only its parent; fills are pinned by text. |
| `definition-revision-store.md` | What `ritual record` validates for a fill, for a parent with a fill bound, and for a parent with none (parent-local checks only, and the revision claims no graph validity). Composition is a reference, never ancestry. |
| `history-identity-vocabulary.md` | Alcove and imported Ritual as terms; composition as cross-Grimoire reference. |
| `architecture-test-contract-assessment.md` | DB-04 evidence: the composed example's trace equivalence. |
| `ritual-composition-and-alcoves.md` | Status points at this plan. §11.12 narrowed to tree inputs. §5 identity renamed to flattened-definition identity, with the owner's conditions. §2/§3: `standalone`, outputs without `with`. §10.6/§10.7 resolved as in §2. §8: the acknowledgement rule as implemented; Capture Summons in fills need the Alcove's `when` or `after`; composition-only reports at fill nodes may leave a composed graph not strict-clean (DEFERRED.md). |
| `CLAUDE.md` | The index entry for the note: not draft-only any more, and pointing at this plan. |
| `examples/README.md` | Row for `composed-feature-loop/`. |

## Implementation checklist

### Step 1 — Tests first (red)

- [x] 1.1 **Grammar.**
  - Parsed: Alcove and contract declarations into `CompositionDeclarations`.
  - Refused at their keys:
    - a document declaring both;
    - an unknown key;
    - a non-`tree` input;
    - a `shape` on a non-JSON output;
    - a missing `outcomes`, `result`, `from` or `standalone`;
    - a `standalone` other than `project.capture`;
    - an Alcove colliding with a construct;
    - a `/` in any construct, Runtime or Alcove name of a composing document;
    - a member named `state`, `iteration` or `disposition`;
    - a construct named `contract` in a fill.
  - Unchanged: a plain document, including one with a Summon named `contract` and one with `/` in names.
  - `into_plain()` refuses a composing document with `composition_requires_fills`, and returns a plain one's Ritual.
- [x] 1.2 **`giwri.toml` `fill`.** It parses. `invalid_fill` for an unbound alias, the stanza's own alias, and a non-`Name` key. Bindings without `fill` are unchanged.
- [x] 1.3 **Identity invariants.**
  - Every shipped example's and fixture's normalized identities are byte-identical. Pin today's digests first.
  - An added Alcove or a changed `standalone` changes the identity.
  - A plain `compose` yields flattened = parse, and identity = normalized definition.
- [x] 1.4 **Composer, happy path.**
  - Namespacing of every construct kind, Runtimes and acknowledgement keys.
  - The `timing_dependent_input` qualifier rewrite.
  - Default push-down onto command Summons only, with a boundary Summon untouched.
  - `diagnostic-capture` push-down:
    - from a fill that declares one;
    - from a fill that declares none, under a parent that does: the fill's Summons get the derived default, not the parent's value;
    - **(N8)** for a fill Summon on a Runtime with secrets, in a fill whose Ritual-level value is `retain`: it stays `discard` composed, as it is standalone.
  - Aliasing of outputs, outcome, disposition, `after` and acknowledgement keys.
  - Substitution, including a contract input bound to another Alcove's output.
  - `when` and `after` push-down onto exactly the entries: an entry with an optional-only fill dependency; a Capture Summon entry under an Alcove with `when`, and under one with only `after`. A non-entry fill Summon receives nothing and is still admitted only after an entry.
  - A tree state source (`implement.state.work`) bound to a contract input is accepted.
  - Two Alcoves filled by one alias yield disjoint node sets.
  - The flattened Ritual validates.
- [x] 1.5 **Composer refusals.** Each asserts code, component and location.
  - `missing_fill` at `giwri.toml`; at the parent with the `--project` hint when there is no project; at the parent with the binding hint when the project leaves it unbound. Also `unknown_alcove`.
  - `contract_mismatch` (in the fill): input kind, output added, outcome label.
  - `alcove_binding_mismatch` (in the parent): an Alcove input bound to a disposition source, and to an `invocation.*` (JSON) source.
  - `invalid_contract`: undeclared contract read, result labels differ, output `from` not a slot, `evidence-from = "contract.x"`, Publish `from = "contract.x"`, `contract.disposition`, `contract.state.x`, `contract.iteration.number`, and `optional = true` on a `contract.*` read.
  - `invalid_alcove_reference`: `exhausted = "build"`, `build.state.x`, `build.iteration.number`, `build/compile.log` in the parent.
  - `read_beyond_contract`: `invocation.x` and `project.capture`. A fill reading a parent name is `unknown_producer`, located in the fill.
  - `unanchored_imported_summon`: a Capture Summon entry under an Alcove without `when`, and an Alcove bound only to `project.capture`.
  - `unsupported_composition`: a nested Alcove, fill arguments, a fill fault overlay, fill metadata.
  - A fill that is invalid standalone is refused with its own code, in the fill. This includes a fill with no `default-runtime` whose command Summon selects none, so the parent's default does not leak.
  - A validator refusal inside a fill is mapped to the fill file.
- [x] 1.6 **Acknowledgements (B2; review 2 N1–N3).**
  - **N1.** A parent with no `build: fail` handler, composed with the example `build` fill (which acknowledges `compile: unhandled_outcome = ["fail"]`), still reports `unhandled_outcome` at `build/compile`. With the parent's handler, the composition validates, and the dropped fill entry is not refused as stale.
  - **Other fill entries.** A fill entry on an internal node that composition leaves reported still marks it. One left stale is refused, located in the fill.
  - **N2/N9.** These cases are for a parent `build: unhandled_outcome = ["fail"]` (or `unhandled_failure` naming a disposition):
    - **Stale, refused as inline:** beside the parent's own `again` on `build: fail`.
    - **Stale:** when both the parent and a fill-internal node claim `fail`.
    - **Exempt:** when only a fill-internal node claims `fail`.
    - **Exempt:** a disposition acknowledgement whose disposition case is absent under this fill's result-producer kind.
  - **The abstract check.** A parent acknowledgement naming a label outside the contract is refused. A `timing_dependent_input` qualifier is refused when it names a non-contract output, or an output the keyed node does not read optionally. A valid one validates under a fail-fast test fill and under a single-Summon test fill.
  - **N3.** A fill with a side-branch Summon (`upload_log` reading `compile.log`), in an Alcove inside a parent loop, composes and validates. `check --strict` then fails on its `side_branch_per_visit` report, which nothing can acknowledge; that limitation is pinned here.
  - A stale plain-parent acknowledgement is still refused.
  - An acknowledgement refusal is located in the file that wrote it, parent or fill.
- [x] 1.7 **Standalone fill.**
  - `contract.*` becomes `project.capture`, and the result validates with the fill's own entries.
  - A standalone fill whose capture-reading root is not an entry is refused (`invalid_entry`).
  - **N4:** standalone `check`, `ritual record` and `awaken` refuse a `result` naming nothing, an output `from` that is not a slot, `contract.*` outside an input `from`, optional `contract.*`, and a direct `project.capture` read (`read_beyond_contract`), each located in the fill.
- [x] 1.8 **DB-04 regression oracle.** The flattened `examples/composed-feature-loop` equals the parse of `inline.ritual.toml`.
- [x] 1.9 **Engine.**
  - A schema 3 snapshot round-trips, and non-canonical spellings are refused.
  - Schema 2 bytes are unchanged without a composition.
  - Root admission of a schema 3 snapshot succeeds through the rebuild (I2), and refuses a fill text whose digest disagrees.
  - `content_references()` lists arguments and fill texts, and not the `flattened_definition` digest.
  - Admission refuses a schema 3 snapshot whose `flattened_definition` disagrees with the recomputed composition.
  - **Reclamation (B1):** a reclaim of a store holding a composed run keeps every fill text, and the run still resumes afterwards.
- [x] 1.10 **CLI.**
  - `check --project` of the parent passes. A broken fill reports `<fill path>: <location>`, in text and JSON.
  - A pinned refusal renders as `fill <alcove> (pinned <digest>)`.
  - `graph --json` of a composed definition, and the JSON overlay of a composed run, are refused with a pointer to the second plan's form. Text mode renders.
  - `awaken` of the composed example (local runtime, as `feature_loop_execution.rs`) records schema 3 and the same visit trace as awakening the inline twin.
  - Resume continues under the pinned texts after the fill file is edited, after it is deleted, and after the `giwri.toml` `fill` map is changed.
  - A pinned identity mismatch is refused.
  - `awaken build.ritual.toml` runs standalone.
  - `ritual record` of the parent validates under the fill, and of a fill validates standalone.
  - **N6:** `ritual record` of the parent in a project with no fill bound records it after the parent-local checks. A parent-local error, such as `build.state.x`, is refused there. `awaken` of the same unbound parent is `missing_fill`.
  - **N10:** with no fill bound:
    - an Alcove input bound to a JSON source (`invocation.x`) is refused as `alcove_binding_mismatch`;
    - a parent reading an undeclared Alcove output (`build.nope`), or routing on an outcome outside the contract, is refused;
    - valid `build.artifacts`, `{ producer = "build", outcome = "fail" }` and `after = ["build"]` references are accepted.
  - A resume of a plain run and of a standalone fill run loads through the pinned loader's schema 2 branch.
  - `graph <instance>` of a composed run loads. `graph <definition-text>` of the parent text is refused with the pointer.

### Step 2 — Grammar

- [x] 2.1 Vocabulary constants for `alcove`, `contract`, their keys and `fill`.
- [x] 2.2 `AlcoveContract`, `Alcove` (with `when` and `after`), `ImportedContract`, `CompositionDeclarations`, and the reader returning them beside `ConsumerRitual` into `ConsumerRitualDocument.composition`. Make `ritual` private, add `ritual()`, `composition()` and `into_plain()`, and update call sites mechanically.
- [x] 2.3 Name claims, the `/` refusal, and reserved member names in composing documents.
- [x] 2.4 `RitualBinding.fill` and `invalid_fill`.

### Step 3 — Normalization

- [x] 3.1 `normalized_consumer_ritual_record` over `&ConsumerRitual` plus `&DomainSchemas`, with the document entry point adding the composition members. Members are absent when empty, and the 1.3 digests are unchanged.

### Step 4 — Composer

- [x] 4.1 `composition` module: `Composition`, `Component`, `CompositionRefusal` and its codes. Add the codes to the CLI error-code table.
- [x] 4.2 Preconditions, including standalone validation of each fill; fill resolution; contract equality and well-formedness; parent Alcove-reference refusals; reads beyond the contract. The fill-local checks are shared with standalone mode.
- [x] 4.3 The exhaustive renaming visitor: namespacing; command-only Runtime and effective diagnostic-capture push-down; aliasing; substitution with the tree-contract check (`alcove_binding_mismatch`); entry `when`/`after` push-down; and the qualifier rewrite.
- [x] 4.4 Acknowledgements: origin map, drop of result-producer fill entries, union merge, the abstract parent checks, and `validate_composed` with the claimant-based exemption for `<alcove>` keys and the aliased-qualifier exemption.
- [x] 4.5 Standalone mode (fill-local checks first), refusal relocation (including `unanchored_imported_summon`), the flattened-definition identity, and `component_of`.
- [x] 4.6 The parent-local check entry point for `ritual record` without a fill (N6): Alcove references resolved against the contract as an abstract producer, and `alcove_binding_mismatch` included (N10).

### Step 5 — Engine

- [x] 5.1 Snapshot schema 3 through the one constructor, its decoder, and `content_references()`.
- [x] 5.2 Admission rebuilds through the constructor, verifies the fill texts and the recomputed flattened-definition identity, and preserves the texts.
- [x] 5.3 The reclaim walk uses `content_references()`.

### Step 6 — CLI

- [x] 6.1 The live loader in `validate`, `graph`, `check` and `awaken`; `awaken` writes schema 3 and hands the fill texts to admission.
- [x] 6.2 The pinned loader replacing `pinned_definition` (`PinnedRun::load`, overlay `definition_document`), with its schema 2 and schema 3 branches; the `graph <definition-text>` refusal; and the `--json` static and overlay refusal for composed definitions.
- [x] 6.3 `ritual record` through the loader, including the unbound-parent path, and per-file rendering of refusals in text and JSON.

### Step 7 — Conformance example

- [x] 7.1 Author `inline.ritual.toml` and pass `check --strict`. Then split it into the three files, `giwri.toml` and the README (Design §6).
- [x] 7.2 The execution test beside `feature_loop_execution.rs`, using the per-file `shipped_example` form. Extend `every_shipped_example_loads…` and `graph_command` `EXAMPLES`.

### Step 8 — Docs and deferrals

- [x] 8.1 Every amendment in Design §7, including narrowing note §11.12 to tree inputs.
- [x] 8.2 Confirm the DEFERRED.md entries already in the branch: file/json contract inputs, the `ritual status` contract digest, and composition-only reports at fill nodes (added in revision 3).

### Step 9 — Validation

- [x] 9.1 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`. It runs `pre-commit.sh --all` (rules and architecture checks, duplication, `cargo fmt --check`), Clippy with warnings denied under the workspace's `pedantic = "deny"`, the full workspace tests, and `scripts/coverage.sh` (100% lines and functions, plus the documented region gate). Fix all failures.
- [x] 9.2 `scripts/dylint.sh` and `scripts/portable-check.sh`, which `check.sh` does not run. Fix all failures.
- [x] 9.3 Set **Status:** Complete only after 9.1–9.2 pass. Run `cargo clean` afterwards.

## Owner decisions recorded

1. **Q1, approved with conditions.** The flattened-definition identity is the normalized digest of the flattened Ritual. It is never used for RitualRevision association, and never alone identifies a document carrying component labels.
2. **Q2, approved.** `standalone` is required on every contract input.
3. **B3, option A.** Tree contract inputs only. File and json inputs are deferred to DEFERRED.md.

## Revision 2 changes

The findings are review 1's (`alcove-plan-review-1.md`). § is this plan.

| Finding | Addressed in |
| --- | --- |
| B1 reclamation | §4 *One reference list*; 1.9; 5.1, 5.3; §7 storage doc |
| B2 acknowledgements | §3 step 7 (origin map, fill exemption, abstract parent check restored); 1.6; 4.4; §6 example exercises both |
| B3 file/json inputs | Owner ruling A: §1 tree-only, §2, *Does not implement*; DEFERRED.md entry; note §11.12 narrowed (8.1, and in this commit) |
| I1 `/` collisions | §1 *Reserved names*; 1.1; 2.3; `composition_name_collision` removed |
| I2 schema-3 admission | §4 *One constructor*; 1.9; 5.2 |
| I3 alias pinned | §4: `{alcove, definition_text}` only; pinned rendering by Alcove |
| I4 string qualifiers | §3 step 6, explicit rewrite; 1.4 |
| I5 reserved forms | §1 reserved member names; §3 steps 3 and 4; 1.5 |
| I6 undefined substitutions | §3 step 3 (`contract.*` only as input `from`); step 6 (tree-contract check refuses disposition and JSON) |
| I7 push-down | §3 step 6, defined as the fill's entries via the standalone admission model; 1.4, 1.5 |
| I8 runtime defaults | §2 standalone precondition; command-only push-down; 1.4, 1.5 |
| I9 overlay and metadata | §3 step 1; 1.5 |
| I10 refusal mapping | §3 steps 7 and 9 (origin map); 1.6. Non-refusal report mapping moved to *Does not implement* (second plan) |
| I11 wrapper type | §1 *Where the declarations live*; guard and literal edits removed |
| I12 P2 identity | Second plan, revision 2 |
| I13 example | §6 *Order of authoring*, `escalate` adjustment, README note |
| Nits | `resume.rs` claim removed (§5); `why` association left alone (§5); fill Capture relation in *Does not implement*; `missing_fill` both locations (§3 step 9); DEFERRED.md entries; doc rows added (§7); message naming documented (§3 step 9); 1.8 renamed regression oracle with digest/topology asserts dropped; `after` meaning (§3 step 4) |
| Test gaps | 1.5, 1.6, 1.9, 1.10 (resume after fill-map change and after fill deletion) |
| Scope cuts | `why` rewiring dropped; secondary locations removed |

## Revision 3 changes

The findings are review 2's (`alcove-plan-review-2.md`). § is this plan, and P2 is the second plan.

| Finding | Addressed in |
| --- | --- |
| N1 fill acks hide parent reports | §3 step 7: fill entries on the result producer are dropped, and the blanket fill exemption is deleted; §6; 1.6 (red test); 4.4 |
| N2 alias-keyed staleness | §3 step 7: exempt only when a fill-internal claimant explains the missing report; 1.6; 4.4. Aliased `timing_dependent_input` qualifiers stay exempt (see the end of this section) |
| N3 unacknowledgeable fill reports | §3 step 3: optional `contract.*` refused. Side-branch and final-visit reports: *Does not implement*, DEFERRED.md entry, §7 note row, and a pinning test in 1.6; no new acknowledgement form |
| N4 standalone skips fill-local rules | §2 *Fill-local rules hold standalone too*; §3 step 3; 1.7; 4.5 |
| N5 overlay pairing | §5: composed `--json` static and overlay documents refused; 1.10; 6.2. P2 revision 3 defines the fetch path, protocol comments and overlay schema bump |
| N6 recording a shared parent | §5 `ritual record` without a fill (parent-local checks); §7 `definition-revision-store.md` row; 1.10; 4.6; 6.3. `missing_fill` kept for `awaken`, `validate`, `graph` and `check` |
| N7 diagnostic capture leak | §3 step 6: effective value with an explicit system-default fallback; 1.4 |
| Nit 1 quantifier | §2 *Entries* (the code's rule and why fills have no mixed alternatives); §3 step 6; 1.4 |
| Nit 2 Capture in fills | Alcove `after` added (§1, §3 step 6, 1.4, 2.2). It was small: one list appended during push-down. Capture-in-fill is therefore supported under `when` or `after`, needs no DEFERRED.md entry, and gets a note §8 row in §7 |
| Nit 3 state sources | §3 step 6 wording: tree state sources accepted; 1.4 test |
| Nit 4 admission composition check | §4: recompute via `Composition::compose` at admission; 1.9; 5.2 |
| Nit 5 uncovered rules | 1.5 (`iteration` forms), 1.6 (abstract `timing_dependent_input` rule), 1.4 (diagnostic capture), 1.10 (pinned rendering), 1.9 (`content_references()` excludes `flattened_definition`) |
| Nit 6 harness | §6 *Harness*; 7.2 |
| Nit 7 plain path | §1 *The plain path refuses composition* (`into_plain()`); 1.1; 2.2 |
| Nit 8 wording | `alcove_binding_mismatch` for the parent case (§3 step 6, 1.5); `missing_fill` hints (§3 step 9, 1.5); pinned loader schema 2 branch (§5, 1.10); P2 1.2 clarified |

**Not taken as written:**
- **N2, aliased `timing_dependent_input` qualifiers.** The claimant rule cannot apply, because timing reports have no claimants. Whether such a read is timing-dependent depends on whether the hidden output producer is a fail-fast member. So these parent qualifiers stay exempt after the abstract check, which keeps note §8's "valid for every fill". Alcove-keyed entries follow N2 as directed.
- **Nit 3, "a tree `invocation.*` binding leaves entries unanchored".** It cannot occur: invocation arguments are JSON only (`argument.rs:38`), so the tree check refuses the binding as `alcove_binding_mismatch`.

## Revision 3 changes, review 3 addendum

| Finding | Addressed in |
| --- | --- |
| N8 (blocker) diagnostic-capture push-down bypassed the secret rule | §3 step 6 *Diagnostic capture*: push down `summon.effective_diagnostic_capture(fill.diagnostic_capture, fill_runtime)` per Summon; 1.4 (a secret-bearing Runtime stays `discard` composed) |
| N9 claimant-based exemption | §3 step 7: stale only when the parent-component claimants alone cover the case; exempt when the case is absent or fill-claimed; 1.6 (absent disposition case; case claimed by both) |
| N10 parent-local checks | §5 `ritual record` without a fill: Alcove references as an abstract producer, plus `alcove_binding_mismatch`; 4.6; 1.10 (JSON-bound input with no fill) |

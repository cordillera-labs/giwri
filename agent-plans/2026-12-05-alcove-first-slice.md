# Plan: Ritual composition, first slice — Alcoves, fills, static flattening

**Date:** 2026-12-05
**Status:** Not Started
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
  - reading a contract input anywhere but an input's `from`.
- **Anchoring:** implicit anchoring of fill entries by `after` on the bound-input producers. A fill entry that no `when` or contract read anchors is refused.
- **Status and history:**
  - the `ritual status` contract digest (§11.4; DEFERRED.md);
  - per-component RitualRevision linking of a run (runs link the parent only);
  - recording each fill text's relation to the admission Capture (the parent's `matches_loaded_text` has no fill counterpart).
- **Display (second plan):** component-origin display, and mapping non-refusal `check` reports to files.

## Design

### 1. Authored surface (additive)

**Parent: `[ritual.alcove.<name>]`.**

```toml
[ritual.alcove.build]
when             = { producer = "plan_check", outcome = "ready" }  # optional, as on a Summon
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

`ConsumerRitual` is unchanged, and `ValidatedConsumerRitual::validate(ConsumerRitual)` keeps its signature. Unflattened declarations cannot reach it, so there is no guard and no edit to any `ConsumerRitual` literal.

**Shared contract type.** `AlcoveContract { inputs: BTreeMap<Name, ValueContract>, outputs: BTreeMap<Name, ValueContract>, outcomes: BTreeSet<Name> }` is parsed by one reader on both sides:
- The parent's `Alcove` adds per-input `from` and an optional `when`.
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

**Entries.** A fill's `entries` matter only standalone. The schema rule that reading `project.capture` is not waiting makes them exactly the fill Summons with a requirement-free first-visit alternative: its *anchor points*. Composition uses that fact (§3, step 6). It drops the fill's `entries` and `name`, and the parent's entries are the composed graph's.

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
   - any use of `contract.*` other than as a Summon input's `from`, including `evidence-from`, Publish `from`, `when`, value tests, `contract.disposition`, `contract.state.*` and `contract.iteration.*` (I5, I6).
4. **Parent references to an Alcove** (`invalid_alcove_reference`, in the parent). Refused: `{ exhausted = "<alcove>" }`, `<alcove>.state.*`, `<alcove>.iteration.*`, and any name beginning `<alcove>/`, the last being an imported internal. What remains is aliased:
   - `<alcove>.<output>` becomes the output's `from` slot;
   - `<alcove>.disposition`, `{ producer = "<alcove>", … }`, `after = ["<alcove>"]` and an acknowledgement keyed `<alcove>` become the result producer. `after` therefore means "after the result producer", not "after the whole fill".
5. **Reads beyond the contract** (`read_beyond_contract`, §11.7): a fill body that reads `invocation.*` or `project.capture`. Namespacing isolates every other name, because it renames every fill reference, declared or not.
6. **Rewrite**, in one renaming visitor:
   - **Namespacing.** Every fill construct, Runtime and acknowledgement key becomes `<alcove>/<name>`.
   - **Default push-down.** Each fill **command** Summon with no `runtime` gets its fill's `default-runtime` explicitly, and likewise `diagnostic-capture`. Boundary Summons never get a runtime (I8). Standalone validity guarantees the fill declares one, so the parent's default can never leak in.
   - **Aliasing**, as in step 4.
   - **Input substitution.** `contract.<name>` becomes the parent's bound source, itself already aliased. The bound source's contract, from the existing `input_contract`, must be `Some` and `tree`. Otherwise the result is `contract_mismatch`, in the parent at the Alcove input, which covers a disposition, JSON or state source (I6). Each output's `from` slot is checked against the output contract with `validate_value_contract_compatibility`.
   - **`when` push-down (I7).** The Alcove's `when` is conjoined (`all`) onto exactly the fill's `entries`. Standalone validity makes those the anchor points, the Summons with a requirement-free alternative in the validator's admission model. A Summon whose only fill dependency is optional, and a Capture Summon, are anchor points too, so they are covered. Every other fill Summon requires some fill fact in every first-visit alternative, and fills have no loops, so each is causally after a pushed-down entry.

   An entry that still waits for nothing after substitution and push-down surfaces from the validator as `invalid_entry` at a fill node. It is reported as `unanchored_imported_summon`, in the fill. Two typical causes: the Alcove has no `when` and the entry reads no contract input (a Capture Summon), or the Alcove's inputs are all bound to `project.capture`.

   The visitor destructures every struct exhaustively, with no `..`. The one string-typed reference, a `timing_dependent_input` qualifier (`ReportQualifier::Named`), is parsed as a value path and rewritten explicitly, with its own test (I4). Every other `Named` qualifier is a label and is left as written.
7. **Acknowledgements (B2, note §8 restored).** The visitor records each flattened acknowledgement entry's origin: component, authored key and whether it was aliased. Entries are merged by union. Then the validator runs through a crate-private `validate_composed(flattened, exempt)`, which differs from `validate` only in which stale acknowledgements it refuses.
   - **Fill entries** are fresh by the standalone precondition. Composed, one may be moot because the parent now handles its report, for example `compile: unhandled_outcome = ["fail"]` once the parent's `again` routes `build: fail`. Exempt from staleness.
   - **Parent entries that reach an Alcove through aliasing** (keyed by `<alcove>`, or a `timing_dependent_input` naming `<alcove>.<output>`) are checked abstractly, against the contract, when parsed. A key `<alcove>` may name only contract outcome labels and dispositions. A `timing_dependent_input` qualifier must name a contract output that the keyed node reads optionally. Such entries are exempt from composed staleness, so they are never stale under one fill only.
   - **Plain parent entries** about parent nodes keep today's strict staleness rule.

   An exempt entry that matches nothing marks nothing. The origin map also locates acknowledgement refusals (I10).
8. **Identity (Q1 approved with conditions).** The **flattened-definition identity** is the `normalized-definition` digest of the flattened Ritual, from the existing normalizer refactored to take `&ConsumerRitual` plus `&DomainSchemas`. It answers "would these execute identically?". It is never used to associate a run with a RitualRevision: association keeps using the parent's normalized definition, unchanged. It never alone identifies a document that carries component labels (second plan).
9. **Located refusals, simplified.** `CompositionRefusal { code, component: Root | Fill(alcove) | Project, location, message }`, with no secondary location.
   - **Validator refusals** are relocated through the origin map: constructs are mapped by namespace, and acknowledgements by their recorded origin. A location in a fill has its prefix stripped.
   - **Messages** keep flattened names such as `build/compile`, and the file prefix says where to edit. The rendering guide states this.
   - **`missing_fill`** is located at `giwri.toml` `ritual.<alias>` when the parent is bound. Otherwise it is located at the parent's `ritual.alcove.<name>`, with a hint to pass `--project`.

**Origin.** A node's component is a function of its name and the Alcove set (`Composition::component_of`), which is exact because parents and fills cannot use `/`.

### 4. Pinning and retention (`giwri-engine`)

**Schema 3 of `EffectiveConfigurationSnapshot`.** It is schema 2 plus `composition = { flattened_definition, fills: [{ alcove, definition_text }] }`, sorted by Alcove.
- **No locators (I3).** It pins no alias, path or Grimoire. Renaming an alias changes no identity, and nothing later resolves through live `giwri.toml`.
- **Who writes it.** Only composed runs. Plain and standalone runs keep their exact schema 2 bytes. The decoder accepts 1, 2 and 3, each only in canonical spelling.

**One constructor (I2).** `with_invocation_values(entries, selection, values, composition: Option<PinnedComposition>)` is the only builder. `admit_execution_root_with_invocation` rebuilds the snapshot through it from `effective_configuration.composition()`, so schema 3 round-trips the equality check. It also takes the component texts, refuses unless each digest equals its entry, and preserves them in the same admission as the parent text.

**One reference list (B1).** `EffectiveConfigurationSnapshot::content_references()` returns argument values and fill `definition_text`s. The local CAS reclamation walk (`local_cas_reclamation/reference_walk.rs`) uses it in place of its inline `arguments()` walk, so a reclaim keeps every pinned fill text.

### 5. CLI: one loader, live and pinned

`document_loading` gains the canonical loader:

- **Live.** Read the root, find its binding (`binding_for_path`), read each fill alias's bound path, then `compose`.
  - **`awaken`** always has a project.
  - **`validate`, `graph` and `check`** use `--project` when it is given.
  - **`ritual record`** validates a parent under the recording project's fill, and a fill standalone.
- **Pinned.** Load the parent text and the snapshot's fill texts by digest, then `compose`. Refuse unless the recomputed flattened-definition identity equals the pinned one. This replaces `pinned_definition`, which `PinnedRun::load` (resume, report and explain) and the overlay's `definition_document` use.
  - **`graph <definition-text digest>`** of an Alcove-bearing text is refused with a pointer to the GraphInstance form.
  - **Left alone:** the `why` association check (`why_execution_command.rs:2312`). It uses `pinned_document` to parse the parent text only, which still works, and it must not gain a fill-text failure mode.
- **Rendering.** `<file>: <location>: <message>`, where the file is the component's bound path, `giwri.toml` for `Project`, or `fill <alcove> (pinned <digest>)`. In JSON it is a `file` member beside `location`.

### 6. Conformance example: `examples/composed-feature-loop/`

This is a new Ritual in feature-loop's shape, not a mechanical split, and its README says so.

- **Order of authoring (design check, I13).** Write `inline.ritual.toml` (names `build/compile`, `test/unit_tests` and so on; explicit `runtime = "build/busybox"`; pushed-down `when`s) and get it through `giwri check --strict` first. Only then split it into `sdlc.ritual.toml`, `build.ritual.toml` and `test.ritual.toml`.
- **Known adjustment.** In feature-loop, `escalate` reads `test_shards.disposition` as required. A `build` that fails on every visit means `test` never runs, so `escalate` reads `build.disposition` and `test.disposition` optionally, plus the build log.
- **Acknowledgements.** The parent acknowledges `implement`'s optional timing-dependent reads through `test.<output>`, which exercises the abstract check. The `build` fill acknowledges `compile: unhandled_outcome = ["fail"]` for its standalone strictness, which exercises the moot-acknowledgement exemption.
- **The split.** Parent Alcoves are `build` (tree `source` in; `artifacts` and `log` out; `pass`/`fail`) and `test` (tree `source` and `artifacts` in, the latter bound to `build.artifacts`; three reports out; `when = build pass`). Each fill has its own `busybox` Runtime, `entries`, and `standalone = "project.capture"`. `giwri.toml` binds all three with `fill = { build = "build", test = "test" }`.

`examples/feature-loop` is unchanged. The twin is a **regression oracle**: it encodes the composer's spelling choices. The independent evidence is execution-trace equivalence.

### 7. Doc amendments (note §10, review nits)

| Doc | Amendment |
| --- | --- |
| `authored-surface-schema.md` | New § *Alcoves and imported Rituals*: Alcove; contract; `contract.<name>` only as an input `from`; `standalone`; `result`; reserved forms; no `/` in composing documents; `after` meaning the result producer; acknowledgement rules; first-slice limits. § *`giwri.toml`*: `fill`, a binding pinned per run by text only. § *Two authored files*: the second execution-affecting configuration. § *Entries*: a fill's entries are its standalone roots and its composed push-down points. § *Runtimes*: each fill's default applies to its own command Summons. § *Loops*: fills cannot loop yet. § *Deliberately open*: ceilings, fill arguments, file/json inputs, variance, `with`. |
| `roadmap.md`, `technical-spec.md` | The first slice is in V1; broader composition stays in Milestone 11. |
| `git-interoperability-and-lifecycle-hooks.md` § *Recursion* | Alcoves invert who names the import and keep the one-graph rule. |
| `definition-bundling-and-continuation-semantics.md` | DB-INV-05/DB-04 hold at the flattened-definition identity, and DB-04 is exercised by `examples/composed-feature-loop`. §4: the first multi-file form. |
| `workflow-definition-lineage.md` (~line 280) | A composed GraphInstance pins several texts through its snapshot. One parent revision elaborates differently under different fills. |
| `execution-identity-and-environment.md` | Configuration schema 3: `composition` carries no locator. The flattened-definition identity is not a revision association. |
| `storage-validation-and-verification.md` § *Local CAS reclamation* | The configuration's typed references include pinned fill texts. |
| `ritual-revision-tethering-semantics.md` | A composed run links only its parent; fills are pinned by text. |
| `definition-revision-store.md` | What `ritual record` validates for a parent and for a fill. Composition is a reference, never ancestry. |
| `history-identity-vocabulary.md` | Alcove and imported Ritual as terms; composition as cross-Grimoire reference. |
| `architecture-test-contract-assessment.md` | DB-04 evidence: the composed example's trace equivalence. |
| `ritual-composition-and-alcoves.md` | Status points at this plan. §11.12 narrowed to tree inputs. §5 identity renamed to flattened-definition identity, with the owner's conditions. §2/§3: `standalone`, outputs without `with`. §10.6/§10.7 resolved as in §2. §8: the acknowledgement rule as implemented. |
| `CLAUDE.md` | The index entry for the note: not draft-only any more, and pointing at this plan. |
| `examples/README.md` | Row for `composed-feature-loop/`. |

## Implementation checklist

### Step 1 — Tests first (red)

- [ ] 1.1 **Grammar.**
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
- [ ] 1.2 **`giwri.toml` `fill`.** It parses. `invalid_fill` for an unbound alias, the stanza's own alias, and a non-`Name` key. Bindings without `fill` are unchanged.
- [ ] 1.3 **Identity invariants.**
  - Every shipped example's and fixture's normalized identities are byte-identical. Pin today's digests first.
  - An added Alcove or a changed `standalone` changes the identity.
  - A plain `compose` yields flattened = parse, and identity = normalized definition.
- [ ] 1.4 **Composer, happy path.**
  - Namespacing of every construct kind, Runtimes and acknowledgement keys.
  - The `timing_dependent_input` qualifier rewrite.
  - Default push-down onto command Summons only, with a boundary Summon untouched.
  - Aliasing of outputs, outcome, disposition, `after` and acknowledgement keys.
  - Substitution, including a contract input bound to another Alcove's output.
  - `when` push-down onto exactly the entries: one with an optional-only fill dependency, and a Capture Summon entry under an Alcove with `when`.
  - Two Alcoves filled by one alias yield disjoint node sets.
  - The flattened Ritual validates.
- [ ] 1.5 **Composer refusals.** Each asserts code, component and location.
  - `missing_fill` at `giwri.toml` and, without a project, at the parent; `unknown_alcove`.
  - `contract_mismatch`: input kind, output added, outcome label, and an Alcove input bound to a disposition or JSON source.
  - `invalid_contract`: undeclared contract read, result labels differ, output `from` not a slot, `evidence-from = "contract.x"`, Publish `from = "contract.x"`, `contract.disposition`, `contract.state.x`.
  - `invalid_alcove_reference`: `exhausted = "build"`, `build.state.x`, `build/compile.log` in the parent.
  - `read_beyond_contract`: `invocation.x` and `project.capture`. A fill reading a parent name is `unknown_producer`, located in the fill.
  - `unanchored_imported_summon`: a Capture Summon entry under an Alcove without `when`, and an Alcove bound only to `project.capture`.
  - `unsupported_composition`: a nested Alcove, fill arguments, a fill fault overlay, fill metadata.
  - A fill that is invalid standalone is refused with its own code, in the fill. This includes a fill with no `default-runtime` whose command Summon selects none, so the parent's default does not leak.
  - A validator refusal inside a fill is mapped to the fill file.
- [ ] 1.6 **Acknowledgements (B2).**
  - A fill acknowledgement made moot by the parent's handler is not refused, and the composition validates.
  - A parent `timing_dependent_input` acknowledgement on `test.<output>` validates under a fail-fast test fill and under a single-Summon test fill.
  - The abstract check refuses a parent acknowledgement naming a label outside the contract.
  - A stale plain-parent acknowledgement is still refused.
  - An acknowledgement refusal is located in the file that wrote it, parent or fill.
- [ ] 1.7 **Standalone fill.** `contract.*` becomes `project.capture`, and the result validates with the fill's own entries. A standalone fill whose capture-reading root is not an entry is refused (`invalid_entry`).
- [ ] 1.8 **DB-04 regression oracle.** The flattened `examples/composed-feature-loop` equals the parse of `inline.ritual.toml`.
- [ ] 1.9 **Engine.**
  - A schema 3 snapshot round-trips, and non-canonical spellings are refused.
  - Schema 2 bytes are unchanged without a composition.
  - Root admission of a schema 3 snapshot succeeds through the rebuild (I2), and refuses a fill text whose digest disagrees.
  - `content_references()` lists arguments and fill texts.
  - **Reclamation (B1):** a reclaim of a store holding a composed run keeps every fill text, and the run still resumes afterwards.
- [ ] 1.10 **CLI.**
  - `check --project` of the parent passes. A broken fill reports `<fill path>: <location>`, in text and JSON.
  - `awaken` of the composed example (local runtime, as `feature_loop_execution.rs`) records schema 3 and the same visit trace as awakening the inline twin.
  - Resume continues under the pinned texts after the fill file is edited, after it is deleted, and after the `giwri.toml` `fill` map is changed.
  - A pinned identity mismatch is refused.
  - `awaken build.ritual.toml` runs standalone.
  - `ritual record` of the parent validates under the fill, and of a fill validates standalone.
  - `graph <instance>` of a composed run loads. `graph <definition-text>` of the parent text is refused with the pointer.

### Step 2 — Grammar

- [ ] 2.1 Vocabulary constants for `alcove`, `contract`, their keys and `fill`.
- [ ] 2.2 `AlcoveContract`, `Alcove`, `ImportedContract`, `CompositionDeclarations`, and the reader returning them beside `ConsumerRitual` into `ConsumerRitualDocument.composition`.
- [ ] 2.3 Name claims, the `/` refusal, and reserved member names in composing documents.
- [ ] 2.4 `RitualBinding.fill` and `invalid_fill`.

### Step 3 — Normalization

- [ ] 3.1 `normalized_consumer_ritual_record` over `&ConsumerRitual` plus `&DomainSchemas`, with the document entry point adding the composition members. Members are absent when empty, and the 1.3 digests are unchanged.

### Step 4 — Composer

- [ ] 4.1 `composition` module: `Composition`, `Component`, `CompositionRefusal` and its codes. Add the codes to the CLI error-code table.
- [ ] 4.2 Preconditions, including standalone validation of each fill; fill resolution; contract equality and well-formedness; parent Alcove-reference refusals; reads beyond the contract.
- [ ] 4.3 The exhaustive renaming visitor: namespacing, command-only default push-down, aliasing, substitution with the tree-contract check, entry `when` push-down, and the qualifier rewrite.
- [ ] 4.4 Acknowledgement origin map, union merge, the abstract parent check, and `validate_composed` with its staleness exemption.
- [ ] 4.5 Standalone mode, refusal relocation (including `unanchored_imported_summon`), the flattened-definition identity, and `component_of`.

### Step 5 — Engine

- [ ] 5.1 Snapshot schema 3 through the one constructor, its decoder, and `content_references()`.
- [ ] 5.2 Admission rebuilds through the constructor, then verifies and preserves the fill texts.
- [ ] 5.3 The reclaim walk uses `content_references()`.

### Step 6 — CLI

- [ ] 6.1 The live loader in `validate`, `graph`, `check` and `awaken`; `awaken` writes schema 3 and hands the fill texts to admission.
- [ ] 6.2 The pinned loader replacing `pinned_definition` (`PinnedRun::load`, overlay `definition_document`), and the `graph <definition-text>` refusal.
- [ ] 6.3 `ritual record` through the loader, and per-file rendering of refusals in text and JSON.

### Step 7 — Conformance example

- [ ] 7.1 Author `inline.ritual.toml` and pass `check --strict`. Then split it into the three files, `giwri.toml` and the README (Design §6).
- [ ] 7.2 The execution test beside `feature_loop_execution.rs`, applying `shipped_example` to each file.

### Step 8 — Docs and deferrals

- [ ] 8.1 Every amendment in Design §7, including narrowing note §11.12 to tree inputs.
- [ ] 8.2 Confirm the DEFERRED.md entries for file/json contract inputs and the `ritual status` contract digest. Both are added with this revision.

### Step 9 — Validation

- [ ] 9.1 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`. It runs `pre-commit.sh --all` (rules and architecture checks, duplication, `cargo fmt --check`), Clippy with warnings denied under the workspace's `pedantic = "deny"`, the full workspace tests, and `scripts/coverage.sh` (100% lines and functions, plus the documented region gate). Fix all failures.
- [ ] 9.2 `scripts/dylint.sh` and `scripts/portable-check.sh`, which `check.sh` does not run. Fix all failures.
- [ ] 9.3 Set **Status:** Complete only after 9.1–9.2 pass. Run `cargo clean` afterwards.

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

# Plan: Ritual composition, first slice — Alcoves, fills, static flattening

**Date:** 2026-12-05
**Status:** Not Started
**Scope:** A shared parent Ritual declares typed empty places (Alcoves). Project-owned Rituals restate the contract and fill them through a `fill` map in `giwri.toml`. Before validation, one pure composer in `giwri-ritual` flattens the parent and its fills into one ordinary `ConsumerRitual`, and the existing validator then validates it unchanged. Refusals are located in the file whose text is wrong. A composed GraphInstance pins every component text, the fill and a composition digest in its effective configuration snapshot, so resume never re-resolves a fill. A Ritual that fills an Alcove stays first class: `giwri check`, `ritual record` and `awaken` accept it on its own. The conformance example splits `feature-loop` into a parent plus `build` and `test` fills, and its flattened Ritual equals a hand-written inline twin (DB-04). The surface change is additive and optional, with no `giwri_schema` bump.
**Consumes:** [`docs/ritual-composition-and-alcoves.md`](../docs/ritual-composition-and-alcoves.md) §2, §4, §5 and §11 (owner decisions of 2026-12-05, not reopened here).
**Unblocks:** the dogfood SDLC loop (note §3); [`2026-12-05-alcove-graph-why-origin.md`](2026-12-05-alcove-graph-why-origin.md), the `giwri graph`/`why` component-origin display split out of this slice under §11.12.
**Does not implement:** authority ceilings (§11.8); imported-Ritual arguments and loops (§11.6); invocation-time fills and parent defaults (§11.2); nested composition (a fill that declares Alcoves); Alcoves in expansions or groups; contract variance; `collection` contract values; conditional (`with`) contract outputs; the `ritual status` contract digest (§11.4); modular checking of a parent against abstract Alcoves (§11.11); per-component RitualRevision linking of a run; component-origin display (second plan).

## Design

### 1. Authored surface (additive)

**Parent: `[ritual.alcove.<name>]`.**

```toml
[ritual.alcove.build]
when            = { producer = "plan_check", outcome = "ready" }  # optional, as on a Summon
input.source    = { kind = "tree", from = "implement.work" }      # file | tree | json (+ shape)
output.artifacts = { kind = "tree" }
output.log      = { kind = "file" }
outcomes        = ["pass", "fail"]
```

An Alcove name claims the producer namespace, like a Summon or group name. Parent references to `build.<output>`, `build.disposition`, `{ producer = "build", … }`, `after = ["build"]` and an acknowledgement keyed `build` are ordinary references, and the composer aliases them away (§3).

**Fill: `[ritual.contract]`.**

```toml
[ritual.contract]
input.source     = { kind = "tree", standalone = "project.capture" }
output.artifacts = { kind = "tree", from = "compile.dist" }
output.log       = { kind = "file", from = "compile.log" }
outcomes         = ["pass", "fail"]
result           = "compile"
```

The body reads contract inputs as `contract.<name>`. In a document that declares `[ritual.contract]`, `contract` is a claimed producer name. In any other document it remains an ordinary name, so no existing document changes meaning and no global reservation is needed.

**Shared contract type.** One `AlcoveContract { inputs, outputs: BTreeMap<Name, ValueContract>, outcomes: BTreeSet<Name> }` is parsed by one reader on both sides. The parent adds per-input `from` and `when`; the fill adds per-input `standalone`, per-output `from`, and `result`. Exact matching (§11.4) is `alcove.contract == fill.contract`, one equality on one type. A mismatch reports the first differing member.

**Why `with` is dropped from contract outputs.** Aliasing turns `build.artifacts` into `build/compile.dist`, so the existing validator already decides whether every parent read of a conditionally produced slot is deliverable. A restated `with` would add nothing the validator checks. It returns with modular checking, where the abstract contract has to carry it.

**`giwri.toml`: `fill` on `[ritual.<alias>]`.**

```toml
[ritual.sdlc]
path = "rituals/sdlc.ritual.toml"
grimoire = "grimoire:…"
fill = { build = "build", test = "test" }   # Alcove name -> alias of a bound Ritual
```

The project parser checks what is local to `giwri.toml`: each key is a `Name`, and each value names another bound alias, not the stanza's own. It refuses anything else at `ritual.<alias>.fill.<key>` (`invalid_fill`). Whether a key names a real Alcove is known only once the parent is parsed, so the composer checks that.

**Normalization.** The parent's normalized definition covers its Alcoves, and a fill's covers its contract, including `standalone`, `from` and `result`. Absent tables add no members, so every existing document's identities stay byte-identical (the pre-1.0 additive rule).

### 2. A fill run on its own (note §10.6, §11.10): decision

**Recommendation: every contract input declares a required `standalone` source**, an ordinary source legal in that document (`project.capture`, or a slot of one of its own producers). Standalone, the composer substitutes each `contract.<name>` with its `standalone` source and drops `[ritual.contract]`. The result is an ordinary Ritual, so the existing validator validates it and `awaken` runs it.

**Entries.** A fill's `entries` apply only to standalone runs. When it fills an Alcove, its entries and `name` are dropped, and the parent's entries are the composed graph's entries. This follows from the schema rule that reading `project.capture` is not waiting. Standalone, `compile` reads `project.capture` and waits for nothing, so it must be listed in `entries`. Composed, it reads `implement.work` and is anchored by that.

**Why required rather than optional.** Required makes "every Ritual is first class" structural: no fill can exist that cannot be checked, recorded or awakened alone. It also gives standalone validation (§11.10) and standalone invocation for free, with no special validator mode. An optional `standalone` would need a second validation path for a fill whose inputs have no source. The costs are one key per contract input and one equality: the contract identity excludes `standalone`, because the parent never sees it. Standalone invocation is therefore **in** this slice. It adds no pinning, because a standalone run pins one text and the flattening is a pure function of that text.

### 3. The composer (`giwri-ritual`, one canonical implementation)

`Composition::compose(root: &str, fills: &BTreeMap<Name /*alcove*/, &str>) -> Result<Composition, CompositionRefusal>` takes **texts**, as `DocumentIdentity::compute` does. That keeps a component's identity from ever being paired with another file's parse. Live loading and pinned loading both call it, and nothing else flattens.

The mode follows from the root:
- **Plain:** no Alcoves and no contract. The flattened Ritual *is* the parse, and the composition digest equals the normalized definition (a tested invariant).
- **Standalone fill:** substitute `standalone` sources as in §2.
- **Composed:** run the steps below in order.

1. **Precondition refusals** (`unsupported_composition`): a fill that declares Alcoves, a fill that declares `[ritual.argument]`, or a parent that also declares a contract. The argument refusal also excludes fill loops, because `max_visits` accepts only an invocation source.
2. **Fill resolution:** an Alcove with no fill is `missing_fill`, and a fill key naming no Alcove is `unknown_alcove`. The parent's own names may not begin `<alcove>/` (`composition_name_collision`, in the parent).
3. **Contract equality** (`contract_mismatch`, in the fill, naming the parent member). Then **contract well-formedness** (`invalid_contract`, in the fill): the body reads only declared contract inputs; `result` names a fill Summon, group or Gather whose declared outcome labels equal the contract's; and each output `from` names a slot of a fill producer.
4. **Namespacing:** every fill construct is renamed `<alcove>/<name>`: Summons, groups, Gathers, expansions, Runtimes, and acknowledgement keys and their qualifier references. A fill Summon that selects no Runtime gets its component's `default-runtime` explicitly, and likewise `diagnostic-capture`, so each component's defaults apply only to its own Summons (§10.8). Secret references are external names and are not renamed. Renaming covers every fill reference, including ones to names the fill never declared, so a fill can never reach a parent producer: `implement.work` written in a fill becomes `build/implement.work`, and the validator refuses it as unknown, located in the fill.
5. **Reads beyond the contract** (`read_beyond_contract`, §11.7): a fill body that reads `invocation.*` or `project.capture`. These are the only reserved sources that renaming does not isolate.
6. **Aliasing** of parent references: `<alcove>.<output>` becomes the fill's `from` slot, and every producer-position use of `<alcove>` becomes the result producer. A parent reference to `<alcove>/…` is `imported_internal_reference`, in the parent.
7. **Input substitution:** `contract.<name>` becomes the parent's bound source, with that source itself aliased. Then the bound source's value contract (from the existing `input_contract`) is checked against the contract input with the existing `validate_value_contract_compatibility`, and each output's `from` slot likewise. No kind logic is duplicated.
8. **Admission push-down:** the Alcove's `when` is conjoined (`all`) onto every fill Summon whose required dependencies name no fill producer. Requirements come from the existing `summon_dependencies`.
9. **Merge and validate:** acknowledgements keyed by the same node merge by union. Then `ValidatedConsumerRitual::validate(flattened)`, unchanged.

**One renaming visitor.** Steps 4, 6 and 7 are one visitor over `ConsumerRitual` that destructures every struct exhaustively, with no `..`. A reference-bearing field added later then fails to compile until the visitor handles it, so the invariant is structural rather than documented.

**Validator guard.** `ValidatedConsumerRitual::validate` refuses a `ConsumerRitual` that still carries Alcoves or a contract (`composition_required`). Unflattened input can never be validated or executed. A typestate split was considered and rejected for churn: it would touch every validator test and gain only this one check.

**Located refusals.** `CompositionRefusal { code, component: Root | Fill(alcove) | Project, location, message, also: Option<(Component, String)> }`. A validator refusal of the flattened Ritual is mapped back by its location's construct name. A name under `<alcove>/` maps to that fill with the prefix stripped, and gets a secondary location at the parent's `ritual.alcove.<alcove>`. Every other location maps to the parent. A pushed-down `when` therefore points at both the fill Summon and the Alcove whose `when` it inherited. One special case: `invalid_entry` at a fill-origin Summon is reworded as `unanchored_imported_summon`, because the fill Summon waits for nothing. The validator's own notion of "waits for nothing" is reused, not reimplemented. Each composer check above names its component directly.

**Origin.** The parent may not use `<alcove>/` names, so a node's component is a pure function of its name and the Alcove set (`Composition::component_of`). No origin map is stored. The second plan renders it.

**Composition digest.** It is the `normalized-definition` digest of the flattened Ritual, computed by the existing normalizer, refactored to take a `ConsumerRitual` plus schemas instead of a whole document. "Same composed definition" then means the same flattened Ritual. DB-04 becomes an identity equality: the composed digest equals the inline twin's normalized definition. This replaces note §5's sketched formula (Owner question 1).

### 4. Pinning (`giwri-engine`)

`EffectiveConfigurationSnapshot` gains **schema 3**: schema 2 plus `composition = { digest, fills: [{ alcove, ritual (alias), definition_text }] }`, sorted by Alcove. Only composed runs write it, so plain and standalone runs keep their exact schema 2 bytes. The decoder accepts 1, 2 and 3, each only in canonical spelling. `admit_execution_root_with_invocation` takes the component texts, refuses unless each text's digest equals its entry, and preserves them to CAS in the same admission as the parent text. The GraphInstanceRecord is unchanged: it pins the parent's `definition_text` and normalized identity, as for any run, and the snapshot it already pins carries the rest (note §4: the fill is pinned like the entry selection).

### 5. CLI: one loader, live and pinned

`document_loading` gains the canonical loader, and every site that loads a definition goes through it:
- **Live:** read the root, find its binding (`binding_for_path`), read each `fill` alias's bound path, then `compose`.
  - `awaken` always has a project.
  - The static commands (`validate`, `graph`, `check`) use `--project` when it is given. Without it, a parent's Alcoves are `missing_fill`, located at the parent with a hint to pass `--project`.
  - `ritual record` validates a parent under the recording project's fill, and a fill standalone, so history records only Rituals that would run.
- **Pinned:** load the parent text and the snapshot's component texts by digest, then `compose`. Refuse unless the recomputed composition digest equals the pinned one. This replaces `pinned_definition`/`pinned_document`, the 0.6 resume validation in `resume.rs`, `PinnedRun::load` (resume, report and explain), the overlay's `definition_document`, and the `why` association check.
  - `graph <definition-text digest>` of an Alcove-bearing text cannot compose without its instance, so it is refused with a pointer to the GraphInstance form. The second plan decides its display.
- **Rendering:** a refusal prints `<file>: <location>: <message>`, plus `also <file>: <location>` when there is a secondary. The file is the component's bound path, `giwri.toml` for `Project`, or `<alias> (pinned)` on a pinned load. In JSON the file is a `file` member beside the existing `location`.

### 6. Conformance example: `examples/composed-feature-loop/`

- `sdlc.ritual.toml`: feature-loop's prep, plan and implement loops, code-review group, review, deliver and escalate, with Alcoves `build` (`source` in; `artifacts`, `log` out; `pass`/`fail`) and `test` (`source` and `artifacts` in, the latter bound to `build.artifacts`; `unit`, `integration`, `e2e` reports out; `when = build pass`). `implement.again` adds `build: fail`. The code reviews wait on `test: pass`. Parent acknowledgements name `test.unit` and the other reports, so they exercise acknowledgement aliasing.
- `build.ritual.toml`: one `compile` Summon with a shell stand-in. `test.ritual.toml`: the three suites and the fail-fast `test_shards` group as `result`. Each declares its own `busybox` Runtime and `entries`, with `standalone = "project.capture"`.
- `giwri.toml` binds all three with `fill = { build = "build", test = "test" }`.
- `inline.ritual.toml`: the hand-flattened twin, with names `build/compile`, `test/unit_tests` and so on, explicit `runtime = "build/busybox"`, and pushed-down `when`s. It is a fixture, not bound.
- `README.md` explains the split and how to run it composed and each fill standalone.

`examples/feature-loop` is left unchanged.

### 7. Doc amendments (note §10)

| Doc | Amendment |
| --- | --- |
| `authored-surface-schema.md` | New § *Alcoves and imported Rituals* (Alcove, contract, `contract.<name>`, `standalone`, `result`, the claimed `contract` name, first-slice limits). § *`giwri.toml`*: `fill`; a fill is a binding, not a definition, and is pinned per run. § *Two authored files*: the second execution-affecting configuration. § *Entries*: a fill's entries apply standalone only. § *Runtimes*: each component's `default-runtime` applies to its own Summons. § *Loops*: fills cannot loop yet. § *Deliberately open*: ceilings, fill arguments, variance, `with`. |
| `roadmap.md`, `technical-spec.md` | The first slice is in V1; broader composition stays in Milestone 11 (§10.2, §11.13). |
| `git-interoperability-and-lifecycle-hooks.md` § *Recursion* | One sentence: Alcoves invert who names the import and keep the static one-graph rule (§10.3). |
| `definition-bundling-and-continuation-semantics.md` | DB-INV-05 and DB-04: equivalence holds at the flattened Ritual's normalized identity (the composition digest), not at the parent's revision. DB-04 is now executable (`examples/composed-feature-loop`). §4: Alcove composition is the first multi-file form (§10.4). |
| `workflow-definition-lineage.md` (~line 280) | A composed GraphInstance pins several texts plus the fill through its configuration snapshot. One parent revision elaborates differently under different fills (§10.5). |
| `execution-identity-and-environment.md` | Effective configuration schema 3 and its `composition` member (§10.9). |
| `definition-revision-store.md` | What `ritual record` validates for a parent and for a fill. Composition is a reference, never RitualRevision ancestry. |
| `history-identity-vocabulary.md` | Alcove / imported Ritual as terms, and composition as cross-Grimoire reference, not ancestry. |
| `ritual-composition-and-alcoves.md` | Status points at this plan. §5 digest updated (if Q1 is accepted). §2/§3: `standalone`, outputs without `with`. §10.6/§10.7 resolved as in §2 above. |
| `examples/README.md` | Row for `composed-feature-loop/`. |

## Implementation checklist

### Step 1 — Tests first (red)

- [ ] 1.1 **Grammar** (`giwri-grammar`):
  - Alcove and contract tables parse into `AlcoveContract`.
  - Refused at their keys: an unknown key; `collection` kind; `shape` on a non-JSON kind; a missing `outcomes`, `result`, `from`, or `standalone`; an Alcove name colliding with a Summon; a construct named `contract` in a document with `[ritual.contract]`.
  - A document without these tables, including one with a Summon named `contract`, parses exactly as before.
- [ ] 1.2 **`giwri.toml` `fill`**: parses into the binding. `invalid_fill` at `ritual.<alias>.fill.<key>` for an unbound alias, the stanza's own alias, or a non-`Name` key. Bindings without `fill` are unchanged.
- [ ] 1.3 **Identity invariants**:
  - Every shipped example's and fixture's normalized identities are byte-identical before and after (pin today's digests first).
  - Adding an Alcove changes the parent's normalized identity, and editing `standalone` changes the fill's.
  - `compose` of a plain Ritual yields digest = normalized definition and flattened = parse.
- [ ] 1.4 **Composer, happy path**:
  - Namespacing of every construct kind, Runtimes, acknowledgement keys and qualifiers.
  - Explicit default-runtime and diagnostic-capture push-down.
  - Aliasing of outputs, outcome, disposition, `after` and acknowledgement keys.
  - Input substitution, including a contract input bound to another Alcove's output.
  - `when` push-down onto contract-only Summons and not onto Summons that depend on fill producers.
  - Two Alcoves filled by one alias yield disjoint node sets.
  - The flattened Ritual validates through the unchanged validator.
- [ ] 1.5 **Composer refusals**, each asserting code, component, location and secondary:
  - `missing_fill`, `unknown_alcove`, `contract_mismatch` (input kind, output added, outcome label), and `invalid_contract` (undeclared contract read, result labels differ, output `from` not a slot).
  - `read_beyond_contract` (`invocation.x`, `project.capture`), and a fill reading a parent name, which surfaces as `unknown_producer` located in the fill.
  - `imported_internal_reference`, `composition_name_collision`, `unanchored_imported_summon`.
  - `unsupported_composition` for nested Alcoves, fill arguments, and parent-with-contract.
  - A kind-incompatible bound source.
  - A validator refusal inside a fill, mapped to the fill file with the Alcove as secondary.
  - `composition_required` from `validate` on an unflattened Ritual.
- [ ] 1.6 **Standalone fill**: `contract.*` is substituted by `standalone` sources, and the result validates with the fill's own entries. A standalone fill whose contract-reading root is not an entry is refused (`invalid_entry`).
- [ ] 1.7 **DB-04 conformance**: the flattened `examples/composed-feature-loop` equals the parse of `inline.ritual.toml` (`ConsumerRitual` equality), its composition digest equals the twin's normalized definition, and their validated topologies are equal.
- [ ] 1.8 **Engine** (`giwri-engine`):
  - Schema 3 snapshot round-trips, and non-canonical spellings are refused.
  - Schema 2 bytes are unchanged for runs without a composition.
  - Root admission refuses a component text whose digest disagrees, and preserves all texts in one admission.
- [ ] 1.9 **CLI**:
  - `check --project` of the parent passes. Without `--project` it is refused as `missing_fill` with the hint.
  - A broken fill is reported as `<fill path>: <location>` (text and JSON `file`).
  - `awaken` of the composed example (local runtime, as `feature_loop_execution.rs`) records a schema 3 snapshot and the same visit trace as awakening `inline.ritual.toml`.
  - Resuming after the fill file is edited continues under the pinned texts.
  - A pinned composition-digest mismatch is refused.
  - `awaken` of `build.ritual.toml` standalone runs `compile` over the capture.
  - `ritual record` of the parent validates under the project fill, and `ritual record` of a fill validates standalone.
  - `graph <instance>` and `why` association of a composed run load through the pinned loader.

### Step 2 — Grammar

- [ ] 2.1 Vocabulary constants for `alcove`, `contract` and their keys, plus `fill` in `ritual_binding::KEYS`.
- [ ] 2.2 `AlcoveContract`, `Alcove` and `ImportedContract` types and their reader. `ConsumerRitual` gains `alcoves` and `contract`; update the 17 struct literals.
- [ ] 2.3 Claim Alcove names and, under a contract, the `contract` name, in `read_consumer_constructs`'s namespace.
- [ ] 2.4 `RitualBinding.fill` and the `invalid_fill` checks after all bindings are parsed.

### Step 3 — Normalization

- [ ] 3.1 Refactor `normalized_consumer_ritual_record` to take `&ConsumerRitual` plus `&DomainSchemas`, with the document entry point delegating to it.
- [ ] 3.2 Alcove and contract members, absent when empty. Confirm the 1.3 pinned digests are unchanged.

### Step 4 — Composer

- [ ] 4.1 `composition` module: `Composition`, `Component`, `CompositionRefusal` and its codes. Add the codes to the CLI error-code table.
- [ ] 4.2 The exhaustive renaming visitor (namespacing, aliasing, substitution in one pass).
- [ ] 4.3 Composer checks: preconditions, fill resolution, contract equality and well-formedness, reads beyond the contract, internal references, collisions, value-contract compatibility via `input_contract`.
- [ ] 4.4 Default push-down, `when` push-down via `summon_dependencies`, and acknowledgement merge.
- [ ] 4.5 Standalone mode.
- [ ] 4.6 Validator-refusal relocation, including the `unanchored_imported_summon` rewording. Add the `composition_required` guard in `ValidatedConsumerRitual::validate`.
- [ ] 4.7 Composition digest and `component_of`.

### Step 5 — Engine pinning

- [ ] 5.1 Snapshot schema 3 (`with_composition`), its decoder, and canonical-spelling checks.
- [ ] 5.2 Component texts in `admit_execution_root_with_invocation`: verify and preserve in the same admission.

### Step 6 — CLI loader and wiring

- [ ] 6.1 Live loader in `document_loading`, used by `validate`, `graph`, `check` and `awaken`.
- [ ] 6.2 Pinned loader replacing `pinned_definition`/`pinned_document`, used by `PinnedRun::load`, `resume.rs`, overlay `definition_document`, and the `why` association check. Refuse `graph <definition-text>` for Alcove-bearing text.
- [ ] 6.3 `awaken` writes the schema 3 snapshot and hands component texts to admission.
- [ ] 6.4 `ritual record` validates through the loader.
- [ ] 6.5 Per-file rendering of refusals, text and JSON.

### Step 7 — Conformance example

- [ ] 7.1 `examples/composed-feature-loop/` as in Design §6, with README.
- [ ] 7.2 The execution test beside `feature_loop_execution.rs`, using `shipped_example` on each of the three files.

### Step 8 — Docs

- [ ] 8.1 Every amendment in Design §7.

### Step 9 — Validation

- [ ] 9.1 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`. It runs `pre-commit.sh --all` (repository rules and architecture checks, duplication, `cargo fmt --check`), Clippy with warnings denied under the workspace's `pedantic = "deny"`, the full workspace tests, and `scripts/coverage.sh` (100% lines and functions, plus the documented region gate). Fix all failures.
- [ ] 9.2 `scripts/dylint.sh` and `scripts/portable-check.sh`, which `check.sh` does not run. Fix all failures.
- [ ] 9.3 Set **Status:** Complete only after 9.1–9.2 pass. Run `cargo clean` in the worktree afterwards.

## Owner questions

1. **Composition digest = normalized digest of the flattened Ritual**, rather than note §5's digest over the parent digest plus `(alcove, fill digest)` pairs? *Recommend yes.* It reuses the one normalizer, makes DB-04 a literal identity equality, and ignores fill edits that cannot change the composed graph (for example a `standalone` source). The pinned per-component texts still answer "which fill revisions ran".
2. **`standalone` required on every contract input** (§2 above)? *Recommend required.* That makes first-class-ness structural and gives standalone validation and invocation with no second validator path. Optional would allow fills that cannot run alone, which §1 rules out in spirit.

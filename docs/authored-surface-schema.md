# Authored surface schema — 0.6

This document settles the TOML authoring surface for GIWRI project configuration and Ritual root documents: the **consumer-declared admission** surface, `giwri_schema = "0.6.0"`. It is a surface over already-settled semantics: nothing here introduces execution behavior, and where this document and a semantic document disagree, the semantic document wins. The control semantics are those of the [consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) (§§3–7), as amended by [conditional outcome sets and causal eligibility](conditional-outcomes-and-causal-eligibility.md) and [set-valued cohort outcomes](../agent-plans/2026-11-26-set-valued-cohort-outcomes.md).

**One surface.** `giwri_schema = "0.6.0"` is the only value this build accepts, in Ritual root documents and in `giwri.toml` alike. The earlier producer-routed surface, in which a Summon named its successors, has been removed together with its parser, its scheduler, and its record readers. There has been no public release, so nothing reads a document or a recorded history of that surface.

**The model.** A Summon never names its consumers. It records facts: the artifacts its declared slots resolved, one terminal disposition with its detail, and, when it resolved, a possibly empty set of declared outcome labels. Every Summon declares what it needs (`input`, `stdin`) and, where the trigger is a decision rather than data, when it runs (`when`, and `again` for a loop entry). Whether a Summon runs is a deterministic function of recorded facts, and the scheduler computes the execution graph from those declarations.

**Commands over this surface.**

- `giwri validate` parses and completely checks a document, and reports its `normalized_definition`: the content identity of the `[ritual]` domain, taken over its own canonical record (`giwri-ritual` `consumer_normalization.rs`) and scoped to this schema. The surface defines no elaborated graph, so no such identity is reported.
- `giwri graph` renders the validated Ritual's static topology (plan §7.4): a text view, or under `--json` the canonical `StaticTopology` document (topology schema 1) with its nodes, edges, loops, cohorts, claimants, diagnostics, and work ceilings. It carries no source locations yet. The `normalized_definition` digest identifies the static document.
- `giwri check` lists that document's diagnostics, the §7.3 reports that never refuse a Ritual, marking each one the Ritual acknowledges (below), and exits 0 for any accepted Ritual; its `--json` is the same document, where an acknowledged report carries `"acknowledged": true`. `giwri check --strict` prints the same output and exits **3** when any report is not acknowledged (0 when every one is; 1 for a refused Ritual and 2 for a usage error, as without `--strict`).
- Given a recorded `graph_instance:<uuid>` instead of a path, `giwri graph` renders the runtime overlay (`RuntimeOverlay`, overlay schema 2): per selected lineage, its quiescence, its recorded expansions with their members, the visit tree with the statuses its facts establish, each Activation's recorded admission and result, group and Gather results, group stops, live claimants, and leaves. A mapped Activation also names its member: the expansion, occurrence, and key. Leaves are complete only once the lineage is quiescent; before that only the leaves no continuation can change are listed, and every other settled fact nothing has claimed yet is listed as `unclaimed`, as `giwri report` and the `invoke`/`resume` outcome list it. The overlay names its definition by the instance's `definition_text` digest (and `ritual_revision` when the run is linked); `giwri graph definition-text:b3:<hex>` renders that definition's static document from the project's store, whatever the file on disk now says.
- `giwri graph <path> --summon <name>` renders one Summon's neighbourhood of that static document: the document filtered to the dependencies touching the Summon or its loop's exhaustion, the potential claimants of each of their cases, the loops and groups it belongs to, the reports that name it, and the nodes these name. The JSON is the same `StaticTopology` type with the same node ids; a report's edge positions are renumbered into the filtered list. An unknown name, a group, or a loop's `.exhaustion` is refused with `unknown_summon`, and `--summon` with a recorded identity is a usage error.
- The execution-understanding questions read one recorded run under the definition it pinned, never the file on disk, and each answer is a filter of the runtime overlay: an admitted Activation is explained by its recorded `AdmissionDecision`, a claimant not admitted by the frontier's own first failed check, and a leaf by `report`'s classification, so no answer can disagree with them. Under `--json` each is a versioned `giwri-protocol` document (schema 1).
  - `giwri why summon <name> --instance graph_instance:<uuid>` (`SummonExplanation`): per selected branch, every scope in which the Summon was admitted (with its recorded admission and result) or could have been claimed (with its claimant class and first failed check), or that it was never reachable because its loop was never entered. `<name>` may also be an expansion site; a template answers once per member.
  - `giwri why activation <id> --trace` (`ActivationTrace`): the Activation's pins followed backward through each pinned fact's producer, through a pinned group or Gather result to the members it counted, and through a member's item to its expansion and the collection, down to invocation values, the admission Capture, state seeds and visit counters. A fact shared by several paths appears once.
  - `giwri why fact <fact>[.<slot>] [--instance graph_instance:<uuid>]` (`FactUse`): **forward use is pulled, not pushed.** A fact never names its consumers, so the answer is read off what consumers recorded about it alone: each anchor, evaluated condition, input or guard pin of an admitted Activation, each group or Gather result that counted it, each member mapped from it, and each `Exhaustion` recorded on it. On a branch that is not quiescent it is the use *so far*, with the admissible or waiting claimants that could still claim it; on a quiescent branch an unused fact is the leaf `report` classifies it as. A slot restricts the answer to pins of that slot.
  - `giwri why exhaustion <id>` (`ExhaustionExplanation`), `giwri why group-result <id>` (`GroupResultExplanation`, for a `GroupResult` or a `GatherResolution`), `giwri why group-stop <id>` (`GroupStopExplanation`): the loop's final visit, the decision point at the budget, the refused next visit, and who claimed the `Exhaustion`; a group occurrence's members, each declared count outcome and whether it held, and who claimed it; a fail-fast stop's stopping, cancelled, unsettled and settled members and the result it led to.
  - Every `why` question takes the typed `<kind>:<uuid>` identity `report`, the overlay and each answer print, and refuses another family's with `id_kind_mismatch` (the workflow-history questions `why grimoire`, `why ritual-revision` and `why bloodline` included); `why activation` and `why waking` still accept a bare UUID but print every identity typed (the Activation, each attempt and the attempt it follows, the resolution basis, the continuation, and the frontier and ambiguity statements), and `why fact` reads a bare UUID as an Activation. An identity naming nothing recorded is `unknown_record` (or the question's existing `unknown_*` code), a malformed one `malformed_record_id`, an undeclared slot `unknown_slot`, and a fact asked of another instance `fact_outside_branches`.
- `giwri invoke` runs a Ritual, and refuses before writing anything the forms its runtime does not execute yet: evidence delivered by `env` or read from a collection slot, and boundary or exact-reuse members of a fail-fast group (consumer-admission decision log, 2026-11-27). `giwri resume` continues an unfinished branch, and refuses a branch held by an `unsafe` ambiguous Waking or an unresolved Publish until it is reconciled. Both report their outcome under `--json`, and both name their GraphInstance: the payload's required `graph_instance` field and the last line of the human summary carry the typed `graph_instance:<uuid>`, and a resume names the GraphInstance of the run it continues. There is no event stream. The Waking identities of a run are reached from the outcome's leaves through `giwri why activation`.
- `giwri ritual` tracks, records, and reports on a Ritual, and `invoke` links its runs to the revision whose normalized definition they match. Each revision records the normalization schema that produced it. This build normalizes only `0.6.0`, so `giwri ritual verify` fails a revision recorded under any other schema ([`workflow-definition-lineage.md`](workflow-definition-lineage.md)).

The shipped examples (`examples/`) are written on this surface, and `giwri invoke` runs each of them. `bounded-review` is the plan's §2.2 review loop and `feature-loop` its §2.3 feature loop. Their gates select their outcome labels from the JSON verdicts they write, as the specimens do; `feature-loop` reviews with a static group where the specimen fans out through an Expansion.

**Provenance of the shapes.** The project configuration, Runtime, Summon, slot, and binding shapes were validated by a naive-author reconstruction exercise: independent weaker models from two model families authored candidate surfaces from the semantic documents alone, and the shapes adopted here are those the authors converged on independently, with divergences resolved by explicit decision. That exercise paired consumer-side input declaration (the CWL/WDL/Bazel/GitHub Actions tradition) with producer-side outcome routing (the Step Functions tradition). The 0.6 surface keeps the first and replaces the second: control is declared by the consumer too, as Bazel/Nix-style declared inputs already declared data (plan §1).

## Where the grammar lives

Every name this document settles — the manifest's file name, the `giwri_schema` key, and every table and key of both authored files — is defined once in `crates/giwri-grammar/src/vocabulary/`, and imported by every parser, emitter, and refusal message that names it. `scripts/rules-check.sh` refuses a re-spelling at a read site. Canonical *record member* names deliberately do not import from there: record layout is versioned separately from the authored surface, so an authored-key rename must never alter recorded bytes. They have their own one home, `crates/giwri-ritual/src/record_members.rs`, shared by both record encoders and pinned there against the vocabulary constants they coincide with today. See [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md).

## Two authored files

- **`giwri.toml`** — tracked project configuration at the project root. Single authority for the **maximum project Capture boundary**. Ritual Capture Summons may refine that grant but never widen or bypass it. Never contains Ritual definitions. It is also the second execution-affecting configuration: a parent's `fill` (below) chooses which bound Ritual fills each of its Alcoves, and a run pins the texts it chose.
- **Ritual root documents** — one physical TOML document per Ritual, conventionally named `<name>.ritual.toml`, containing the three independently normalized semantic domains. The filename is not semantic identity.

## Authoring style is not identity

The canonical authoring style is **one keyed header per construct with inline-table arrays for entries**:

- constructs are keyed tables (`[ritual.summon.build]`), so a duplicate name is a TOML parse error rather than a validation pass;
- entry lists (`input`, `binding`) are arrays of single-line inline tables, one entry per line;
- small maps use dotted keys (`slots.artifacts = {...}`, `outcomes.pass = {...}`, `state.plan = {...}`).

Normalized identity is the canonical identity of what was explicitly authored, modulo representation choices the authored surface declares non-semantic. Formatting, comments, map/table key ordering, and ordering within explicitly unordered collections therefore do not affect normalized identity. Ordered collections such as command argv retain their authored order; explicit defaults, authored path spelling, and other authored distinctions remain content.

## `giwri.toml`

```toml
giwri_schema = "0.6.0"

[project]
id = "01920000-0000-7000-8000-000000000001"   # the project's own durable identity
name = "example-service"        # human label; not a GIWRI identity

[capture]
include = [
    "src/",                     # a node and everything beneath it
    "Cargo.toml",               # same rule; nothing is beneath a file
    "rituals/ci.toml",           # bound Ritual documents are granted explicitly
]
exclude = [
    "target/",
    "src/generated/",           # narrower exclude refines broader include
]
unmapped = "warn"               # optional; "warn" (default) or "refuse"

[ritual.ci]                     # one stanza per tracked Ritual document
path = "rituals/ci.toml"        # project-root-relative; one document, one alias
grimoire = "grimoire:0198f2c4-…"          # optional: the history this project consumes
default_bloodline = "bloodline:0198f2c4-…" # optional, and only with grimoire: the continuation it maintains
fill = { build = "build", test = "test" }  # optional: which bound alias fills each Alcove
```

**`[project] id` is the project's own durable identity.** It is a required `ProjectId` — a bare UUIDv7, minted once by `giwri init` — carried by every authority-bearing observation this project ever records, through the `project` member of `AuthorityContext`. It must travel with the project: a copy of the project directory keeps it, so `id` is a claim the project makes about itself rather than a value derived from where the directory happens to sit. A malformed `id` — not a string, not a UUID, or a UUID that is not version 7 — is refused as a located `giwri.toml` error rather than silently accepted or defaulted. `name` beside it is a human label only, with no identity role; see [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md) for what the identity attributes and [`history-identity-vocabulary.md`](history-identity-vocabulary.md) for the copy and fork laws it follows.

Capture patterns use the **binding path-scope algebra** — a named node and everything beneath it, refined by the narrower scope — not a glob pattern language. A gitignore-style trailing slash is accepted and is *insignificant*: `src` and `src/` are the same entry, because whether a node is a file or a directory is a fact about captured project state rather than about how the entry was punctuated. `.giwri/` and `.git/` are never listed: the engine excludes them regardless of configuration, and listing them would imply they are configurable.

Capture is an **explicit allowlist**. `include` is the grant and it is required: a manifest that omits `[capture]`, or declares it without `include`, states no boundary at all and is a located refusal rather than a whole-root default. `include = []` is the spelling for "capture no project content", so the author who means nothing says so and the author who means something says what. `exclude` entries refine whatever `include` selects. Two classes of path stand outside the grant's reach in opposite directions:

- The **engine-reserved** directories `.giwri/` and `.git/` are never captured and may not be named, as above.
- The **project-reserved** path is `giwri.toml`, which is always captured and may not be excluded so the grant itself travels with the observation. Every `[ritual.<alias>].path` is ordinary project content: the effective grant must include it, and an exclude that removes it makes the binding a located refusal at its `path` key (`capture_binding_outside_grant`). A directory-valued binding does not add authority; its subtree participates only if the authored `include` covers it. Engine-reserved wins: a `[ritual.<alias>].path` whose first segment is `.giwri` or `.git` names a document no Capture could preserve, and the manifest that binds one is refused at the binding's own key.

A narrowing that is valid but has no effect is a loud warning, not a rejection: an `exclude` beside an explicitly empty capture (`exclude_refines_empty_capture`), an `exclude` another `exclude` already covers (`exclude_covered_by_exclude`), or an `exclude` that swallows an `include` whole (`include_entirely_excluded`, reported at the emptied include). An `exclude` that is merely disjoint from every `include` is **not** among them: under the allowlist that is a statement about a path's disposition rather than an inert entry.

**`unmapped`** is optional and takes the closed pair `"warn"` (the default) or `"refuse"`. Engine-reserved names are skipped before classification. The fixed `giwri.toml` manifest is always included. With `include = []`, every other project path is excluded by the empty grant, so nothing is unmapped. Otherwise, a node is unmapped only when neither `include` nor `exclude` covers it and it is not a proper ancestor needed to reach an include. Admission reports the shallowest such node in each subtree as `capture_unmapped`; it never opens or descends that node, so it cannot claim to know what lies beneath it. Under `"refuse"`, admission writes observed payloads to an unlinked temporary spool and preserves them to CAS only after the complete walk finds no unmapped nodes. If an unmapped node is found, dropping the spool leaves no source bytes in CAS and no Capture or GraphInstance is admitted. The same refusal can be demanded by the machine-local configuration; either scope saying `"refuse"` is sufficient. An explicit Capture Summon is a refinement and reports no unmapped nodes. The policy changes whether admission proceeds, never which bytes are captured or recorded. Path-scope matching compares canonical path bytes; a case-only spelling difference on a case-insensitive host does not silently become a match in this grammar. `giwri status` prunes unrelated unmapped trees; it probes only authored exclusion paths beneath them, without listing sibling names or reading payloads. A refused probe leaves descendant grant entries unknown rather than falsely unmatched. A manifest declaring any `giwri_schema` other than `0.6.0` meets the ordinary `unsupported_schema_version` refusal here as it does elsewhere; `giwri init` writes `0.6.0`.

The project `[capture]` block is an **authority grant**, not merely a default selection for `project.capture`. Under the accepted `0.3.0` boundary-Summon architecture, an explicit Capture Summon may select a later/narrower observation inside this envelope and may add further exclusions, but it may not import a path the project grant excluded or otherwise widen the grant. A Summon reserves nothing of its own: it observes the fixed project-reserved manifest only when its selection names it, and a bound Ritual path only when the project grant and selection both authorize it. The same path-scope grammar applies; Capture Summons do not introduce glob semantics. See [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

**`[ritual.<alias>]` binds a document to an alias and, optionally, to the history it consumes.** A Grimoire is portable historical identity that floats across projects; a project *consumes* one and never owns it, so the binding is ordinary tracked configuration rather than a history-authority record. Its `path` must also be included by the effective `[capture].include` grant; binding alone never expands Capture authority. Only `path` is required. A binding without `grimoire` is **untracked**: it says only that this alias names this file. `check` and `invoke` treat it like an unbound document (runs of it are unlinked) and give one non-fatal `binding_untracked` warning at `ritual.<alias>`: "untracked; `giwri ritual track` starts its history". The history commands that need a Grimoire (`ritual status`, `record`, `snapshot`) refuse it with the `binding_untracked` code. Nothing creates history for it implicitly (owner, 2026-12-05): `track` starts one and reports the `grimoire` to add, and the author adds it. A fill may name an untracked binding. `default_bloodline` is optional, and only allowed with a `grimoire`: a project may consume a Grimoire for inspection without maintaining a continuation through it, but a Bloodline continues one Grimoire, so `default_bloodline` without `grimoire` is refused at its own key (`bloodline_without_grimoire`). Both are `RecordId` spellings — a record family, a colon, and a UUID — and one whose family is not `grimoire` or `bloodline` respectively is a located error rather than an unchecked string. The alias and any Bloodline name are display affordances carrying no identity. One document is bound at most once; two aliases claiming one `path` would make every path-addressed command ambiguous, and the parser refuses it. See [`definition-revision-store.md`](definition-revision-store.md).

**`fill` on `[ritual.<alias>]`** maps each of the bound parent's Alcoves (see [Alcoves and imported Rituals](#alcoves-and-imported-rituals)) to the alias of another bound Ritual. The manifest checks what is local to it: each key is a name, and each value names another bound alias, never the stanza's own (`invalid_fill` at `ritual.<alias>.fill.<key>`); whether the key names an Alcove and the fill's contract matches is the composer's check. A run pins each fill by its exact text only: no alias, path or Grimoire is pinned, so renaming an alias or rebinding a fill changes only later runs, and nothing later resolves a run's fills through the live manifest.

Still open: a default-Ritual pointer for invocations that name no document.

## Ritual root document

Three top-level domain tables, each independently normalized and digested under its own domain:

```toml
giwri_schema = "0.6.0"

[ritual]        # functional definition — normalized-definition domain
[fault_overlay] # execution overlay — its own domain; absent when unfaulted
[metadata]      # descriptive only — its own domain; never execution-affecting
```

No key may straddle domains; the table boundary is the domain boundary. The one cross-domain fact the overlay carries is a reference: each `[[fault_overlay.rule]]` `target` names a declared Summon whose Wakings the rule targets, and a target that resolves to nothing is a validation error rather than an inert rule. Each declared Summon carries **at most one** fault rule — a second rule over the same target is a validation error, because ordering competing rules would be an implicit precedence rule — and rule order is therefore not meaningful: normalization sorts the rule list.

The **`fault_overlay` 0.0.1 authored surface is closed and versioned**. Its accepted shape is `root_seed`, `derivation`, and zero or more rules containing `target`, `family`, and `probability`; unknown fields require a future schema-version change rather than being silently accepted. This small surface exists now so overlays can be validated and canonically identified before the fault engine ships. It does **not** settle the Milestone-7 fault engine: the `family` vocabulary remains open, and concrete fault families, intervention behavior, richer policies, and execution semantics remain deferred.

## Schema versions

An author declares **one** version, and only one: `giwri_schema`, a required top-level key of every authored file — Ritual root documents and `giwri.toml` alike.

```toml
giwri_schema = "0.6.0"
```

The value is a semver string of exactly `<major>.<minor>.<patch>` — decimal components, no leading zeros, and none of semver's pre-release or build suffixes, so every version has exactly one spelling. **Before `1.0.0` the version moves only for a breaking surface change, and then it moves the minor.** An optional additive field joins the surface without changing `giwri_schema`. A document that does not use it keeps its identity, because an omitted element is absent from the normalized record, and only a breaking change ever obliges an author to edit a document. **One exception is recorded (owner decision 2026-12-30):** removing a Gather's `slots.population` line left `giwri_schema` at `0.6.0`, although an author who has the line must delete it. The line admitted exactly one spelling and decided nothing, no normalized identity changed, and no released build could run a Gather, while a new version would have made every run recorded under `0.6.0` unreadable to the new build. This replaces the earlier pre-1.0 practice of a patch bump per addition, which the `0.2.1`–`0.2.4` and `0.3.1` rows below record as history. From `1.0.0` a breaking change moves the major and a backward-compatible addition the patch. Versions start at `0.0.1`, and `1.0.0` is reserved for the complete public release.

Underneath, the domains still version separately: the `[ritual]` surface, the `[fault_overlay]` surface, and the `giwri.toml` surface each have their own schema version and their own lineage. An author never spells that combination. The engine keeps an **append-only historical mapping table** recording which per-domain schema versions each published `giwri_schema` selected, and that table is the only statement of the mapping:

| `giwri_schema` | ritual | fault_overlay | project |
| --- | --- | --- | --- |
| `0.0.1` | `0.0.1` | `0.0.1` | `0.0.1` |
| `0.1.0` | `0.1.0` | `0.0.1` | `0.1.0` |
| `0.2.0` | `0.2.0` | `0.0.1` | `0.1.0` |
| `0.2.1` | `0.2.1` | `0.0.1` | `0.1.0` |
| `0.2.2` | `0.2.2` | `0.0.1` | `0.1.0` |
| `0.2.3` | `0.2.3` | `0.0.1` | `0.1.0` |
| `0.2.4` | `0.2.4` | `0.0.1` | `0.1.0` |
| `0.3.0` | `0.3.0` | `0.0.1` | `0.1.0` |
| `0.3.1` | `0.3.1` | `0.0.1` | `0.1.0` |
| `0.4.0` | `0.3.1` | `0.0.1` | `0.2.0` |
| `0.5.0` | `0.3.1` | `0.0.1` | `0.3.0` |
| `0.5.1` | `0.3.2` | `0.0.1` | `0.3.0` |
| `0.6.0` | `0.4.0` | `0.0.1` | `0.3.0` |
**This build accepts exactly `0.6.0`**, by equality, in both authored files. Any other value — including every earlier row — is the ordinary `unsupported_schema_version` refusal, located at the key. The rows are kept because identities already computed under them keep their meaning; a row is not a promise that the current parser understands that surface. The notes below record what each row moved, as history.

`0.6.0` moves only the Ritual domain, to `0.4.0`: consumer-declared admission replaces producer routing. `when` (with `after` as its sugar), declared `outcomes`, loops declared at their entry (`max_visits`, `again`, `state`, `iteration`), concurrency groups, cohort count outcomes, the `expansion.item` template source, current-occurrence guarded inputs, and `[ritual.acknowledge]` join the grammar; producer-side `route` and `policy`, the reserved `otherwise`, `carry` and `visit.*`, the expansion site's `item` key, and Gather `member-outcome` leave it. Being a removal, it advances the pre-1.0 minor. The project domain stays at `0.3.0` and the overlay at `0.0.1`, so a `giwri.toml` changes only its declared `giwri_schema`. There is no migration of documents or of recorded history, and no earlier Ritual surface is read.

**Implemented breaking Ritual-surface correction (2026-08-29):** `effect` leaves the filesystem binding vocabulary entirely and first-class engine-side Capture/Publish Summons join the Ritual surface under [`boundary-summon-semantics.md`](boundary-summon-semantics.md). The implemented parser is `0.3.0`, moving only the Ritual domain. `project.capture` remains the instance-admission Capture rather than becoming a hidden Summon; explicit Capture Summons may occur later but only refine the project `[capture]` grant; the initial Publish surface is safe/create-only with no `mode` key and no output slots; uncertain partial publication terminalizes as `publish_ambiguous`. No backward-compatibility decoder or migration shim is required before 1.0.

The later rows are the property stated rather than asserted. `0.1.0` moves the `[ritual]` surface (`ambiguous_retry`, the closed capability vocabulary) and the `giwri.toml` surface, and deliberately leaves `fault_overlay` at `0.0.1` because nothing in the overlay surface changed. `0.2.0` moves only the `[ritual]` surface — named Runtime definitions, the retired per-Summon `runtime` table, and `timeout` as a Summon-level key — and leaves both other domains exactly where they were. `0.2.1` moves only the `[ritual]` surface again — Runtime-authored non-secret `env` (Milestone 2.1 R4) — and is a backward-compatible addition, hence a patch bump rather than a minor one. Every normalized-Ritual identity that declares `env` therefore changes across this row; a Ritual that omits `env` is byte-identical, because an omitted table is absent from the record exactly like every other omitted collection. `0.2.2` moves only the `[ritual]` surface once more — Runtime secret requirements (Milestone 2.1 R5) — and is likewise a backward-compatible addition and therefore a patch bump. It carries names only: which engine-private credential the environment requires and through which delivery adapter it reaches the payload, never a credential itself. `0.2.3` moves only the `[ritual]` surface once more — an optional `source` on a named Runtime (Milestone 2.2 O1), naming the OCI reference a hermetic provider realizes the Runtime from — and is again a backward-compatible addition and therefore a patch bump. A Runtime that omits `source` keeps meaning today's bootstrap/host realization, byte-identical to before this row. `0.2.4` moves only the `[ritual]` surface once more — a second provider tag, `source = { nix = "<installable>" }` (Milestone 2.3 N1), joining the `oci` tag beneath the same `source` key — and is again a backward-compatible addition and therefore a patch bump. Joining is all it does: the outer table, the `oci` tag, and every Runtime declaring neither record exactly what they recorded before this row. `0.3.0` is the one breaking row among them: it moves only the `[ritual]` surface — `effect` leaves the filesystem binding vocabulary and the two boundary Summon kinds join it — and, being a removal, advances the pre-1.0 minor rather than the patch. `0.3.1` moves only the `[ritual]` surface once more — the one-way STDIO boundary: a Summon-level `stdin`, a `stream` slot adapter with its own `limit`, and `diagnostic_capture` at both Summon and Ritual level — and is again a backward-compatible addition and therefore a patch bump. Every one of those is an addition: nothing already authorable changes meaning or spelling, and a Ritual declaring none of them records exactly what it recorded before this row. Every normalized fault-overlay record has stayed byte-identical across all eight bumps, which is what domain isolation is for. `0.4.0` is the first row that moves the `giwri.toml` surface since `0.1.0`, and the first that moves it in a breaking direction: `[project].id`, the project's own durable identity, becomes a **required** key, so a manifest accepted before this row is refused after it. That is a removal from the accepted set rather than an addition to it, hence the pre-1.0 minor on both the project domain and the authored constant. The `[ritual]` and `fault_overlay` surfaces are untouched, so every normalized-Ritual and normalized-overlay identity is byte-identical across it — a project declaring an `id` records exactly the Ritual bytes it recorded before. There is no migration: an already-initialized project is edited by hand, and `giwri init` mints the identity for a new one. `0.5.0` is the second breaking row on that surface and the second to move only it: Capture becomes an explicit allowlist, so `[capture] include` is required and a manifest that states none is refused; a grant `exclude` may not reach the fixed project-reserved manifest; every `[ritual.<alias>].path` must be covered by the effective grant and may not widen it; the `unmapped` policy key joins `[capture]`; and recorded Capture evidence gains the resolved `reserved` set, which is why one row covers both the authored break and the record's new member. The `[ritual]` and `fault_overlay` surfaces are untouched again, so every normalized-Ritual and normalized-overlay identity is byte-identical across it too. There is no migration and no versioned parser for a `0.4.0` document: it is the ordinary `unsupported_schema_version` refusal, located at the key.

`0.5.1` moved only the Ritual domain, to `0.3.2`, for a producer-routed bounded-recurrence surface: invocation arguments and shapes, typed input sources and deliveries (all kept in `0.6.0`), and producer-side route rules and visit-bounded carry (removed in `0.6.0`). The project and overlay surfaces were untouched.

One authored constant therefore cannot name a combination of domain versions the build does not implement — the failure mode a per-domain key invites, where each key is individually valid and the combination is not — and an author has one thing to write and one thing to bump. This is the shape Rust editions and Compose file versions converged on for the same reason. The bookkeeping the table adds is engine-side and pinned by tests.

**The per-domain versions are what the normalized records carry**, never the authored constant. This is what keeps domain isolation intact across a bump: when a future `giwri_schema` moves only the overlay surface, its table row leaves `ritual` where it was, and every existing Ritual record stays byte-identical — the same definition still has the same `normalized-definition` identity. Had the records carried `giwri_schema` itself, that bump would silently renumber every domain of every document. None of these is the canonical *record* schema either, which is an engine-side encoding version carried inside digested bytes and never authored.

The mapping table is **history, not parser dispatch**. A build accepts exactly its current `SCHEMA_VERSION`; retaining older rows does not promise that the current parser understands those older authored surfaces. A different `giwri_schema` is a hard located error at the key. An explicit, recorded schema migration — a new revision linked to the original, never a rewrite of it — is a possible future capability (`DEFERRED.md`), not part of this build. Reconstructing an old workflow exactly therefore means running the binary that matches its declared version. Until `1.0.0` the surfaces remain in flux and a bump may well be breaking, so pinning the binary alongside the definition is the expected practice rather than a workaround.

Reserved for the multi-file definition layout of `definition-bundling-and-continuation-semantics.md` (a Ritual document beside its own `faults.giwri`): every file of one authored definition declares the same `giwri_schema`, and a disagreement between them is a typed error rather than a precedence question.

## Entries

Every Ritual declares its activation roots explicitly:

```toml
[ritual]
name = "ci-pipeline"
entries = ["fetch-sources"]
```

- `entries` is **required** and names declared Summons. Entry is never inferred from graph structure, and validation checks the declaration against it (`invalid_entry`, located at `ritual.entries` or at the Summon): a Summon that waits for nothing, because no admission alternative has any requirement, must be listed, and a listed Summon that waits for any fact is refused, since a root that waits could never start. Reading an invocation argument or `project.capture` is not waiting: both exist from GraphInstance admission.
- An expansion template may not be a declared entry: it is admitted only by its expansion site.
- **Selection**: at invocation (including deferred/queued starts) the invoker selects which entries activate. A Ritual with exactly one declared entry needs no selection — the sole entry is selected automatically. With two or more, selection is mandatory: invocation without one fails with a message enumerating the configured entry points and telling the user to pass one (`--entry`). Several entries may be selected together.
- The selected entry set is recorded in the effective configuration snapshot, never in the definition: same definition revision, different selections are different instance configurations.
- Why an entry was chosen — the external precondition — stays outside GIWRI, per semantic opacity. An entry the invoker did not select admits nothing, so its facts never exist and whatever requires them is never admitted. No placeholder Activation is recorded for it.

A command Summon or an explicit Capture Summon may be an entry if it waits for nothing. `project.capture` itself is not an authored entry; it is established once during GraphInstance admission before selected entries become eligible.

A fill's `entries` play two parts. On its own, they are its activation roots, as above. Composed, they are where the Alcove's admission is pushed down: each gains the Alcove's `when` and `after`, and none is an entry of the composed graph.

## Invocation arguments

```toml
[ritual.argument.max_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 10 }
default = 3
```

- **`[ritual.argument.<name>]`** declares one named, non-secret JSON value accepted from an invocation (`giwri invoke --argument <name>=<json>`, repeatable once per argument). `kind` is required and is `"json"`, the only kind. `shape` optionally constrains the value; `default` supplies it when the invocation omits it, and must satisfy the shape. The values are recorded once per GraphInstance and never change within it.
- **`shape`** is a closed vocabulary keyed by `type`: `"any"`; `"boolean"`; `"integer"` with required `min` and `max` (ordered, within the JCS exact-integer range); `"string"` with a required positive `max_bytes`; `"enum"` with non-empty, distinct string `values`; and `"object"` with `fields`, a table of field names to shapes. The same vocabulary shapes `kind = "json"` slots and `state` values.
- An argument is read as `invocation.<name>`, and a json field of it as `invocation.<name>.<field…>`: by `input`, delivered at a `target` or through `env`. A `value` atom in `when` or `again` must read a JSON slot, so an argument reaches control only through a Summon that reads it and declares outcomes. A loop budget (`max_visits`) accepts only an invocation argument. `invocation` is a reserved producer name.

## Runtimes

A **Runtime** names the reusable execution environment and ambient authority from which a Waking is realized. Runtimes are declared once, at Ritual scope, and selected by name (in a composed Ritual, each fill's `default-runtime` applies to its own command Summons only):

```toml
[ritual]
name = "ci-pipeline"
entries = ["fetch-sources"]
default-runtime = "offline"          # optional; the Runtime an unselecting command Summon resolves to
diagnostic_capture = "discard"       # optional; the Ritual-wide setting a Summon declaring none falls back to

[ritual.runtime.offline]             # a Runtime declaring nothing grants nothing

[ritual.runtime.agent]
capabilities = ["network"]
secrets = [{ ref = "agent-api", env = "AGENT_API_KEY" }]

[ritual.runtime.publish-api]
capabilities = ["network"]
secrets = [{ ref = "github", file = "github-token" }]
```

- **`[ritual.runtime.<name>]`** — one named Runtime definition. The V1 definition surface is `capabilities`, `env`, `secrets`, and `source`. `capabilities` is a **closed** set whose V1 membership is exactly `network`; an unknown capability string is a located validation error naming the accepted set rather than an inert declaration, because the `ambiguous_retry` default is derived from what the declared capabilities are classified as, and an open string list could not be classified without guessing what the process would do — exactly what AR-INV-01 forbids. `Capability` says what authority was granted, never what was done with it; widening the set is a `giwri_schema` change. **[Settled 2026-08-28]** `env` — a table of string keys to string values — is the Runtime's authored non-secret process environment (Milestone 2.1 R4): execution-relevant machinery configuration such as `RUST_LOG`, distinct from the workflow's semantic dataflow, and distinct from a provider's own default environment contribution, which `env` overrides on a name collision. **[Settled 2026-12-03]** The kernel sandbox likewise tells every payload `HOME=/home/giwri`, its empty writable home facility; that facility default outranks a provider's `HOME` and yields to an authored one, and `giwri check` warns (`authored_home_unwritable`) when an authored `HOME` lies outside `/tmp`, `/home/giwri`, and every writable scope of a Summon using the Runtime (`docs/runtime-environment-and-secret-semantics.md` §10.1). **[Settled 2026-12-03]** `name_service` — `"generated"` (the default) or `"realization"` — chooses where a kernel-sandboxed payload's `resolv.conf`, `hosts` and `nsswitch.conf` come from: GIWRI's fixed template, replacing the realization's own, or the realization's own files untouched, for an image or flake prepared with a network configuration of its own. No value names the host, and there is no authored resolver list (`docs/execution-sandbox-isolation.md`). It is a closed keyword; anything else is a located `UnknownValue` at `ritual.runtime.<name>.name_service`. It joins Runtime-definition identity only as `"realization"`, so omitting it and spelling the default are one contract, and every Runtime recorded before the key existed keeps its identity. It is an optional additive field, so it joins the surface under `giwri_schema` `0.6.0` without a version change, as the pre-1.0 policy above provides. It is a set-like keyed map like every other authored map here: authored key order is not identity, and an omitted or empty `env` are one contract. `env` participates in Runtime-definition identity exactly as `capabilities` does, because it is equally non-secret and equally execution-relevant; a secret **value** may never appear here. **[Settled 2026-08-28]** `secrets` — a list of `{ ref = "<name>", env = "<VARIABLE>" }` or `{ ref = "<name>", file = "<file-name>" }` entries — is the Runtime's declared secret requirements (Milestone 2.1 R5). Each entry names the engine-private credential the environment requires and exactly one of the two V1 delivery adapters: `env` delivers the resolved value as that process-environment variable, and `file` delivers it as an ephemeral file of that name inside a directory **GIWRI** owns. `memfd`/file-descriptor passing is a deliberately deferred third adapter and is not part of this surface. The file adapter names one path component and never a path: placement is a law (`docs/runtime-environment-and-secret-semantics.md` §8.0) — owner-only `0700` directory, `0600` file, outside every declared scope and outside the project and engine-private roots, unreachable by the alias walk and never a harvest candidate — and an authored absolute path would let a document defeat it, so a separator, `.`, or `..` is a located validation error. A Runtime requires each secret once and delivers at most one secret to each destination; a repeated `ref`, or two entries sharing an `env` variable or a `file` name, is a located validation error, because which credential landed where would otherwise depend on authored order. The destinations GIWRI itself names count as destinations under that same rule: the companion path variable below is derived from the `ref` by a **non-injective** canonicalization, so two file entries whose references canonicalize alike — `model-prod` and `model_prod` — claim one variable, as does a file entry whose companion variable is already an authored `env` key or an env-delivered secret's variable. Each is the same located duplicate-destination error at the Runtime's `secrets`. `secrets` participates in Runtime-definition identity exactly as `capabilities` and `env` do: which credential a Runtime requires, and the form it arrives in, is part of the environment contract, and a realization obtained for a Runtime that receives no credential must never be reused for one that receives a publishing token. The whole of an entry is two names, so a secret **value** has no key to occupy anywhere on this surface — an authored `value` key is refused as an unknown key on a closed surface. **[Settled 2026-08-28]** A `file` entry's *path* is likewise not authorable, and the payload is told it at launch instead: Milestone 2.1 R6 delivers a companion non-secret environment variable `GIWRI_SECRET_FILE_<REFERENCE>` — the entry's own `ref`, upper-cased, with every character that cannot appear in a variable name replaced by `_` — whose value is the absolute path the file was placed at. It is engine-supplied rather than authored, and it carries a path rather than a credential, which is why it belongs to the composed non-secret environment the Waking body explains. Because the canonicalization is lossy, distinct references can name one companion variable, and a companion variable can name what an authored `env` key or an env-delivered secret already claims; validation refuses every such collision at authoring rather than letting delivery arbitrate one, so a payload is never handed one variable carrying another credential's path. **[Settled 2026-08-31]** `source` — an optional tagged table naming the provider a hermetic Runtime realization comes from (Milestone 2.2 O1) — is the fourth and, for now, last member of the surface. It admits exactly one tag at a time, from a closed set of two. `source = { oci = "<reference>" }` names a reference following the ordinary `registry/repository[:tag][@sha256:<digest>]` grammar; a malformed reference is a located validation error at `source.oci` rather than an inert string. **[Settled 2026-09-01]** `source = { nix = "<installable>" }` (Milestone 2.3 N1) names one Nix *installable*, and GIWRI parses none of it: the installable grammar is Nix's own evolving question — flake URLs, registry aliases, attribute paths — and a second implementation of it here would be a second, disagreeing answer. What is validated at `source.nix` is only what GIWRI is answerable for: the text must name something (not empty), must be one argument rather than a way to reach the provider's own mode switches (it may not begin with `-`, which refuses `--impure` and every sibling at the authored line), must carry no control character, and must be at most 256 characters so the exact authored spelling can be retained beside the realization it produced. Everything past that boundary is a question for the provider, answered when the provider is asked rather than when the document is read. **[Settled 2026-12-03]** A *relative* installable — `./runtime#toolchain` — is relative to the **project root**, the same rule as Capture sources, Publish destinations and alias paths, and never to the directory `giwri` was invoked from. GIWRI still parses none of the installable: it runs every Nix invocation with the project root as its working directory, so one Ritual text names one Runtime from every shell, and Runtime-definition identity stays the authored string, whose meaning is now stable. **[Settled 2026-12-04]** `source.nix` may instead be a **table** naming a package set GIWRI renders: `[ritual.runtime.<name>.source.nix]` with `nixpkgs = "<40-hex revision>"` and `packages = ["<attribute path>", ...]`. The revision must be a full lowercase 40-hex revision (a branch or short hash is a located `invalid_nix_package_set` at `nixpkgs`). `packages` is a set: non-empty, at most 256 entries, each at most 128 characters and made of `.`-separated components `[A-Za-z_][A-Za-z0-9_'-]*`; a malformed or duplicate entry is located at `packages[i]`, and too many at `packages`. The table is closed — any other key is unknown. Its record is `{"nix":{"nixpkgs":…,"packages":[…sorted…]}}`, so authored order is not identity and the inline and standalone-table spellings record alike; the string form records exactly what it recorded before. It is an optional additive form under `giwri_schema` `0.6.0`, with no version change. What GIWRI does with it — rendering, the nixpkgs pin recorded on first use, the preserved provider input — is `docs/runtime-environment-and-secret-semantics.md` §4.1. A `source` table naming both tags at once is a located validation error rather than a precedence question: one Runtime is realized by one provider. A digest-qualified reference is **immutable** — every valid resolution of it must agree — while a tag (including the implicit `latest` a reference with neither tag nor digest names) is **mutable** and different Wakings of one graph instance may truthfully resolve it to different realizations over time; the parsed `OciReference` states which case applies rather than leaving a reader to infer it from presence of `@`. A Runtime with no `source` keeps meaning exactly what it means today — the weak bootstrap/host userspace realization — so this addition changes no existing Runtime's behavior. `source` selects **which userspace** a Runtime realizes; it says nothing about **kernel confinement**, which is a wholly separate axis chosen once per invocation by execution mode (the default kernel sandbox, or `--unsandboxed`), not by anything on the Runtime. The two axes cross freely and V1 admits, refuses nothing among, and does not couple any of the four combinations:

| | default kernel sandbox | `--unsandboxed` |
| --- | --- | --- |
| no `source` (bootstrap/host) | ambient host userspace, kernel-confined | ambient host userspace, unconfined — the weak, unsandboxed bootstrap Runtime realization |
| `source = { oci = ... }` | resolved/materialized OCI image, kernel-confined | resolved/materialized OCI image, unconfined |
| `source = { nix = ... }` | Nix-realized store closure, kernel-confined | Nix-realized store closure, unconfined |

`source` participates in Runtime-definition identity exactly as `capabilities`, `env`, and `secrets` do: two Runtimes differing only in declared source — in which provider tag they name, in which of a repository's tag or digest they name, or in which installable they name — are two environment contracts, and a realization obtained for one must never be reused for the other. Nothing infers that an OCI userspace and a Nix closure are the same execution environment; equal outputs would not make them so. The tagged-table shape is deliberate, and Milestone 2.3 N1 is where it was measured rather than merely claimed: `nix` joined the outer table without displacing `oci` or changing what a Runtime declaring neither records, which is exactly what the shape promised. An authored key that is neither tag is still refused as unknown, so the surface stays closed. Declaring a source does not itself obtain a realization, and for OCI the two halves landed in separate slices: Milestone 2.2 O1 landed the authored grammar, the identity, and an executor that truthfully routes a sourced Runtime to a distinct provider adapter rather than silently falling back to the host, and O2 landed the real resolution behind it. Nix followed the same two-slice path: N1 landed the authored half, and Milestone 2.3 N2 landed the realization adapter behind it, so a Runtime declaring a Nix source now validates, carries its source into Runtime-definition identity, and is routed to a provider that composes ordinary Nix tooling to realize one executable environment and record the exact output path and stated runtime closure it obtained. It is never routed to the bootstrap provider, which would run a Waking on ambient host userspace under a record pinning a hermetic Runtime. N3 landed the projection of that closure into the sandbox: a Nix realization states one read-only projection per distinct closure member — directory, regular file, or link, the last reproduced rather than bound — each at its own native absolute store path inside the private root, with no synthetic root filesystem (see `docs/execution-sandbox-isolation.md`). N4 landed the environment contribution that completes the pair: the realized output's `bin` becomes the realization's `PATH` (and, since 2026-12-04, an output carrying nixpkgs' `etc/ssl/certs/ca-bundle.crt` also contributes `SSL_CERT_FILE` and `NIX_SSL_CERT_FILE` at it), composing beneath this Runtime's authored `env` under the same collision rule any provider default follows — so `env` overrides a Nix contribution exactly as it overrides an OCI one, which is the whole of what an author has to know about either.
- **`default-runtime`** — optional, and names a declared Runtime. A dangling default is a validation error located at the key that wrote it, whether or not any command Summon falls back to it.
- **`diagnostic_capture`** — **[Settled 2026-09-05]** optional, and the Ritual-wide member of the same closed `"retain"` / `"discard"` pair the Summon-level key uses. It exists at this level, and `ambiguous_retry` deliberately does not, because the question it answers is a whole-graph one: "how much of this workflow's output am I willing to keep?" is a storage-budget statement, not a per-command safety statement. It is consulted third in the precedence law above — beneath an explicit Summon declaration and beneath the secret-derived `discard` — so a Ritual-wide `retain` can never silently re-enable retention for a Runtime that declares a credential.
- **Every command Summon resolves to exactly one Runtime definition**, directly or by Ritual default. Boundary Capture/Publish Summons do not select a Runtime because no payload process exists. There is no implicit third Runtime source: a command Summon that selects none in a Ritual that declares no `default-runtime` is a validation error, exactly as an activation root is declared rather than inferred. Runtime names are author-facing references; validation resolves every command Summon to one effective Runtime, and the normalized definition pins the Runtime definitions themselves.
- **A command Summon selects a Runtime; it never narrows or extends that Runtime's authority.** There is no per-Summon capability list, no narrowing qualifier, and no extension qualifier. The least-authority idiom is therefore declaring *more* Runtimes, not qualifying one Runtime per call site: a Summon that needs less authority selects a smaller Runtime. Declaring `capabilities` on a Summon is a located validation error saying so, rather than an anonymous unknown key.
- A Runtime no command Summon selects is not an error. Declaring more environments than one traversal needs is the idiom, not a dead declaration.

See [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) for the Runtime layer's full semantics, including the Runtime-realization and provider boundaries this authored surface deliberately says nothing about.

## Summons

There are three mutually exclusive Summon kinds: the command Summon below, and the Capture and Publish boundary Summons under [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

### Command Summon (`0.2.3` and later)

```toml
[ritual.summon.build]
command = ["make", "build"]
reuse   = "exact"                    # omitted -> "never"
ambiguous_retry = "safe"             # omitted -> derived from declared authority
retry = { on = { kind = "exited", exit_code = 75 }, attempts = 3, delay = "1m" }  # omitted -> a failure is final
diagnostic_capture = "retain"        # omitted -> derived from declared authority
runtime = "offline"                  # omitted -> the Ritual's default-runtime
timeout = "15m"
scratch = "4GiB"                     # omitted -> the engine's scratch default
shared_memory = "1GiB"               # omitted -> 64 MiB of /dev/shm
identity = "root"                    # omitted -> uid/gid 1000:1000; opt-in namespace root
stdin = { from = "fetch-sources.manifest" }
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "edit",    path = "/workspace/generated/" },
  { kind = "create",  path = "/dist/" },
  { kind = "scratch", path = "/scratch/" },
]
slots.artifacts = { path = "/dist/", kind = "tree" }
slots.summary   = { stream = "stdout", limit = "8MiB", kind = "collection" }
```

- **`command`** — argv array. Shell interpretation only when explicitly spelled (`["sh", "-c", ...]`).
- **`reuse`** — reuse policy; `"never"` when omitted, per the settled conservative default. **[Settled 2026-09-05]** The vocabulary is the closed pair `"never"` / `"exact"`, and `"exact"` is the **author's determinism assertion**: this Summon's result is a function of its process-visible execution contract and of nothing else. There is no second flag qualifying it. An Activation whose contract matches an eligible prior resolved result is then resolved by substitution, receiving a current-run resolution whose provenance names the source, with no Waking and no process. What the contract covers — and what it deliberately excludes, secret *values* and physical mechanism among them — is stated in [`technical-spec.md`](technical-spec.md); the consequence worth knowing at the authoring surface is that a rotated credential is not a contract change, so a Summon whose output genuinely depends on a secret's value has misdeclared this field. `"exact"` on a Summon whose resolved Runtime grants external-effect authority is a **located validation error** naming both, because substituting is a decision not to run the command and an effectful command's running is part of what it means; put the effectful step in its own `"never"` Summon. Distinct results recorded under one contract are kept as evidence that the assertion was false rather than treated as an integrity failure, and `--why` reports how many were seen.
- **`ambiguous_retry`** — whether replay is permitted after a recorded Waking that never produced an authoritative `WakingResult`. The vocabulary is the closed pair `"safe"` / `"unsafe"`, and the field is optional. Omitted, the effective value is **derived from declared external-effect authority**. The Summon's Runtime reference is resolved first, so the authority the derivation reads is the effective Waking external-effect authority. Today that means the effect-capable capabilities of the **resolved** Runtime definition; future typed effect interfaces join the same effective-authority set when they exist. The effective value is `unsafe` when that union is non-empty and `safe` otherwise. This is one derivation with one implementation; moving capabilities onto the Runtime moved where it looks, not what it is. An explicit declaration wins in both directions, including the one that merely restates the derived value — the normalized record keeps `ambiguous_retry` only when it was authored, because recovery provenance has to be able to say that an *explicit* declaration authorized or blocked replay. The effective Activation envelope records the effective value always. **State it on every networked step.** An interrupted `unsafe` attempt holds its run, and no command releases it: the run can only be started again. A step that calls a model and writes only to its own view is `"safe"`; one that sends, posts, or deploys something is `"unsafe"`. `giwri check` reports a networked step that states neither (`unstated_ambiguous_retry`). See [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md); this field governs only the missing-result state, never a known terminal outcome.
- **`retry`** — **[Settled 2026-12-27]** which known failures are temporary, so that another Waking of the same Activation follows one. `on` is required: one test, or a list of them, in the vocabulary a condition's `attempt` uses (`exited` with its `exit_code`, `signalled`, `timed_out`, `never_launched`). `attempts` is required too: the total number of Wakings, from 2 to 10. `delay` is the wait before each retry, in the grammar of `timeout`; omitted, there is none. Every attempt reads the same resolved inputs under the same ceilings, and none after the first is answered by exact reuse. A failure `on` does not name settles the Activation at once, and so does the last attempt's, so `when`, `evidence-from` and `why` read the attempt that settled it. An output contract that is not satisfied is never retried, and neither is an attempt the engine ended for passing a stream `limit` or its scratch bound, whatever the process then exited with. Exit code 0 is refused (`invalid_retry`), and so is an exit code one of the Summon's own `outcomes` claims, because that attempt resolves. A member of a fail-fast group has not settled between attempts, so its failure does not count toward `stop-on`, and a stop cancels it. A boundary Summon refuses the key with every other command-only field. The key joins the normalized-Ritual record only when authored, as an additive optional field under `giwri_schema` `0.6.0`, and moved no version. An attempt with no recorded result is `ambiguous_retry`'s to answer for; its replay counts toward `attempts`.
- **`scratch`** — **[Settled 2026-12-04]** the byte half of the Waking's engine-provided writable-scratch footprint (`/tmp` and home), a member of `EffectiveResourceCeilings`. It is written in the slot `limit`'s own grammar (a positive count of `B` / `KiB` / `MiB` / `GiB`, one authoring per ceiling, located errors naming the key), and it is a Summon key for the reason `timeout` is: the bound belongs to one attempt, not to the reusable environment. Omitted, the engine's default applies (`DEFAULT_SCRATCH_BYTES`, 1 GiB); authored or defaulted, the effective value is recorded on the Waking's envelope and is therefore in the reuse key. The **entry** half is not authorable: it also caps what one watchdog walk costs, so it stays engine policy ([`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md) §8). On the explicitly unsandboxed backend an authored value is recorded and the dimension stays `not_established`, exactly as the default does (§9 there). The key joins the normalized-Ritual record only when authored, so a Ritual that omits it is byte-identical to before; it is an additive optional field under `giwri_schema` `0.6.0` and moved no version. A boundary Summon refuses it with every other command-only field.
- **`shared_memory`** — **[Settled 2026-12-31]** the size of the Waking's private, in-memory `/dev/shm`, a member of `EffectiveResourceCeilings` written exactly as `scratch` is. Omitted, it is `DEFAULT_SHARED_MEMORY_BYTES`, 64 MiB; there is no spelling for none, and the entry bound is not authorable. Like `scratch` it is recorded on the Waking and in the reuse key, stays `not_established` on the unsandboxed backend, joins the normalized-Ritual record only when authored, moved no `giwri_schema`, and is refused on a boundary Summon ([`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md) §8).
- **`identity`** — the payload identity inside its private user namespace. Omitted, the payload remains `1000:1000` with all capability sets cleared. `"root"` explicitly requests `0:0` and the capabilities of that nested user namespace; this is not host root and does not grant authority over the parent mount namespace. Landlock and filesystem scope rules still apply. The Waking records the effective uid/gid, and the normalized Ritual identity includes this declaration. Boundary Summons refuse it with every other command-only field.
- **`runtime`** — the name of the Runtime this Summon selects. Omitted, it resolves to the Ritual's `default-runtime`. The value is a reference and nothing more: it never restates, narrows, or extends what the definition declares.
- **`timeout`** — the wall-clock member of `EffectiveResourceCeilings`. **[Settled 2026-08-27]** The grammar is a positive decimal count followed by one of the closed units `s` / `m` / `h`, with nothing else: no whitespace, no sign, no fraction, no compound `1h30m`, no bare number, and no fourth unit. A leading zero and a zero count are both rejected, so the accepted text and the parsed duration's own rendering are byte-identical and one duration has exactly one authoring. The grammar is enforced at parse time with a located error naming the authored key, because an executor that interpreted `"15m"` at run time would be deciding authored meaning, and two executors could decide differently. `60s` and `1m` are the same ceiling and remain distinct authorings, so the normalized record — which digests the authored document — still tells them apart. Widening the unit set or admitting compound durations is an additive `giwri_schema` change. **[Settled 2026-08-28]** The ceiling is one attempt's bound rather than part of the reusable environment envelope, so it is authored on the Summon and not on the Runtime that Summon selects. [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md) generalizes this law to generic machine resources. **[Closed 2026-09-06]** The V1 resource vocabulary is now closed on measurement, and it adds **no authored key**. The mechanism-truth spike ran, and [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md) §8 admits five dimensions, of which none needs a new spelling here: wall clock is this key; the two stream capture ceilings are the claiming slot's `limit`; core-file bytes is an engine constant fixed at zero, which no value a workflow could choose changes anything a Waking can observe; and the engine-provided writable-scratch footprint is pinned execution policy in V1. Five further `setrlimit` mechanisms were measured and *not* admitted, because each bounds one process — or, for `RLIMIT_NPROC`, one account — rather than one Waking. A later plan that admits an authored footprint, or a dimension a cgroup backend can honestly carry, adds the key deliberately; a test pins the absence so it cannot arrive by accident. **[Revised 2026-12-04]** One did: the scratch footprint's byte half is now the Summon's `scratch` key, below; its entry half stays engine policy. **[Revised 2026-12-31]** So did a sixth dimension, the private `/dev/shm`, whose byte half is `shared_memory`. **[Settled 2026-09-05, revised 2026-09-06]** The one-way STDIO boundary surfaces the second finite ceiling, and it *is* a member of that vocabulary: R0 admitted the two stream ceilings on the measured fact that the engine's bounded reader enforces a per-Waking, backend-independent bound on engine-owned storage, and the effective value is recorded in the Waking's `EffectiveResourceCeilings` beside every other ceiling. One authored spelling serves both readings — how much of a payload's output is admissible as that named value, and how many bytes the Waking may cause the engine to hold — and the slot-contract reading stands on admissibility while yielding on the vocabulary point. It is authored beside `stream`, and it is documented under [Stream slots](#stream-slots) below.
- **`stdin`** — **[Settled 2026-09-05]** the one declared immutable file value the payload reads on its standard input, written as one table: `stdin = { from = "<producer>.<slot>" }`. Omitted, the payload's standard input is empty. It is deliberately **not** an `input` entry and **not an input binding**: every binding states a `target` and an `access` and contributes a projection at that target in the execution view, and a stdin declaration has neither — the bytes reach the payload as an ephemeral descriptor and are never a node of the view, so no conflict or overlap rule has anything of it to see. What it *does* share with an input is the **dependency**: like a non-optional `from`, it is a requirement of every admission alternative, satisfiable only by a resolved producer, and the static topology document shows it as an input dependency; a refusal concerning it is located at `ritual.summon.<name>.stdin.from`. The source slot's declared kind must be `file`: a tree has no single byte sequence to be, and delivering a collection's canonical bytes would make the surface's one structured value type indistinguishable from a file that happens to hold JSON. Both are located validation errors, as is `evidence-from`, which is claimed and refused by name because retained failure evidence has no standard-input form. One table, never a list: a payload has exactly one standard input, and a list would make its cardinality a runtime question. The table shape — rather than a bare `stdin = "producer.slot"` — is what lets a later source class join additively.
- **`diagnostic_capture`** — **[Settled 2026-09-05]** whether the engine keeps this Waking's *unclaimed* standard output and standard error as failure evidence. The vocabulary is the closed pair `"retain"` / `"discard"`, and the field is optional. It governs diagnostic capture only: a stream a slot claims is a semantic output, and this policy never touches it. Omitted, the effective value is **derived from declared authority**, and the precedence is a four-step law: an explicit Summon declaration in either direction wins; otherwise `discard` whenever the **resolved** Runtime declares any `secrets`; otherwise the Ritual-wide `[ritual] diagnostic_capture`; otherwise `retain`. The secret-derived refusal sits *above* the Ritual value on purpose — a Ritual-wide `retain` is a storage-budget statement made once for a whole graph, and letting it silently re-enable durable retention of a credential-bearing Runtime's stderr would turn a broad convenience into a narrow leak. Re-enabling stays possible and stays a per-command decision, which is exactly what an explicit Summon `retain` is. As with `ambiguous_retry`, the normalized record keeps the key only when it was authored and the effective Activation envelope records the effective value always. **The policy decides only what is kept, never what happens:** an unclaimed stream is always drained through the engine's own bounded reader whichever value is effective, so `retain` and `discard` present the payload with the identical execution contract and differ only in whether the engine writes anything down. See [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §3.1.
- **`binding`** — filesystem bindings only: `kind` is one of the closed five (`read` / `edit` / `create` / `scratch` / `cache`); `path` names one node and its descendant scope under the settled path algebra. **[Settled 2026-12-10]** A `cache` binding also requires `name`, a `CacheName`: the authored-name charset, one path component, never `.` or `..`, which selects the project's persistent cache `.giwri/cache/<name>`. `name` is refused on every other kind, and one Summon binds a cache once (`duplicate_cache_name`). A cache path may not equal, contain, or lie inside any other binding path, input target, or slot path of the same view (`overlapping_cache_scope`): a cache is its own mount, and its contents never enter the result graph. The binding normalizes as `{kind, name, path}` and every other binding exactly as before, so `giwri_schema` stays `0.6.0`. The declared contract — name and path — is in the execution envelope and the exact-reuse key; the cache's contents and generation are not. Semantics: [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §10a. A trailing slash is insignificant. Equal scopes do not establish priority; the defined equal-scope composition remains `read + edit = edit`. **`effect` is not a binding kind in the settled V1 model.** Waking external-effect authority is declared through effect-capable Runtime capabilities and future typed effect interfaces, never a generic path-shaped binding. See [`effect-authority-semantics.md`](effect-authority-semantics.md).
- **`slots`** — the named semantic outputs of the Summon's result contract ([Slots](#slots)).
- **`when`, `after`, `outcomes`**, and the loop keys **`max_visits`, `again`, `state`** — the Summon's admission and classification, described under [Declared outcomes](#declared-outcomes), [Admission](#admission-when-and-after), and [Loops](#loops). None of them names another Summon's consumers.
- **`input`** — consumer-side value bindings ([Inputs](#inputs)). A `read` binding for an input target is implied by the input entry itself and is not declared twice. `target` names one node under the same rule as `binding`, and the trailing slash is equally insignificant there: whether the bound value is a file, a tree, or a collection is settled by the **declared kind of the slot it binds**, never by the punctuation of the target. An `edit` binding may name that exact same scope: the input supplies the immutable base and the edit grants private mutable authority over the whole materialized value. This is especially useful for agents that may need to modify or create files anywhere in a workspace and whose eventual edit set cannot be predicted statically. Narrow edit scopes are an authoring convention for least authority and tighter envelopes, not a correctness requirement. Each input entry is stated once: two entries in one `input` list that bind the same value at the same node under the same access are a validation error, because the repetition would declare one delivery twice — and, the slash being insignificant, `/in` and `/in/` are the same node for that comparison.

`create` names the origin/lifecycle of a filesystem scope, not whether that scope is a semantic result. It asserts fresh private writable state that is persistence-eligible. **A `create` or `scratch` scope is a new directory**, even when its path looks like a file name: to write `/out/result.json`, bind `/out/` and put the slot at `/out/result.json`. A `file`, `json`, or `collection` slot at such a scope's own path, or above it, can never be satisfied, so a Ritual read from the project's files is refused with `slot_at_fresh_directory`, located at the slot. A Ritual a run already pinned is not held to this, so its history still reads. Semantic outputs are declared by `slots`; an `edit` scope may therefore be exposed as a downstream output by a slot without any `create` binding.

At the scope-algebra level, an equal-scope `read` plus `edit` pair reduces to one effective editable scope; a future linter or algebraic Ritual simplifier may report that reducibility as an authoring hint. Such a diagnostic must not imply that broad edit authority is itself redundant or undesirable: authors may deliberately grant a coding agent the entire workspace because the files it must touch do not exist or cannot be known in advance.

Path spelling is layered: the **normalized** definition record digests the path exactly as authored, because that record is the authored document's identity, while the effective execution view states the node with any trailing slash dropped. Two documents differing only in a trailing slash therefore have different normalized identities and identical execution views.

### Boundary Summons

Boundary Summons execute in the engine with no Waking and are distinguished from command Summons by exactly one of the mutually exclusive keys `capture` or `publish`.

```toml
[ritual.summon.observe]
capture = { source = "incoming/" }
slots.snapshot = { kind = "tree" }

[ritual.summon.release]
publish = { from = "build.artifacts", destination = "dist/" }
after = ["vigil"]
```

- **Capture Summon** — a fresh later observation of mutable project state. `source` is project-root-relative and the effective observation must refine the project `[capture]` grant. The same path-scope include/exclude vocabulary may narrow it further; globs are not introduced. It declares exactly one file/tree slot, may be an entry or a later node, and has no Runtime, filesystem bindings, timeout, `ambiguous_retry`, or reuse substitution — a `reuse` key on a boundary Summon is refused by name, alongside every other command-only field.
- **Publish Summon** — applies one upstream immutable file/tree value to a project-root-relative destination through the engine. With no `mode` it is safe/create-only. `publish = { from = "<producer>.<slot>", destination = ".", mode = "merge", base = "project.capture" }` instead merges a tree three ways into the project's own root ([`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §13.2). The mode, destination and base are all written out, and those are the only values a merge admits: the base is the admission Capture, the project state the run started from. It has no slots, but consumers may still depend on its settled result through `after`, `when`, or `<publish>.disposition`. An established pre-mutation collision is `execution_failed`; a merge whose sides disagree changes nothing and is `publish_conflict`, so a Summon that names it in its `when` can resolve the conflict and a later Publish may follow; uncertain partial mutation is `publish_ambiguous`, which a diagnosis, notification, or review Summon may name in its `when` or read through `<publish>.disposition`. A Publish Summon any of whose admission alternatives can be satisfied by an upstream `publish_ambiguous` is refused: an ambiguous Publish is reconciled, never retried by an automatic second Publish (plan §7.3).
- `.giwri`, `.git`, CAS/registry state, and other engine-reserved paths are invalid Capture/Publish sources or destinations. Execution-time containment must be race-resistant against mutable aliases/symlinks.
- Merge into any other destination, and force, are standalone CLI operations (`giwri publish --mode`), not authored Summons. Destructive modes perform their own preservation Capture internally before mutation rather than requiring an authored Capture predecessor.

Every GraphInstance is admitted through one real project Capture, and both boundary kinds execute on the runtime: `examples/boundary-summons` runs an admission Capture, a later Capture, a Vigil, and a Publish. A boundary Summon may not be a member of a fail-fast group. `giwri capture` and `giwri publish` remain the direct operations outside a Ritual.

### How a payload addresses its scopes

**[Settled 2026-08-29]** Declared **filesystem** view paths are addressed **relative to the payload's initial working directory**, and that convention is portable across realizations: inside a kernel sandbox the initial working directory is the namespace root, where each materialized filesystem scope sits at exactly its view path, and under the unsandboxed bootstrap it is the assembled view root, where each materialized filesystem scope sits at the same relative position. A command spelled `in/hello.sh` therefore means the same thing everywhere. An authored *absolute* spelling such as `/in/hello.sh` is only correct inside the sandbox — under the bootstrap it names the host's own root — so relative spelling is the convention, not merely an option.

A payload that changes directory loses that anchor, and real tools do. So the engine additionally tells every payload, per materialized filesystem scope, the absolute path that scope has **in the payload's own world**, through a companion variable in the ordinary composed environment: `GIWRI_SCOPE_<PATH>`, the view path upper-cased with every character that cannot appear in a variable name replaced by `_` and enclosing slashes contributing nothing — `/work/` becomes `GIWRI_SCOPE_WORK`, `/results/report.json` becomes `GIWRI_SCOPE_RESULTS_REPORT_JSON`. This is the same convention that names `GIWRI_SECRET_FILE_<REFERENCE>` for a file-delivered secret, and the variable is recorded on the Waking body as engine-supplied (`scope_path`) so nobody later mistakes it for authored environment. Two declared paths that would mangle to one variable name are a known non-launch naming both paths, never an arbitrary winner. Commands intended to survive a working-directory change — or to be portable to tools that manage their own — should prefer `"$GIWRI_SCOPE_WORK"` over either spelling of the raw path.

The legacy pre-alpha `effect` binding is not a materialized filesystem scope and acquires no `GIWRI_SCOPE_*` address merely because its old spelling was path-shaped. It is retired at the `0.3.0` correction rather than promoted into a process-visible filesystem object.

## Slots

A **slot is a definition-local named semantic output in a producer's result contract**. It is the stable authored address used to wire graph dataflow inside one normalized definition. For each terminal Waking, GIWRI may observe a candidate immutable value for each declared slot according to that slot's output adapter and contract. When an Activation resolves, its `ActivationResolution` maps the declared slot names to the recorded immutable semantic values exposed to downstream dataflow.

> **Slots name semantic values. They are not snapshots, storage objects, or filesystem paths.**

For an arbitrary shell Summon, V1 obtains slot values through one of exactly two output adapters:

```toml
slots.<name> = { path   = "<view path>",                       kind = "file" | "tree" | "collection" | "json" }
slots.<name> = { stream = "stdout" | "stderr", limit = "<bytes>", kind = "file" | "collection" | "json" }
```

A slot declares **exactly one** adapter. They are not two spellings of one thing: `path` reads a node of the terminal execution view, and `stream` assembles bytes that were never in the view at all. Declaring both, or neither, is a located validation error, and so is a `limit` on a slot that declares no `stream` — bounding a filesystem-backed slot is deliberately outside this surface.

Here `path`/`stream` and `kind` describe **how the shell result is observed and validated**. They do not make `(snapshot, path)` the identity of the slot value or require every producer to manufacture slot values through a filesystem path forever.

The distinction keeps four roles separate even when they share the same underlying CAS nodes:

1. **execution view** — the private process-visible filesystem presented to one Waking;
2. **Waking evidence** — immutable terminal facts/content retained from that physical attempt according to persistence policy;
3. **candidate slot values** — named semantic values observed from that attempt according to the Summon's output contract;
4. **`ActivationResolution` outputs** — the slot values made authoritative for downstream semantic dataflow when the Activation resolves.

A convenient implementation may harvest eligible writable state into one or more Merkle trees and reuse their inner nodes as file/tree slot values. That byte sharing is an implementation/storage optimization, not a requirement that every Waking have one monolithic semantic "result snapshot."

### Filesystem-backed file and tree slots

For `kind = "file"` or `kind = "tree"`, the declared path must exist in the terminal execution view and match the declared kind. The candidate slot value is the canonical immutable file/tree value identified by its `ContentDigest`. Because directory state is Merkle-addressed, an implementation can normally resolve a tree slot to an existing subtree digest without copying its bytes.

A whole-view or whole-scope output is still easy to author when it is genuinely the semantic value the workflow wants to expose:

```toml
slots.workspace = { path = "/", kind = "tree" }
```

That declaration exposes the resulting declared execution view as one semantic output. It does **not** imply that every Summon automatically exposes, persists, or delivers a whole-view value.

### Stream slots

**[Settled 2026-09-05]** A slot may name one of the payload's own one-way output streams instead of a path:

```toml
slots.summary = { stream = "stdout", limit = "8MiB", kind = "collection" }
slots.log     = { stream = "stderr", kind = "file" }
```

This is the semantic half of the one-way STDIO boundary of [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §3.1. It is not streaming and it is not a channel: the bytes are drained by the engine while the Waking runs, and the **value** is observed once, after the Waking has ended, exactly as a path slot's value is. There is no pipe edge, no inter-Waking channel, and no partial value visible to anything downstream.

- **`stream`** — the closed pair `"stdout"` / `"stderr"`. There is no third member and no duplex form.
- **`kind`** — `"file"`, `"collection"`, or `"json"`. `"tree"` is a located validation error: a byte stream has no directory structure to be observed as one. `kind = "stream"` is likewise refused, with a hint, because a stream is an *adapter* and the slot still has to say what its bytes are.
- **`limit`** — the finite ceiling this capture is enforced under: one authored spelling serving both the **slot contract** — how much of a payload's output is admissible as that named value — and, since R0 closed the resource vocabulary on measurement, the corresponding dimension of `EffectiveResourceCeilings`, whose effective value the Waking's envelope records beside every other ceiling. The grammar is a positive decimal count followed by one of the closed units `B` / `KiB` / `MiB` / `GiB`, with nothing else: no whitespace, no sign, no fraction, no compound `1MiB512KiB`, no bare number, and no decimal `kB`/`MB` beside the binary units — a surface offering both would make `1MB` a question rather than a ceiling. A leading zero and a zero count are both rejected, so the accepted text and the parsed ceiling's own rendering are byte-identical and one ceiling has exactly one authoring; `1024B` and `1KiB` remain two authorings of one ceiling, exactly as `60s` and `1m` do for `timeout`. The grammar is enforced at parse time with a located error naming the authored key. `limit` is optional, and an omitted one selects the executor's stated default rather than "no ceiling" — there is no unbounded stream capture. The **effective** ceiling, authored or defaulted, is recorded on the Waking's envelope — in `EffectiveResourceCeilings`, once, rather than beside the stream's mode; see [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md).
- **One stream, one slot.** Two slots of one Summon may not claim the same stream: nothing on this surface says how one sequence of bytes divides between two named values. A command that wants both streams in one value writes `2>&1` in its own argv, which is the shell's answer and is visible in the recorded command.
- **An empty stream is a value, not a failure.** For `kind = "file"` it is the empty file value. For `kind = "collection"` — and for the stream adapter only — zero bytes is the empty collection `[]`, recorded canonically. That asymmetry is deliberate and is stated rather than smoothed over: a path collection slot whose file exists and is empty stays `contract_failed` with `slot_adapter_failed`, because an existing empty file is a producer that wrote something wrong, while a command that printed nothing is a command that found nothing. The engine records `retained_bytes = 0` on the stream's own fact, so `why` can join the empty capture to the candidate rather than leaving a reader to infer it.
- **Overflow is a failure, not a truncation.** A semantic capture is exact or it is failed. A capture that exceeds its ceiling produces no value: the Waking terminalizes `execution_failed` with the registered detail code `stdio_capture_limit_exceeded`, per [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §3.1, and the ceiling is *enforced* — the engine stops reading and ends the Waking — rather than observed after the fact. Whatever bytes were already retained are failure evidence only.
- A boundary Capture or Publish Summon has no payload and therefore no stream a slot could adapt; declaring one is a located validation error. A gather's slot table has no adapter vocabulary at all, and `stream` there is the unknown key it is.

### JSON slots

For `kind = "json"`, the file at the path (or the captured stream) must hold one JSON value, which GIWRI parses and records canonically. An optional `shape` (the [argument shape vocabulary](#invocation-arguments)) constrains it, and a value outside the shape is `contract_failed`. A json slot is what a `value` outcome selector or a `when` `value` atom reads, and what a field projection such as `decide.assessment.verdict` addresses.

### Collection slots

For `kind = "collection"`, the filesystem path is an adapter input, not the final semantic identity. The value at the path must be a **single JSON array** (RFC 8259). GIWRI parses it, validates the collection contract, and records the canonical JCS-encoded collection value under the collection semantic domain. The collection slot therefore resolves to the collection value's content identity, which need not equal the raw file-byte digest of the JSON producer artifact.

JSONL/NDJSON is not accepted in V1 (it is a convention, not a standard, and cannot pass through JCS as one value); accepting it later as a producer convenience would be a purely additive adapter change.

### Contract failure and retained evidence

Slot observation is per slot. If a required slot path is absent, has the wrong kind, or fails its semantic adapter/validation (for example malformed collection JSON), that output contract can make the Waking `contract_failed`. Other declared slots may nevertheless have valid candidate values from the same attempt.

Terminal persistence policy remains independent from slot declaration. Persistence-eligible `edit`/`create` state may be retained as Waking evidence according to the frozen harvesting rules; `scratch` bytes are never retained. Writable content that is retained but is not exposed through a slot remains evidence/history, not an unnamed downstream dataflow value.

Conversely, only declared slot values that participate in an `ActivationResolution` are ordinary downstream outputs. There is no pathname-based escape hatch for consumers to bind arbitrary producer-internal retained content.

### Definition-local names, not longitudinal identity

`build.artifacts` is a stable authored reference within one normalized definition and can remain unchanged across ordinary revisions when the author chooses. The slot name itself does **not** prove longitudinal conceptual identity across definition revisions. Rename/split/merge/semantic-replacement correspondence belongs to workflow-definition lineage, just as it does for Summons and other maintained graph structures.

This gives the surface the useful property we want without overloading names:

> **Producer-internal paths may move without changing consumer wiring; longitudinal identity still requires explicit lineage evidence.**

## Inputs

Every value a Waking sees is delivered by one declared `input` entry (or the one `stdin` declaration) that resolves to one exact immutable value and its causal origin before the Waking is authorized (plan §1). The entry is the consumer-side binding: what to read, and where to put it.

```toml
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },        # a producer's slot
  { from = "review.iteration.number", env = "ROUND" },                     # a json value as an environment variable
  { from = "plan_check.notes", target = "/in/last-check.md", access = "read", optional = true },
  { from = "b.disposition", target = "/in/b-result.json", access = "read" }, # an engine-projected fact
  { evidence-from = "b.file", target = "/in/b-candidate.json", access = "read", optional = true },
]
```

- **Source.** Exactly one of `from` or `evidence-from`. `from` names `<producer>.<slot>`, optionally followed by json field components (`<producer>.<slot>.<field…>`), or one of the reserved sources below. `evidence-from` names a slot's retained failure candidate (see [Evidence inputs](#evidence-inputs)).
- **Disjoint targets.** No two `target`s of one Summon may name the same node of the execution view, or one a node beneath the other (a trailing slash is inert, and nesting is decided on segment boundaries, so `/in/a` and `/in/ab` are disjoint). Validation refuses such a pair as `overlapping_input_targets`, located at the second input and naming both and the node they meet at, whatever the values and whatever admission alternative, `optional`, or `when` guard would select them; two reads of one source fact are refused too, and one repeated exactly is refused as `duplicate_input`. `env` and `stdin` deliveries have no target and overlap nothing.
- **Delivery.** Exactly one of `target` with `access` (a materialized node of the execution view), or `env` (a process environment variable). `env` accepts a json string or enum value (as its UTF-8 text), an integer (canonical decimal), or a boolean (`true`/`false`); objects, arrays, and non-json values are refused, and so is a json slot declared without a `shape`. An `env` name may not collide with another input, a Runtime-authored `env` key, a secret, or an engine-owned name.
- **Required by default.** A non-optional `from` is satisfiable only by a resolved producer that validated the slot, and it is a requirement of every admission alternative of the consumer (below). With no `when`, the consumer runs as soon as its requirements have resolved.
- **`optional = true`** makes an input deliverable only if its source exists. It is never awaited. If no matching fact exists when the consumer is admitted, the input is **absent**: nothing is materialized at `target` and no variable is set for `env`, and the absence is recorded in the `ResolvedInputSet`. Validation requires that which fact an optional input resolves to is decided when the consumer is admitted, never by timing (plan §4.1). `optional = true` is accepted only on a producer's slot, its `disposition`, or retained evidence.
- **Which fact.** An input from producer `P` resolves to the causally latest Activation of `P` in the reader's own causal history, without leaving the reader's round (plan §5.4). "Latest" is causal, never wall-clock: a Summon running in parallel that the reader does not depend on is never found. If that latest `P` did not write the slot, the input is absent; it never falls back to an older `P`. Inside loops this is what makes previous-visit reads work (see [Loops](#loops)).

**Reserved sources.**

| Source | Value |
| --- | --- |
| `invocation.<name>` | an invocation argument ([Invocation arguments](#invocation-arguments)) |
| `project.capture` | the GraphInstance's admission Capture ([Initial project state](#initial-project-state)) |
| `<p>.disposition` | the engine-projected result of producer `p`, not a slot it wrote. For a Summon, `{ disposition, outcomes, detail, schema }`, where `outcomes` is the sorted label set and is null unless resolved; for a group or Gather, `{ outcomes, n, schema }`. `schema` is 1. A non-optional disposition read is satisfied by any settled result, so a consumer reading it runs on every disposition. Its fields (`disposition`, `outcomes`, `detail`, `schema`, or `outcomes`, `n`, `schema`) may be projected; a singular `outcome` field does not exist. |
| `<entry>.state.<name>` | a loop's engine-selected state ([Loops](#loops)) |
| `<entry>.iteration.number`, `<entry>.iteration.max_visits` | the loop's visit ordinal and budget ([Loops](#loops)) |
| `expansion.item` | the mapped item of an expansion member, legal only in a template ([Expansion sites and gathers](#expansion-sites-and-gathers)) |

`state`, `iteration`, and `disposition` are reserved slot names on every slot-declaring producer; `invocation`, `project`, and `expansion` are reserved producer names. A three-component reference whose second component is `state` or `iteration` is a state or iteration reference, and a fourth or later component is a json field projection; validation refuses one whose first component is not a loop entry. `invocation.state.x` stays field `x` of an argument named `state`.

**Standard input.** `stdin = { from = "<producer>.<slot>" }` delivers one immutable file value on the payload's standard input. It is a requirement exactly like a non-optional `from` input, and it is described with the command Summon above.

**Current-occurrence guarded inputs.** An input may carry its own `when`, naming a completed classifier's label:

```toml
[ritual.summon.summary]
command = ["scripts/summarize"]
input = [
  { from = "security.report", target = "/in/security.md", access = "read", when = { producer = "classify", outcome = "auth_changed" } },
  { from = "api_review.report", target = "/in/api.md", access = "read", when = { producer = "classify", outcome = "api_changed" } },
]
```

The classifier is an unconditional requirement. Once it has resolved, a source whose label holds in the reader's own occurrence is required, and the reader waits for it; a source whose label does not hold is pinned **absent**, with the classifier's resolution as the proof. The guarded source is bound to the reader's exact current occurrence: the walk never continues into an earlier visit to replace an excluded or failed source, and a failed or pending classifier proves nothing. So `summary` runs after `classify`, reading exactly the reviews that were selected, from zero to both ([conditional outcomes](conditional-outcomes-and-causal-eligibility.md) §3). A guarded input is required semantic data: `optional = true` and `evidence-from` are refused beside its `when`. Validation refuses a guarded input whose reader, classifier, and source are not in one scope, whose source is not a producer's slot or disposition, whose source is its own Summon (`guarded_self_read`), or whose classifier is a group or Expansion member. A guarded source does not narrow the classifier results its reader is placed on: `report` reading a loop gate's `n` unconditionally and its `done`-only `summary` under `when = { producer = "decide", outcome = "done" }` runs in every visit of the loop, with `summary` absent on the visits `decide` says `again`. This `input.when` spelling is not yet frozen.

## Declared outcomes

A Summon may declare **outcomes**: ritual-authored labels its resolved result carries. Disposition is the engine's singular terminal fact (`resolved`, `execution_failed`, `contract_failed`, `publish_ambiguous`, `publish_conflict`, `cancelled`); outcomes are an unordered **set** of labels, recorded only on a resolved Activation. A Summon with outcomes is a **gate**: it classifies, and consumers query its labels independently.

```toml
[ritual.summon.decide]
# ...
outcomes.revise = { exit = 10 }
outcomes.done   = { exit = 0 }

[ritual.summon.code_review]
# ...
slots.notes = { path = "/out/notes.json", kind = "json", shape = { type = "object", fields = { approve = { type = "boolean" } } } }
outcomes.approve = { value = "notes.approve", eq = true }
outcomes.changes = { value = "notes.approve", eq = false }

[ritual.summon.review]
# ...
outcomes.accept = { exit = 0 }
outcomes.revise = { exit = 10, slots = ["feedback"] }   # `feedback` is required only with `revise`
```

- **Selectors.** Each outcome has exactly one selector. `exit` claims one exit code or a non-empty list of them. `value` names a field of one of the Summon's own json slots, `<slot>.<field…>`, with one comparison: `eq`, `in`, `lt`, `le`, `gt`, or `ge`. One Summon's outcomes use one selector family; mixing exit and value selectors, or defining one label twice, is refused.
- **Every matching label holds.** Outcomes are not pairwise exclusive. A resolved result carries every label whose selector matches, sorted and distinct, and the set may be empty.
- **Settlement.** A normal exit 0 with every unconditionally required slot valid resolves, with every matching label, possibly none. A nonzero exit resolves only when an `exit` selector claims it; otherwise it is `execution_failed`, with no outcome set. A `value` selector requires exit 0, and reads a slot required by every outcome, never one that is conditional on its own outcome. The slots a result must validate are the common slots plus the `slots` of **every** matching label; a missing one makes the whole result `contract_failed`, never a result with one label dropped. A failed classifier never supplies an empty set ([conditional outcomes](conditional-outcomes-and-causal-eligibility.md) §1).
- **Outcome-specific slots.** `slots = [...]` on an outcome names slots required only when that outcome holds. A slot not listed by any outcome is common and always required.
- **Reserved names.** No outcome, on a Summon or a cohort, may be named with a disposition spelling: `resolved`, `execution_failed`, `contract_failed`, `publish_ambiguous`, `publish_conflict`, `abandoned`, `skipped`, `cancelled`. The list is the domain `Disposition` vocabulary; no admission path produces `abandoned` or `skipped`, but their spellings stay reserved.
- An exact-reuse substitution carries the source's outcome set, and its reuse key binds the pinned selector contract, so equal bytes under a different classification are never substituted.

The runtime classifies both selector families through one outcome contract. A value-selected resolution is recorded as an `ActivationResolution` schema 4 with its label set and `outcome_selection = { kind = "value" }`; the witness is the selector source's value, already recorded in the same resolution's slots, so no copy of the compared value is stored. Exact reuse re-derives a value-selected source's label set from that recorded value under the requesting contract, never trusting the recorded set, and a source whose selector value is no longer resident is `source_absent`. Its reuse key spells a value label as `{"comparison": …, "slots": […], "value": "<slot>.<field…>"}`, with the comparison recorded as the normalized definition records it.

## Admission: `when` and `after`

An Alcove takes the same `when` and `after` as a Summon. They are pushed down onto each of its fill's entries, and an `after` naming an Alcove waits for the fill's result producer.

`when` is a predicate over settled facts. It says when a Summon runs, in addition to its required inputs. It is needed only when the trigger is a decision rather than data: with no `when`, a Summon runs once its non-optional inputs have resolved.

```toml
when = { producer = "review", outcome = "changes" }
when = { any = [{ producer = "decide", outcome = "done" }, { exhausted = "review" }] }
when = { any = [
  { producer = "b", disposition = "contract_failed", detail = { code = "slot_missing", slot = "file" } },
  { producer = "b", disposition = "contract_failed", detail = { code = "slot_kind_mismatch", slot = "file" } },
] }
after = ["vigil"]
```

| Atom | Holds over |
| --- | --- |
| `{ producer = "<p>", outcome = "<label>" }` | membership of one label in a resolved producer's outcome set; `<p>` may be a Summon, a group, or a Gather |
| `{ producer = "<p>", disposition = "<d>" }` | a settled disposition |
| `{ producer = "<p>", disposition = "<d>", detail = { … } }` | a disposition and its detail: `code`, plus that code's evidence field (`slot`, `exit_code`, or `signal`) |
| `{ producer = "<p>", disposition = "<d>", attempt = { … } }` | the governing physical attempt: `kind`, `exit_code`, `signal`, `category`, `reason`, `stage`, `step` |
| `{ value = "<p>.<slot>.<field…>", <comparison> }` | a field of a resolved json slot, which the atom makes a requirement; comparisons are `eq`, `in`, `lt`, `le`, `gt`, `ge` |
| `{ exhausted = "<loop entry>" }` | the loop's `Exhaustion` fact ([Loops](#loops)) |
| `{ all = [ … ] }`, `{ any = [ … ] }` | conjunction and disjunction |

- **`after = ["x", …]`** is sugar for `when = { producer = "x", disposition = "resolved" }`, one atom per name, all of which must hold. Beside an authored `when` it is one more conjunct.
- **Alternatives.** Every `when` (and `again`) is normalized to disjunctive normal form; each disjunct is an **alternative** with its own frontier and anchor (plan §5.3). The consumer's non-optional inputs are requirements of every alternative.
- **Exclusive alternatives.** The alternatives of one predicate must be pairwise exclusive in every reachable state (plan §7.1), so a Summon is admitted at most once per scope and its admission never depends on which fact arrived first. An `any` over labels of **one** producer occurrence is a single membership test, not competing alternatives: several matching labels admit the consumer once. An `any` over several independent producers that could both hold is refused; to decide over parallel results, declare a group (below).
- **Cohorts are judged whole.** No predicate names an individual member of a group or an expansion.
- **Satisfiable.** A `when` that no reachable state satisfies, and a non-optional requirement unsatisfiable on every reachable path, are refused (`unsatisfiable_admission`). A Publish Summon any of whose alternatives can be satisfied by an upstream `publish_ambiguous` is refused: an ambiguous Publish is recovered by reconciliation, never by an automatic second Publish (plan §7.3).
- The admission is recorded as an `AdmissionDecision`: the alternative that held, its anchor facts, and the facts each atom was evaluated on. `giwri why activation` renders it from the record.

## The dependency graph is computed, not declared

There is no authored edge list, and no Summon names a successor. The scheduler and validator compute one dependency `P → C` for every fact source `P` that `C` names in `input`, `stdin`, `when`, `after`, `again`, `state.initial`, or `state.previous`; for an expansion site's `collection`, its template, and its Gather; and for a group's `members` (plan §5.1). `giwri graph` prints the result, and the static topology document carries it with each dependency's kind, its condition, and whether it is a loop back-edge dependency.

- **Fan-in** needs nothing authored: a consumer's requirements are an AND-join. Each resolved input binds at its declared target, and the targets of one Summon's inputs must be disjoint: two inputs at one target, or one beneath the other, are refused as `overlapping_input_targets`, whatever their values and whatever alternative or guard would select them. Reconciling divergent values, or asserting that two agree, is an ordinary downstream Summon that reads them at distinct targets.
- **Fan-out** needs nothing authored either: several consumers may read one producer, and each declares its own conditions.
- **Cycles** are legal only through a declared loop. Removing every loop entry's back-edge dependencies must leave an acyclic **skeleton**; any other cycle is refused (`unbounded_cycle`), located at a read that closes it.
- **Ending.** A run ends when nothing more can be admitted. Every settled fact nothing claimed becomes a **leaf**: `success`, `failure`, `blocked` (a resolved fact stranded because a co-requirement of its consumer failed), or `exhausted` (plan §6). `giwri check` reports, without refusing, every declared outcome and failure disposition nothing handles, with the leaf it ends as.

## Loops

A fill may not loop yet: an imported Ritual declares no loop entry. A parent loop may contain an Alcove, and its fill's nodes then run once per visit like any other node in the loop's body.

A loop is declared at its **entry**, by two Summon-level keys and optional state:

```toml
[ritual.summon.review]                 # loop entry
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
again = { producer = "decide", outcome = "revise" }
state.plan = { kind = "tree", initial = "prepare.plan", previous = "fold.plan" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
```

- **`max_visits = { from = "invocation.<argument>" }`** is the loop's budget: an integer invocation argument whose shape lies within `1..=100`, frozen per GraphInstance. It accepts only an invocation source.
- **`again`** is a predicate, spelled like `when`, saying when the loop runs another visit. Visit 1 is admitted like any Summon, by its `when` and its requirements (its **lead-in**). Visit n+1 is admitted when an `again` alternative held on visit n and visit n was not the last the budget allows; it also waits for visit n's `previous` sources. On the final visit, an `again` that holds records an `Exhaustion` fact instead, which a Summon claims with `{ exhausted = "<entry>" }`; one nothing claims ends as an `exhausted` leaf.
- **Gated loops.** Every atom of `again` must name a gate outcome, a cohort outcome, or a nested loop's `Exhaustion` at the loop's own level, so a loop continues or ends exactly once per visit. A Summon outside the loop that anchors on a fact of a member, and could reach a continuation, must anchor on a gate outcome that excludes `again`, or on the exhaustion (plan §7.2).
- **Members** are computed, never declared: the entry and every Summon on a dependency path from it to what its `again` and `previous` read. Summons that only consume the loop's result are outside it; a Summon that reads a member but feeds nothing back is a **side branch**, run once per visit. `giwri graph` shows each loop's members and roles.
- **`state.<name> = { kind, shape, initial, previous }`** is declared memory, an engine-selected **input slot** of the entry, read as `<entry>.state.<name>`; the entry does not write it. Visit 1 selects `initial`: an invocation argument, `project.capture`, or a resolved slot of a non-member ancestor of the entry. Visit n+1 selects `previous`: an output slot of a member, from visit n. `kind` is a slot kind. A `json` state may declare a `shape`, its effective shape, which `initial` and `previous` must each refine; without one it cannot be delivered by `env`, and `shape` on another kind is refused. `previous` must be admitted under every `again` alternative, and must resolve, or visit n+1 is never admitted. State is also what carries a value across an inner loop's restarts.
- **`<entry>.iteration.number`** and **`<entry>.iteration.max_visits`** are engine-produced json integers: the visit ordinal (`1..=` the budget argument's declared maximum) and the budget.
- **Previous-visit reads** need nothing declared. A member's optional input from a member that runs later in the loop (or from itself) resolves to the most recent earlier visit's fact, and is absent on visit 1; it must be `optional = true` (plan §4.4). A value needed on every visit, including visit 1, is a `state` with an `initial`.
- **Continuation-only members.** A member whose results only the next visit reads, such as a `fold` that feeds `previous`, is admitted only when the loop will go round again: never on an exhausted or exiting visit.
- **Nesting.** Loops form a proper forest: any two are disjoint or one is inside the other, a Summon heads at most one loop, and two sibling loops must be ordered (parallel sibling loops are refused). An inner loop restarts at visit 1, with a fresh budget, in every visit of its parent; its visits are named by their path, such as `prep#2/plan#1`. Its inputs never reach an earlier visit of an enclosing loop: a value that must cross an outer round is an outer `state`.
- **Exact reuse in a loop.** A member whose outcome feeds its own loop's `again` may declare `reuse = "exact"` only if some input varies by visit: an `iteration` value, a `state`, or a previous-visit input from a producer admitted under every `again` alternative. Otherwise identical visits would replay one outcome until exhaustion.
- **Ceilings.** A Summon's worst-case Activation count multiplies the declared maxima of every enclosing budget; the GraphInstance total and the nesting depth have the limits below.

A stateless loop needs no `state`. This one runs a fetch again as a new visit, whose Activation resolves its inputs again and can read the visit's number. To run a failed command again on the same inputs, declare the Summon's `retry` instead.

```toml
[ritual.summon.fetch]
command = ["scripts/fetch"]
max_visits = { from = "invocation.attempts" }
again = { producer = "fetch", outcome = "retry" }
input = [{ from = "fetch.iteration.number", env = "ATTEMPT" }]
binding = [{ kind = "create", path = "/out/" }]
slots.data = { path = "/out/data", kind = "file" }
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 75 }

[ritual.summon.give-up]
command = ["scripts/report-failure"]
when = { exhausted = "fetch" }
```

## Concurrency groups and cohort outcomes

A **group** is a declared cohort gate over parallel members. Consumers see only the group's outcome set, never an individual member's.

```toml
[ritual.group.test_shards]
members = ["unit_tests", "integration_tests", "e2e_tests"]
fail-fast = { stop-on = ["fail", { disposition = ["execution_failed", "contract_failed"] }] }
outcomes.pass = { all = "pass" }
outcomes.fail = "stopped"

[ritual.group.code_reviews]
members = ["review_api", "review_core"]
outcomes.approved = { all = "approve" }
outcomes.changes = { fewer-than = "100%", of = "approve" }   # a crashed review counts as not approving
```

- **`members`** names Summons (or one expansion site, which then requires `fail-fast`). Static members must share one admission, identical alternatives over identical anchors, and none may depend on another, so they are admitted together and their number n is fixed. Membership is declared on the group: members do not know they are grouped. Groups share the producer namespace with Summons, expansion sites, and Gathers. Validation refuses a member in two groups, a member that enters a loop, and members in different scopes.
- **A failed member counts only where an outcome names it.** `{ at-least = 1, of = "changes" }` does not hold when a reviewer crashes, so its complement does, and a review nobody finished reads as approved. Count failures with the objections: `changes = { at-least = 1, of = ["changes", { disposition = ["execution_failed", "contract_failed"] }] }` and `approved = { fewer-than = 1, of = … }` over the same list, as `examples/feature-loop` does; or give them an outcome of their own, like `broken` below. `giwri check` does not catch this: where the outcomes cover every count, it takes leaving a result out as meant, and reports one (`cohort_uncounted_result`) only beside a coverage gap.
- **`fail-fast = { stop-on = <criterion>, tolerate = <N or "P%"> }`** is opt-in; the default runs every member to completion. The group stops when more than `tolerate` (default 0) members match `stop-on`; members not yet started are then cancelled without a Waking, and running members are stopped. A cancelled member's disposition is `cancelled`. A stop may abandon a running member partway, so a member must be safe to abandon: a Publish, or a command whose effective `ambiguous_retry` is `unsafe`, cannot be in a fail-fast group. A command whose Runtime grants network is `unsafe` by default, and joins only by declaring `ambiguous_retry = "safe"`.
- **The group result** is recorded once every member has its final record. Consumers read it like a Summon's: `when = { producer = "test_shards", outcome = "pass" }`, or `test_shards.disposition`.
- **Reading member artifacts.** Which members were cancelled depends on timing, so member slots may be read only as optional inputs, except under an `{ all = "<label>" }` outcome, which implies every member resolved with that label. `giwri check` lists every timing-dependent read.

**Cohort outcomes** (groups and Gathers share them):

```toml
outcomes.accept = { at-least = "75%", of = "yes" }
outcomes.reject = { fewer-than = "75%", of = "yes" }
outcomes.broken = { any = { disposition = ["execution_failed", "contract_failed"] } }
outcomes.none = "vacuous"
```

| Form | Holds when (n is the frozen membership; count is the members matching the criterion) |
| --- | --- |
| `{ at-least = N, of = … }` | count ≥ N (N ≥ 1) |
| `{ at-least = "P%", of = … }` | n > 0 and count ≥ P·n/100 |
| `{ fewer-than = N, of = … }` | count < N (N ≥ 1) |
| `{ fewer-than = "P%", of = … }` | n = 0 or count < P·n/100 |
| `{ all = … }` | sugar for `at-least = "100%"`: false at n = 0 |
| `{ any = … }` | sugar for `at-least = 1` |
| `"vacuous"` | n = 0 |
| `"stopped"` | the group's fail-fast stop fired (groups only) |

- **Criteria.** `of`, `all`, `any`, and `stop-on` take a criterion: one atom, or a list mixing both kinds. A bare name is an authored label and matches a resolved member whose label set contains it. `{ disposition = "x" }` or `{ disposition = ["x", "y"] }` matches a member whose one disposition is named; `{ disposition = "resolved" }` counts every resolved member regardless of labels. A member counts at most once per criterion. The full frozen membership, including cancelled members, is the denominator, and comparisons are exact rationals.
- **Set-valued result.** A cohort resolves with the **set** of every declared outcome that holds; outcomes may overlap. After a fail-fast stop the set is `{stopped}`, or empty when `"stopped"` is not declared, and count forms are not evaluated. When no outcome holds the cohort still resolves, with an empty set, and consumers of its labels are proven excluded. The result body `{ outcomes, n }` depends on no completion order.
- **Refused:** a bare disposition spelling in a criterion (with a hint to write `{ disposition = … }`), an unknown name inside `{ disposition = … }`, `{ disposition = "cancelled" }` in a count criterion or `stop-on`, a bare label no member can produce, the trivial thresholds `at-least` or `fewer-than` `0` or `"0%"` (a plain dependency says the same), and the retired spelling `"empty"` (with a hint naming `"vacuous"`; no alias).
- **Reported, not refused:** coverage gaps (member-result distributions under which no outcome holds) and, when a gap exists, member results named by no outcome or `stop-on`.
- **No members.** At n = 0 `all` and `any` are false and `fewer-than` is true, so a loop whose `again` reads `{ fewer-than = "100%", of = "approve" }` keeps asking for changes nobody requested. Over an Expansion, whose collection may be empty, decide what no members means: count what objects (`approved = { fewer-than = 1, of = … }` and `changes = { at-least = 1, of = … }` with one criterion, so no members approve), or name the case with `"vacuous"`.
- `at-least` and `fewer-than` with the same threshold and criterion are exact complements at every n. Anything richer than a monotone count, such as weighted votes or a single member's veto, belongs in a gate Summon over a Gather.

## Evidence inputs

An `input` entry may bind **retained failure evidence** instead of a resolved output:

```toml
[ritual.summon.diagnose]
command = ["scripts/diagnose.sh"]
when = { producer = "implement", disposition = "contract_failed" }
input = [
  { evidence-from = "implement.workspace", target = "/workspace/", access = "read" },
]
```

The two source classes are satisfiable by different producer dispositions:

| input source | satisfied when the producer settled |
| --- | --- |
| `from` | `resolved` (and, for `<p>.disposition`, any settled result) |
| `evidence-from` | `execution_failed` or `contract_failed`, with a valid retained candidate for the slot |

- `from` resolves the named slot against the producer's recorded `ActivationResolution`. Successful semantic dataflow always goes through that resolution, including when exact substitution produced it without a Waking.
- `evidence-from` resolves the same definition-local slot name against the **retained candidate slot evidence of the failed Activation** the consumer's admission names: the producer settlement its alternative was anchored on (plan §8). It requests an output candidate observed from that specific failed attempt rather than searching historical evidence by recency.
- `evidence-from` is never satisfiable on `resolved`, even when that resolution happened to come from a physical Waking. A resolved producer already has an authoritative `ActivationResolution`, and letting successful consumers reach back into the incidental Waking would make satisfiability depend on whether execution or exact substitution happened to satisfy the Activation. An admission alternative under which the producer resolved therefore cannot satisfy a non-optional evidence input, and validation refuses it as unsatisfiable.
- `abandoned` is not an evidence-producing disposition.
- Evidence availability after a failure is still factual and persistence-dependent. If the failed Waking did not produce a valid candidate for that slot, or persistence did not retain it, a non-optional evidence input cannot resolve, and an `optional = true` one is absent. A contract failure caused by a missing `report` slot therefore cannot supply `report` as evidence, while another successfully observed `workspace` slot from the same failed Waking may be available. A `slot_kind_mismatch` candidate is not retained either: what the Waking wrote is not of the declared kind, so there is nothing of that kind to deliver.
- Once resolved, ordinary and evidence inputs are identical to the consumer and to the reuse envelope — an exact immutable semantic value bound at a target — but the durable resolved-input record preserves which source class supplied it. Evidence is delivered only at a `target`: the runtime refuses evidence delivered by `env` or read from a collection slot today, and `stdin` refuses `evidence-from` by name.

`project.capture` and Gather outputs are not Summon-terminal-disposition sources: the former is instance-initial immutable state and the latter becomes available when the Gather projection is recorded.

This preserves the frozen rule that retained evidence becomes visible to fresh execution only through an explicit evidence input, and never as ambient CAS context.

## Initial project state

The GraphInstance's pinned Captured project state is addressable as the reserved producer reference `project.capture`:

```toml
input = [
  { from = "project.capture", target = "/workspace/", access = "read" },
]
```

`project` is reserved and cannot name a Summon. The engine establishes `project.capture` by performing the project Capture exactly once during **GraphInstance admission, before any selected entry Activation becomes eligible**. It is never a lazy first-reference Capture and never a hidden Summon terminal-disposition source. If the admission Capture cannot be completed and recorded, graph execution does not begin. A Summon with no inputs receives an empty view plus its own bindings.

A slot value never silently carries undeclared project context. "The whole current project plus this node's outputs" therefore requires **explicit composition**: a downstream Activation may bind `project.capture` together with producer slot values into one declared execution view and may explicitly expose that composed view as a new tree slot; alternatively, Merge Publish composes its preserved operands according to its settled semantics. Merely assembling inputs for an Activation does not by itself create a new semantic project-state value. Project-state ancestry belongs to Capture states and explicitly recorded composed descendants, not to arbitrary Activation views.

An explicit Capture Summon is different: it deliberately observes mutable project state later at its own causal position, under a refinement of the project Capture grant, and exposes that fresh observation through its declared file/tree slot.

## Expansion sites and gathers

```toml
[ritual.expansion.scenario-runs]
template   = "run-scenario"                 # an already-declared Summon
collection = "list-scenarios.scenarios"     # a preserved finite collection slot
key        = "scenario_id"                  # the item field that gives each member its stable identity

[ritual.summon.run-scenario]                # the template: its `expansion.item` input marks it as one
command = ["scripts/run-scenario.sh", "/scenario.json"]
input = [
  { from = "expansion.item", target = "/scenario.json", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]      # the directory that will hold the result
slots.result = { path = "/out/result.json", kind = "file" }

[ritual.gather.scenario-results]
expansion   = "scenario-runs"
member-slot = "result"                      # member output selected by this projection
```

**Status.** Expansion sites and Gathers are parsed and completely validated, including their admission, scopes, cohort outcomes, and work ceiling (one Expansion counts as 1,000 members). `giwri invoke` and `giwri resume` run them; [mapped expansion runtime semantics](mapped-expansion-runtime-semantics.md) says what is recorded, how a site fails, and what a Gather's consumer reads.

- **Templates.** The site names its template. The template declares the item as an ordinary input, `{ from = "expansion.item", target = …, access = … }`, which marks it as a template in its own syntax. Validation refuses a template without exactly one `expansion.item` input, and a non-template with one. A template is used by exactly one Expansion today, declares no admission of its own (`when`, `after`), and may not be a declared entry.
- **Whole values only.** `expansion.item` and `<expansion>.disposition`, `<gather>.disposition` are delivered whole or, for a disposition, one top-level field at a time. A field path on `expansion.item` and a path beneath a disposition field are refused: neither has a declared shape to check one against.
- **A site can fail.** An oversized collection, or an element without a usable or unique `key`, settles the site `contract_failed`; a consumer handles it with `{ producer = "<expansion>", disposition = "contract_failed" }`, and `giwri check` reports it when nothing does.
- **Admission.** Templates are admitted only by their site. The site is an ordinary consumer: its `collection` slot is a requirement, so it is admitted when that slot has resolved, and each member is admitted with it, anchored on the site's anchor plus its `key`. A template's other inputs must each come from an ancestor of the site in the acyclic skeleton (or from a producer that cannot be admitted in that visit); they resolve through the site's history and never give the template an admission of its own.
- **Members are unordered siblings.** A requirement on a template's slot from outside its expansion is refused, because there is no "latest" among concurrent members. Gathers and groups are the only consumers of a population.
- A Gather names the **Expansion population it projects**, not the reusable template Summon, so each Gather's `expansion` reference identifies exactly which authoritative membership it observes.
- **Gather is a projection declaration.** It closes when the named Expansion's authoritative population is terminal and turns the author-selected member facts/outputs into ordinary immutable Gather slot values. `member-slot` is the minimal projection selector: it names one declared template output to include per member, and consumers read the result as `<gather>.population`. A Gather has that one output and declares no slots. Richer projections remain deferred.
- **A population is not a `collection`.** A `collection` slot is one JSON array, delivered as a JSON file, and an Expansion can map it. A population is its own engine-produced value, delivered as the directory [mapped expansion runtime semantics](mapped-expansion-runtime-semantics.md) fixes, and only an input `target` can hold it.
- **`gather_slots_declared`.** Until 2026-12-30 every Gather had to spell its output out as `slots.population = { kind = "collection" }`. A document that still has the line is refused by every command that reads one, with the instruction to delete it. Text a run or a Ritual revision already recorded still reads, and means the same definition: the normalized record carries the line's content as a constant. Any other `slots` content was never accepted and is `undefined_gather_slots`.
- **Gather outcomes.** A Gather may declare cohort count outcomes ([above](#concurrency-groups-and-cohort-outcomes)); it is then a cohort gate whose outcome set is evaluated once every member has settled, and consumers read it with `{ producer = "<gather>", outcome = "<label>" }`. A Gather whose expansion is a member of a fail-fast group may not declare outcomes. Anything richer than a monotone count — top-k selection, weighting, a veto — is ordinary Summon logic over the projected population.
- Facts not projected by Gather remain provenance/history rather than ambient semantic context.
- Summons, groups, expansion sites, and gathers share **one producer namespace**. Gather slots are consumed through ordinary consumer `input`, e.g. `from = "scenario-results.population"`; a Gather does not bind itself to a particular consumer. `scenario-results.population` is produced by the engine, so no path or stream says where it comes from.
- **Inside loops** an expansion re-expands on every visit, and expansion, member, and Gather identities are scoped to the visit path.

Boundary Capture/Publish Summons **may not serve as expansion templates**. [`boundary-summon-expansion-template-decision.md`](boundary-summon-expansion-template-decision.md) records the prohibition, and validation enforces it at `ritual.expansion.<name>.template`. The frozen GatherPopulation schema-1 record encoding is unchanged by this surface; the plan's schema 2 population, which records member outcome labels and `cancelled`, belongs to the Expansion/Gather runtime.

> **Expansion defines who exists. Gather declares which facts about that population become data. Summons and cohort outcomes decide what those facts mean.**

## Pattern: threaded workspace slots

A workspace that accumulates changes across nodes is threaded by convention, not by a channel primitive: each **writer** binds the incoming tree, modifies its writable scopes inside it, and re-exposes a named semantic tree slot; non-writers simply never declare that name.

```toml
[ritual.summon.implement]                 # writer: re-exposes source
input = [
  { from = "project.capture", target = "/src/", access = "read" },
]
binding = [
  { kind = "create", path = "/src/app/ui/" },
]
slots.source = { path = "/src/", kind = "tree" }

[ritual.summon.tests]                     # non-writer: not in the thread
input = [
  { from = "implement.source", target = "/src/", access = "read" },
]
binding = [
  { kind = "create", path = "/out/" },
]
slots.report = { path = "/out/report.json", kind = "file" }

[ritual.summon.review]                    # takes the thread from the LAST WRITER
input = [
  { from = "implement.source", target = "/src/", access = "read" },
  { from = "tests.report",     target = "/inputs/report.json", access = "read" },
]
```

- Thread references are always **qualified by the last writer** (`implement.source`), never a bare Ritual-global name. A bare channel would mean "most recent writer," which is ambiguous under parallel branches and is exactly the banned latest-result resolution. Two parallel writers of one thread force an explicit choice: bind both at distinct targets, or reconcile in an explicit downstream Summon.
- A writer that binds and re-exposes the whole tree carries that whole semantic tree value in its reuse envelope. V1 accepts this as an **authorship choice**: bind the whole tree and re-expose the thread (simple wiring, broader invalidation), or stay narrow and let consumers compose base-plus-deltas themselves (minimal envelopes, consumers enumerate the deltas and new writers mean touching consumers). Both are correct; the trade is envelope breadth against wiring effort.
- When the writer genuinely needs unconstrained workspace authority, it may bind the incoming tree and declare `edit` at that same root. That is the direct whole-tree form of this pattern and is intentionally valid; narrower edit declarations are useful when the author knows the mutation boundary, but they are not required for agentic work whose touched files are discovered during execution.
- A **composed slot** — a future derived-output adapter that deterministically composes an input base plus the Summon's writable overlays, with substitution recomposing cached overlays onto the current base — would give narrow envelopes and one-hop threading together. It remains reserved below rather than part of V1.

## Acknowledging `giwri check` reports

Every accepted Ritual carries reports — at least one, since some Summon's
`execution_failed` is always unhandled — and whether one matters is
particular to the Ritual. Its author accepts the ones that do not in
`[ritual.acknowledge.<node>]`, keyed by the report's code and naming the
subject the report names:

```toml
[ritual.acknowledge]
greet = { unhandled_failure = ["contract_failed", "execution_failed"] }
prep = { unhandled_exhaustion = true }
escalate = { timing_dependent_input = ["unit_tests.report"] }
```

- `<node>` is the producer name of a Summon, group, Gather or expansion
  site; for `unhandled_exhaustion` it is the loop's entry.
- `unhandled_failure` lists dispositions, `unhandled_outcome` outcome labels,
  `cohort_uncounted_result` member results as the report spells them
  (`approve+changes`), and `timing_dependent_input` the references the
  Summon's timing-dependent inputs read (two deliveries of one reference
  are one dependence). Each list is non-empty and distinct.
- `unhandled_exhaustion`, `cohort_coverage_gap`, `cohort_coverage_unexamined`,
  `continuation_only_on_final_visit`, `side_branch_per_visit` and
  `unstated_ambiguous_retry` occur at most once per node and take `true`.
- An acknowledgement that names no report of that node is **refused**
  (`stale_acknowledgement`) by every command that validates the Ritual, so
  adding a handler, or editing away what was acknowledged, cannot leave an
  acknowledgement silently claiming something. A malformed one is refused by
  the grammar (`invalid_acknowledgement`, or the ordinary unknown-key and
  type errors).
- The table is a statement about the whole Ritual, so it lives beside the
  constructs rather than in them: a Summon still names none of its
  consumers. It changes no admission, plan, exact-reuse key or record; the
  only identity it changes is the one any text changes, the
  `DefinitionText` digest.

## Static validation limits

`giwri validate` refuses what it cannot analyze, rather than accepting it:

| Limit | Value |
|---|---|
| Abstract states in one loop | 100,000 |
| Transitions between them | 1,000,000 |
| Combinations of results at once, checking one node of the root | 100,000 |
| Moves from one combination to the next, for the whole root | 1,000,000 |
| Result classes of one producer | 4,096 |
| Alternatives of one predicate, after `any` is expanded | 256 |
| Loop nesting | 8 |
| Summon Activations one GraphInstance may admit | 100,000 |
| Members one Expansion counts for in that ceiling | 1,000 |

A loop's visits are analyzed as one state space, so what runs side by side in a
loop multiplies. The root is not: each of its nodes is checked against the
nodes before it, and a node that has nothing to do with it costs it nothing.
Hundreds of parallel Summons, and a group or a report over all of them, are
therefore fine in the root. What still counts there is how many different
results one node's admission has to keep apart at the same time.

It also refuses these forms, which the surface otherwise describes: a value
test whose source is not a JSON slot; `optional = true` on a source that is not
a producer's slot, disposition, or retained evidence; a template used by more
than one Expansion, or one that declares its own admission; a group member that
belongs to two groups, enters a loop, or lives in another scope than the other
members; a guarded input whose reader, classifier, and source are not in one
scope; a guarded input whose source is not a producer's slot or disposition;
and a guarded input whose classifier is a member of a group or Expansion
(`predicate_names_cohort_member`, as for any predicate).

A guarded input may not read its own Summon's slot or disposition: the guard
selects a value of the reader's current occurrence, which its own Activation
has not produced, and `optional = true` is refused beside `when`, so the
earlier-visit read an unguarded self-read is told to declare is not available
either. Validation refuses it as `guarded_self_read`, not as the
`non_optional_back_edge_input` an unguarded self-read gets.

## Worked example

The worked example is one complete 0.6.0 Ritual exercising most of the surface. No Summon in it names a successor; every dependency below is declared by the consumer.

- `fetch-sources` is the one entry: it reads only `project.capture`, so it waits for nothing. `build`, `unit-tests`, `lint`, and `list-scenarios` run as soon as the slots they read have resolved, so `unit-tests` and `lint` run in parallel.
- `diagnose` runs only when `unit-tests` settled `contract_failed`, and reads the failed attempt's retained `workspace` candidate through `evidence-from`.
- `audit-log` reads `unit-tests.disposition`, a fact every settled result supplies, so it runs on any disposition of `unit-tests`: resolved, failed, or conflicted.
- `list-scenarios` emits a collection; the `scenario-runs` Expansion maps `run-scenario` over it, the template receiving each item through its `expansion.item` input, and the `scenario-results` Gather projects each member's `result` into one population that `report` reads with the two test reports.
- A later explicit Capture (`observe-external`, `after = ["report"]`) re-observes mutable project state after the report is built, a Vigil reads the report on standard input beside that fresh observation, and only after the Vigil resolves does a safe Publish apply the report to the project's mutable `published/` destination. The Publish declares no slots, so nothing downstream reads the published files back as a graph value.

`giwri validate` and `giwri graph` accept it, and `giwri check` reports the failures nothing handles, and that `fetch-sources` and `audit-log` reach the network without stating `ambiguous_retry`. The shipped `examples/feature-loop` runs the same Expansion and Gather shape, and `examples/boundary-summons` the same boundary shape.

```toml
giwri_schema = "0.6.0"

[ritual]
name = "ci-pipeline"
entries = ["fetch-sources"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.runtime.networked]
capabilities = ["network"]

[ritual.summon.fetch-sources]
command = ["scripts/fetch-sources.sh"]
runtime = "networked"
timeout = "5m"
binding = [
  { kind = "read",   path = "/config/sources.lock" },
  { kind = "create", path = "/workspace/" },
]
input = [
  { from = "project.capture", target = "/config/", access = "read" },
]
slots.sources = { path = "/workspace/", kind = "tree" }

[ritual.summon.build]
command = ["make", "build"]
reuse   = "exact"
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "edit",    path = "/workspace/generated/" },
  { kind = "create",  path = "/dist/" },
  { kind = "scratch", path = "/scratch/" },
]
slots.artifacts = { path = "/dist/", kind = "tree" }

[ritual.summon.unit-tests]
command = ["make", "test"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "create", path = "/results/" },
  { kind = "create", path = "/test-workspace/" },
]
slots.test-report = { path = "/results/report.json", kind = "file" }
slots.workspace   = { path = "/test-workspace/", kind = "tree" }

[ritual.summon.lint]
command = ["make", "lint"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "create", path = "/results/" },
]
slots.lint-report = { path = "/results/lint.json", kind = "file" }

[ritual.summon.diagnose]
command = ["scripts/diagnose.sh"]
when = { producer = "unit-tests", disposition = "contract_failed" }
input = [
  { evidence-from = "unit-tests.workspace", target = "/evidence/workspace/", access = "read" },
]
binding = [
  { kind = "create", path = "/out/" },
]
slots.diagnosis = { path = "/out/diagnosis.json", kind = "file" }

[ritual.summon.audit-log]
command = ["scripts/send-audit.sh"]
runtime = "networked"
diagnostic_capture = "discard"
input = [
  { from = "unit-tests.disposition", target = "/inputs/unit-tests.json", access = "read" },
]

[ritual.summon.list-scenarios]
command = ["scripts/list-scenarios.sh"]
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
slots.scenarios = { stream = "stdout", limit = "8MiB", kind = "collection" }

[ritual.summon.run-scenario]
command = ["scripts/run-scenario.sh", "/scenario.json"]
input = [
  { from = "expansion.item", target = "/scenario.json", access = "read" },
]
binding = [
  { kind = "create", path = "/out/" },
]
slots.result = { path = "/out/result.json", kind = "file" }

[ritual.expansion.scenario-runs]
template   = "run-scenario"
collection = "list-scenarios.scenarios"
key        = "scenario_id"

[ritual.gather.scenario-results]
expansion   = "scenario-runs"
member-slot = "result"

[ritual.summon.report]
command = ["scripts/report.sh"]
input = [
  { from = "unit-tests.test-report",      target = "/inputs/tests.json", access = "read" },
  { from = "lint.lint-report",            target = "/inputs/lint.json",  access = "read" },
  { from = "scenario-results.population", target = "/inputs/scenarios/", access = "read" },
]
binding = [
  { kind = "create", path = "/out/" },
]
slots.report = { path = "/out/report.html", kind = "file" }

[ritual.summon.observe-external]
capture = { source = "external-results/", exclude = ["external-results/scratch"] }
slots.observations = { kind = "tree" }
after = ["report"]

[ritual.summon.vigil]
command = ["scripts/verify-report.sh"]
stdin = { from = "report.report" }
input = [
  { from = "observe-external.observations", target = "/inputs/external/", access = "read" },
]

[ritual.summon.publish-report]
publish = { from = "report.report", destination = "published/report.html" }
after = ["vigil"]

[fault_overlay]
root_seed  = "b7f2a6e1c9d84f3aa210e5c7b8914d02"
derivation = "giwri-fault-prng-v1"

[[fault_overlay.rule]]
target      = "unit-tests"
family      = "process-kill"
probability = 0.05

[metadata]
study     = "ci-pipeline-reliability"
condition = "baseline"
tags      = ["ci", "demo"]
```

## Alcoves and imported Rituals

A parent Ritual may leave a part of its graph to another Ritual. It declares an **Alcove**, a typed empty place known by its contract alone, and the project's `giwri.toml` names which bound Ritual **fills** it. Composition flattens the parent and its fills into one graph; there is still exactly one graph per run.

```toml
# The parent
[ritual.alcove.build]
when             = { producer = "plan_check", outcome = "ready" }  # optional, as on a Summon
after            = ["implement"]                                   # optional, as on a Summon
input.source     = { kind = "tree", from = "implement.work" }      # tree only in this slice
output.artifacts = { kind = "tree" }                               # file | tree | json (+ shape)
output.log       = { kind = "file" }
outcomes         = ["pass", "fail"]

# The imported Ritual that fills it
[ritual.contract]
input.source     = { kind = "tree", standalone = "project.capture" }
output.artifacts = { kind = "tree", from = "compile.dist" }
output.log       = { kind = "file", from = "compile.log" }
outcomes         = ["pass", "fail"]
result           = "compile"
```

- **The contract.** An Alcove and its fill's `[ritual.contract]` declare the same inputs, outputs and outcome labels, matched exactly; a mismatch names the first differing member. Inputs are trees in this slice. Outputs are `file`, `tree` or `json`, with an optional `shape`. A document declares Alcoves or a contract, never both.
- **`contract.<input>`** is read by a fill only as a required Summon input's `from`. Any other use — optional, in a `when`, as a producer, or with fields — is refused, as is a fill reading `invocation.*` or `project.capture` directly (`read_beyond_contract`): a fill reads only what its contract supplies.
- **`standalone`** names what each input reads when the fill runs on its own. A fill is an ordinary Ritual: `giwri invoke build.ritual.toml` runs it with every `contract.<input>` read replaced by its `standalone` source, which in this slice is `project.capture`.
- **`result`** names the fill's Summon, group or Gather whose outcome labels are the contract's, and whose outcome, disposition and settlement are the Alcove's. Each contract output's `from` names the fill slot it is.
- **What a parent may name.** `<alcove>.<output>` names the slot the contract maps it to. `{ producer = "<alcove>", … }`, `<alcove>.disposition` and `after = ["<alcove>"]` name the result producer. An Alcove has no loop state, iteration or exhaustion, and the parent may not name a fill's internal nodes (`invalid_alcove_reference`).
- **Names.** In a document that declares Alcoves or a contract, no construct, Runtime or Alcove name may contain `/`, and Alcove and contract members may not be named `state`, `iteration` or `disposition`. In a fill, `contract` is a claimed producer name. Composed, each fill construct and Runtime is named `<alcove>/<name>`.
- **Runtimes.** Each fill's `default-runtime` and diagnostic capture apply to its own command Summons only; composition makes them explicit on each, so the parent's defaults never reach a fill.
- **Acknowledgements.** A fill's own acknowledgements of its result producer's unhandled outcomes and failures are dropped when composed, since the parent decides those; its others are kept, namespaced. A parent's entry keyed by an Alcove is checked against the contract — its outcome labels and dispositions — and holds whichever Ritual fills it. A parent's `timing_dependent_input` naming `<alcove>.<output>` must name an output it reads optionally. Reports that only composition creates at a fill's nodes may leave a composed graph not strict-clean ([`DEFERRED.md`](../DEFERRED.md)).
- **Capture Summons in fills** have no outcome to wait on before the fill's entries; the Alcove's `when` or `after` anchors them.
- **Identity.** A parent's normalized definition covers its Alcoves, and a fill's covers its contract. A composed run pins the parent text, each fill text and the **flattened-definition identity**: the normalized-definition digest of the flattened Ritual (see [`execution-identity-and-environment.md`](execution-identity-and-environment.md)).
- **Recording.** `giwri ritual record` validates a fill on its own, and a parent under its bound fills; where nothing fills it, a parent passes only its parent-local checks, with each Alcove standing in for its contract ([`definition-revision-store.md`](definition-revision-store.md)).
- **First-slice limits.** No fill arguments, fault overlay or run metadata; no `file`, `json` or `collection` contract inputs; no loops inside a fill; no fill of a fill. The JSON topology and overlay documents of a composed definition are refused until they can name the composition; their text views render.

These tables are additive and optional: a document that declares neither has exactly the identities it had, which is why they carry no `giwri_schema` bump. The full design is [`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md).

## Deliberately open

- typed Waking-effect interfaces beyond the current Runtime capability vocabulary (for example selected devices, sockets, service/process channels, and hardware adapters);
- **Runtime provider sources beyond `oci` and `nix`** — `source` landed at `0.2.3` (Milestone 2.2 O1) as a tagged table so a later provider's own tag could join it without a second surface, and `nix` did exactly that at `0.2.4` (Milestone 2.3 N1); a `source` key naming any third provider remains an unknown key on this closed surface, and a table naming both admitted tags at once is refused rather than arbitrated by authored order;
- per-Summon narrowing or extension of a selected Runtime's authority, which is deliberately excluded rather than deferred;
- the full runtime/capability/resource vocabulary beyond the closed V1 `{ network }` capability set, the settled `timeout` grammar, and the per-Summon `scratch` and `shared_memory` byte ceilings (no Ritual- or Runtime-level default for either, and no authored entry bound) — compound durations, sub-second precision, and units beyond `s` / `m` / `h` are all additive and none is offered;
- the frozen spelling of current-occurrence guarded inputs (`input.when` today) and of the classifier selector grammar, pending real-binary conformance ([conditional outcomes](conditional-outcomes-and-causal-eligibility.md) §6);
- a literal (non-argument) loop budget (plan §12 Q5);
- the fault-family vocabulary and Milestone-7 fault execution semantics beyond the closed `fault_overlay` 0.0.1 authored shape;
- the default-Ritual pointer in `giwri.toml` — the tracked-Ritual registry itself is settled as `[ritual.<alias>]` above;
- nested expansion, a template shared by several sites, and richer Gather projection authoring syntax beyond the single `member-slot` projection, including multiple projected member slots, selected disposition/count facts, and selected retained evidence;
- JSONL acceptance as a producer convenience for collection slots;
- the composed-slot primitive (a derived output adapter that composes base-plus-overlay state with recomposing substitution) for narrow-envelope workspace threading;
- consumer-side input narrowing (`from` plus a subpath, with the envelope reduced to the subtree digest) — the read-side twin of the composed slot;
- boundary-Summon expansion-template eligibility, which must be settled together with the independent GatherPopulation encoding consequence rather than implicitly;
- composition beyond the first slice: Waking ceilings across an Alcove, fill arguments, `file`/`json` contract inputs, variance between an Alcove and its fill, and a `with` on contract outputs.

Everything open is additive at the semantic level. Because the authored surface is closed, exposing a new authored field still requires an appropriate `giwri_schema` version change rather than silent parser acceptance. Nothing above may be resolved implicitly by implementation.

## Explicitly rejected

**Glob patterns in Capture entries are a non-goal.** The boundary is the binding path-scope algebra — a named node and everything beneath it — and nothing else. A glob language would make the boundary a matching question rather than a containment one, and every refinement rule, every warning, and the recorded evidence a replay re-derives its boundary from all rest on containment being decidable by comparing two authored spellings.

**There is no admission-time `.gitignore`, and no ignore file of GIWRI's own.** `giwri.toml` alone answers what participates. `giwri init --grant-existing` reads the root's top level *once*, when the project is established, to write a mapping the author can see and edit. When the root's `.gitignore` lists a granted top-level name as a plain entry, that mapping comments on it so the author reviews it first; the comment annotates the grant and never changes it. Nothing consults a `.gitignore` at Capture time, then or ever, because a boundary that depended on a file GIWRI does not own would be a boundary no recorded observation could replay.

**There are no versioned parsers.** A build accepts exactly one `giwri_schema`, by equality. A document declaring any other version is the ordinary `unsupported_schema_version` refusal located at the key, not a document a compatibility path reads; before `1.0.0` a document is edited by hand, by owner decision.

**Streaming pipe/channel dataflow between Summons is a non-goal, not a deferred feature.** Named streaming pipes would require OS-specific integration, make provenance instrumentation of in-flight data intractable, and destroy crash recovery — a partially consumed stream cannot resume from recorded facts, so any crash discards the run. The intended agentic workloads exchange recorded values, not streams, and a genuine streaming stage always has an escape hatch: run the entire pipe inside a single Summon command, where it is one action with one recorded result. This rejection is recorded so the idea is not re-litigated as a hypothetical.

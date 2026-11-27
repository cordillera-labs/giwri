# Authored surface schema — V1 settlement

**Version boundary:** The 0.5.1 surface below is the current implemented
grammar. The owner-approved [consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md)
specifies the replacement 0.6 surface, amended by [conditional outcome sets and causal eligibility](conditional-outcomes-and-causal-eligibility.md).

A root document with `giwri_schema = "0.6.0"` is parsed and completely checked by
`giwri validate`, `giwri graph`, and `giwri check`, and by nothing else. `giwri graph` renders
the validated Ritual's static topology (plan §7.4): a text view, or under
`--json` the canonical `StaticTopology` document (topology schema 1) with its
nodes, edges, loops, cohorts, claimants, diagnostics, and work ceilings. It
carries no source locations yet. `giwri check` lists
that document's diagnostics, the §7.3 reports that never refuse a Ritual,
marking each one the Ritual acknowledges (below), and exits 0 for any
accepted Ritual; its `--json` is the same document, where an acknowledged
report carries `"acknowledged": true`. `giwri check --strict` prints the
same output and exits **3** when any report is not acknowledged (0 when
every one is; 1 for a refused Ritual and 2 for a usage error, as without
`--strict`). Given a
recorded `graph_instance:<uuid>` instead of a path, `giwri graph` renders the
runtime overlay (`RuntimeOverlay`, overlay schema 1): per selected lineage,
its quiescence, the visit tree with the statuses its facts establish, each
Activation's recorded admission and result, group results and stops, live
claimants, and leaves. Leaves are complete only once the lineage is
quiescent; before that only the leaves no continuation can change are listed,
and every other settled fact nothing has claimed yet is listed as
`unclaimed`, as `giwri report` and the `awaken`/`resume` outcome list it. The overlay names its definition by the instance's
`definition_text` digest (and `ritual_revision` when the run is linked);
`giwri graph definition-text:b3:<hex>` renders that definition's static
document from the project's store, whatever the file on disk now says. A
0.5.1 document or instance has
no topology, and `giwri graph` and `giwri check` refuse it with `schema_has_no_topology`. Every
`giwri awaken` runs a 0.6.0 Ritual, and refuses before writing anything the
forms its runtime does not execute yet (listed in the consumer-admission
decision log, 2026-11-25, as narrowed on 2026-11-26 and 2026-11-27). `giwri ritual`
tracks, records and reports on a 0.6.0 Ritual, and `awaken` links its runs to the
revision whose normalized definition they match. `inspect` and `why` on a document
still refuse a 0.6.0 document with `schema_not_executable`. `giwri validate` reports its
`normalized_definition` — the content identity of the consumer-declared `[ritual]` domain,
taken over its own canonical record (`giwri-ritual` `consumer_normalization.rs`) and
scoped to that schema, so it never equals a 0.5.1 identity — and no `elaborated_graph`
identity, which this surface does not define. The same digest identifies the static
topology document (`normalized_definition`) and is named by the runtime overlay. A
Ritual's revision history may span the schema change: a 0.6.0 revision may advance
from, or descend from, a 0.5.1 one in the same Bloodline, each naming the schema its
identities were taken under (owner decision 2026-11-27,
[workflow-definition-lineage.md](workflow-definition-lineage.md)). `giwri.toml` is still
a 0.5.1 document.

The shipped examples (`examples/`) are written on the 0.6.0 surface, and
`giwri awaken` runs each of them. `bounded-review` is the plan's §2.2 review
loop and `feature-loop` its §2.3 feature loop. Because the runtime does not
run value selectors yet, their gates claim exit codes for their outcome labels
instead of selecting them from a JSON verdict, and `feature-loop` reviews with
a static group where the specimen fans out through an Expansion. The 0.5.1
sections and worked example below remain the description of the
producer-routed surface until plan item 2.2 replaces them.

In that surface, a consumer's required inputs and optional `when` predicate
declare admission. A loop entry declares `max_visits`, `again`, and optional
`state.<name>` with `initial` and `previous` sources. Previous-visit inputs
use the ordinary reference syntax and must be optional. State and iteration
references use `<entry>.state.<name>` and `<entry>.iteration.<name>`; `state`,
`iteration`, and `disposition` are reserved slot names, while `expansion`
joins `invocation` and `project` as a reserved producer name.

Summons may declare outcomes. A `[ritual.group.<name>]` declares its members,
optional fail-fast behavior, and count outcomes; Gathers use the same count
vocabulary. An Expansion template declares its item as an ordinary input from
`expansion.item`. The 0.6 surface removes `route`, `policy`, `otherwise`,
`carry`, `visit.*`, a site's `item` key, and Gather `member-outcome`. The full
grammar, validation rules, and examples are in the plan's §§2 and 4.

### Acknowledging `giwri check` reports (0.6)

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
  `continuation_only_on_final_visit` and `side_branch_per_visit` occur at
  most once per node and take `true`.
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

### 0.6 static validation limits

`giwri validate` refuses what it cannot analyze, rather than accepting it:

| Limit | Value |
|---|---|
| Abstract states in one scope | 100,000 |
| Transitions between them | 1,000,000 |
| Result classes of one producer | 4,096 |
| Alternatives of one predicate, after `any` is expanded | 256 |
| Loop nesting | 8 |
| Summon Activations one GraphInstance may admit | 100,000 |
| Members one Expansion counts for in that ceiling | 1,000 |

It also refuses these forms, which the surface otherwise describes: a value
test whose source is not a JSON slot; `optional = true` on a source that is not
a producer's slot, disposition, or retained evidence; a template used by more
than one Expansion, or one that declares its own admission; a group member that
belongs to two groups, enters a loop, or lives in another scope than the other
members; a guarded input whose reader, classifier, and source are not in one
scope; and a guarded input whose source is not a producer's slot or
disposition.

### Planned 0.6 admission and outcome forms

An omitted `when` admits a Summon when its required inputs resolve. The
existing `after = ["producer"]` is shorthand for a resolved-disposition
condition. `when` and `again` can also use these forms, composed with `all`
and `any`:

```toml
when = { producer = "review", outcome = "changes" }
# Other atoms include { producer = "build", disposition = "execution_failed" },
# { value = "review.verdict.ok", eq = true }, and { exhausted = "review" }.
```

A `when.any` over labels from the **same completed classifier occurrence**
is one atomic membership predicate: several matching labels cannot cause
duplicate admission. The earlier pairwise-exclusive alternative rule still
applies to potentially racing independent producers. An ordinary
`optional = true` input is not awaited and uses bounded historical
causal-latest resolution. It is **not** a conditional current-occurrence
requirement.

**New conditional source class (planned 0.6):** an input may declare that
a source is *required only if* a completed classifier's outcome set contains
one named label. The selected source is bound to the consumer's exact current
occurrence; when the label is absent the source is pinned `Absent` with
the authoritative classifier fact as proof. The causal walk may not continue
into an older visit to replace it. A pending/failed classifier never proves
non-selection, and a selected failing source cannot fall back. The Rust
reference model calls this `require_if`; the staged production parser currently experiments with `input.when`, but **TOML spelling is not yet frozen**. Neither is interchangeable with a normal optional source or a general Summon-level admission `when`.

**Outcome representation (planned 0.6):** an engine-defined terminal
`disposition` is singular, while a successfully resolved Summon has a
possibly empty **set of authored outcome labels**. Each applicable label may
hold simultaneously; independent consumers query membership. The
`<producer>.disposition` JSON fact is engine-projected, not a written slot,
and its planned 0.6 representation must carry a versioned canonical
`outcomes` set. Historical singleton `outcome` facts retain their
original decoding.

The previous proposal that a gate must have two disjoint selectors
and exactly one matched answer is **superseded for outcome membership**.
The [candidate record protocol](conditional-admission-record-freeze.md) now gives a **specific tests-first policy**: ordinary exit zero may resolve with no matching labels if common required slots are valid; a nonzero exit needs an explicit matching exit selector; value selectors require normal exit zero and unconditional common selector sources; all matching labels contribute their union of required slots, whose absence is a contract failure. This policy still needs real-binary verification before the 0.6 grammar freezes. An empty set is an authoritative **successful**
classification only after the Activation actually resolves. Do not
reclassify a failed classifier as an empty set.

Summon outcome names are also constrained: no outcome, on a Summon or a
cohort, may be named with a disposition spelling (`resolved`,
`execution_failed`, `contract_failed`, `input_conflicted`,
`publish_ambiguous`, `abandoned`, `skipped`, `cancelled`, the domain
`Disposition` vocabulary).

**Cohort outcomes (0.6, set-valued since 2026-11-26).** Group and Gather
count outcomes use `at-least`, `fewer-than`, `all`, `any`, and `"vacuous"`;
`"stopped"` is available only to a fail-fast group. `of`, `all`, `any`, and
`stop-on` take a criterion: one atom or a list mixing both kinds.

```toml
outcomes.accept = { at-least = "75%", of = "yes" }
outcomes.reject = { fewer-than = "75%", of = "yes" }
outcomes.broken = { any = { disposition = ["execution_failed", "contract_failed"] } }
outcomes.none = "vacuous"
fail-fast = { stop-on = ["fail", { disposition = ["execution_failed", "contract_failed"] }] }
```

- A bare name is an authored label: it matches a resolved member whose label
  set contains it. `{ disposition = "x" }` or `{ disposition = ["x", "y"] }`
  matches a member whose one disposition is named; `{ disposition = "resolved" }`
  counts every resolved member regardless of labels. A member counts at most
  once per criterion. The full frozen membership, including cancelled
  members, is the denominator.
- Refused: a bare disposition spelling in a criterion (with a hint to write
  `{ disposition = … }`), an unknown name inside `{ disposition = … }`,
  `{ disposition = "cancelled" }` in a count criterion or `stop-on`, a bare
  label no member can produce, the trivial thresholds `at-least` or
  `fewer-than` `0` or `"0%"` (a plain dependency says the same), and the
  retired spelling `"empty"` (with a hint naming `"vacuous"`; no alias).
- `at-least "P%"` is false at n = 0 and `fewer-than "P%"` true; `all` is
  `at-least "100%"`. `at-least` and `fewer-than` with the same threshold and
  criterion are exact complements at every n. `"vacuous"` holds at n = 0,
  beside any other outcome that holds there.
- A cohort resolves with the **set** of every declared outcome that holds;
  outcomes may overlap. After a fail-fast stop the set is `{stopped}`, or
  empty when `"stopped"` is not declared. When no outcome holds the cohort
  still resolves, with an empty set, and consumers of its labels are proven
  excluded. `<cohort>.disposition` delivers `{ outcomes, n, schema }`, and a
  Summon's `<p>.disposition` delivers `{ disposition, outcomes, detail, schema }`
  (`outcomes` is null unless resolved; `schema` is 1).
- Coverage gaps (distributions with an empty outcome set) and, when a gap
  exists, member results named by no outcome or `stop-on` are reported by
  `giwri check`, not refused.

This document settles the V1 TOML authoring surface for GIWRI project configuration and Ritual root documents. It is a surface over already-settled semantics: nothing here introduces execution behavior, and where this document and a semantic document disagree, the semantic document wins.

The **0.5.1/V1 shapes below** were validated by a naive-author reconstruction exercise: independent weaker models from two model families authored candidate surfaces from the semantic documents alone, and the shapes adopted here are those the authors converged on independently, with divergences resolved by explicit decision. Prior art informed the edge model: consumer-side input declaration (CWL/WDL/Bazel/GitHub Actions tradition) combined with producer-side outcome routing (Step Functions tradition), matching GIWRI's historical producer-side output policy. That producer routing does **not** govern the planned consumer-declared 0.6 surface.

## Where the grammar lives

Every name this document settles — the manifest's file name, the `giwri_schema` key, and every table and key of both authored files — is defined once in `crates/giwri-grammar/src/vocabulary/`, and imported by every parser, emitter, and refusal message that names it. `scripts/rules-check.sh` refuses a re-spelling at a read site. Canonical *record member* names deliberately do not import from there: record layout is versioned separately from the authored surface, so an authored-key rename must never alter recorded bytes. They have their own one home, `crates/giwri-ritual/src/record_members.rs`, shared by both record encoders and pinned there against the vocabulary constants they coincide with today. See [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md).

## Two authored files

- **`giwri.toml`** — tracked project configuration at the project root. Single authority for the **maximum project Capture boundary**. Ritual Capture Summons may refine that grant but never widen or bypass it. Never contains Ritual definitions.
- **Ritual root documents** — one physical TOML document per Ritual, conventionally named `<name>.ritual.toml`, containing the three independently normalized semantic domains. The filename is not semantic identity.

## Authoring style is not identity

The canonical authoring style is **one keyed header per construct with inline-table arrays for entries**:

- constructs are keyed tables (`[ritual.summon.build]`), so a duplicate name is a TOML parse error rather than a validation pass;
- entry lists (`input`, `binding`) are arrays of single-line inline tables, one entry per line;
- small maps use dotted keys (`slots.artifacts = {...}`, `policy.resolved = [...]`).

Normalized identity is the canonical identity of what was explicitly authored, modulo representation choices the authored surface declares non-semantic, and before semantic elaboration. Formatting, comments, map/table key ordering, and ordering within explicitly unordered collections therefore do not affect normalized identity. Ordered collections such as command argv retain their authored order; explicit defaults, authored path spelling, and other authored distinctions remain content until a later elaboration rule proves them semantically equivalent.

## `giwri.toml`

```toml
giwri_schema = "0.5.1"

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
grimoire = "grimoire:0198f2c4-…"          # required: the history this project consumes
default_bloodline = "bloodline:0198f2c4-…" # optional: the continuation it maintains
```

**`[project] id` is the project's own durable identity.** It is a required `ProjectId` — a bare UUIDv7, minted once by `giwri init` — carried by every authority-bearing observation this project ever records, through the `project` member of `AuthorityContext`. It must travel with the project: a copy of the project directory keeps it, so `id` is a claim the project makes about itself rather than a value derived from where the directory happens to sit. A malformed `id` — not a string, not a UUID, or a UUID that is not version 7 — is refused as a located `giwri.toml` error rather than silently accepted or defaulted. `name` beside it is a human label only, with no identity role; see [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md) for what the identity attributes and [`history-identity-vocabulary.md`](history-identity-vocabulary.md) for the copy and fork laws it follows.

Capture patterns use the **binding path-scope algebra** — a named node and everything beneath it, refined by the narrower scope — not a glob pattern language. A gitignore-style trailing slash is accepted and is *insignificant*: `src` and `src/` are the same entry, because whether a node is a file or a directory is a fact about captured project state rather than about how the entry was punctuated. `.giwri/` and `.git/` are never listed: the engine excludes them regardless of configuration, and listing them would imply they are configurable.

Capture is an **explicit allowlist**. `include` is the grant and it is required: a manifest that omits `[capture]`, or declares it without `include`, states no boundary at all and is a located refusal rather than a whole-root default. `include = []` is the spelling for "capture no project content", so the author who means nothing says so and the author who means something says what. `exclude` entries refine whatever `include` selects. Two classes of path stand outside the grant's reach in opposite directions:

- The **engine-reserved** directories `.giwri/` and `.git/` are never captured and may not be named, as above.
- The **project-reserved** path is `giwri.toml`, which is always captured and may not be excluded so the grant itself travels with the observation. Every `[ritual.<alias>].path` is ordinary project content: the effective grant must include it, and an exclude that removes it makes the binding a located refusal at its `path` key (`capture_binding_outside_grant`). A directory-valued binding does not add authority; its subtree participates only if the authored `include` covers it. Engine-reserved wins: a `[ritual.<alias>].path` whose first segment is `.giwri` or `.git` names a document no Capture could preserve, and the manifest that binds one is refused at the binding's own key.

A narrowing that is valid but has no effect is a loud warning, not a rejection: an `exclude` beside an explicitly empty capture (`exclude_refines_empty_capture`), an `exclude` another `exclude` already covers (`exclude_covered_by_exclude`), or an `exclude` that swallows an `include` whole (`include_entirely_excluded`, reported at the emptied include). An `exclude` that is merely disjoint from every `include` is **not** among them: under the allowlist that is a statement about a path's disposition rather than an inert entry.

**`unmapped`** is optional and takes the closed pair `"warn"` (the default) or `"refuse"`. Engine-reserved names are skipped before classification. The fixed `giwri.toml` manifest is always included. With `include = []`, every other project path is excluded by the empty grant, so nothing is unmapped. Otherwise, a node is unmapped only when neither `include` nor `exclude` covers it and it is not a proper ancestor needed to reach an include. Admission reports the shallowest such node in each subtree as `capture_unmapped`; it never opens or descends that node, so it cannot claim to know what lies beneath it. Under `"refuse"`, admission writes observed payloads to an unlinked temporary spool and preserves them to CAS only after the complete walk finds no unmapped nodes. If an unmapped node is found, dropping the spool leaves no source bytes in CAS and no Capture or GraphInstance is admitted. The same refusal can be demanded by the machine-local configuration; either scope saying `"refuse"` is sufficient. An explicit Capture Summon is a refinement and reports no unmapped nodes. The policy changes whether admission proceeds, never which bytes are captured or recorded. Path-scope matching compares canonical path bytes; a case-only spelling difference on a case-insensitive host does not silently become a match in this grammar. `giwri status` prunes unrelated unmapped trees; it probes only authored exclusion paths beneath them, without listing sibling names or reading payloads. A refused probe leaves descendant grant entries unknown rather than falsely unmatched. A pre-`0.5.0` project meets the ordinary `unsupported_schema_version` refusal here as it does elsewhere.

The project `[capture]` block is an **authority grant**, not merely a default selection for `project.capture`. Under the accepted `0.3.0` boundary-Summon architecture, an explicit Capture Summon may select a later/narrower observation inside this envelope and may add further exclusions, but it may not import a path the project grant excluded or otherwise widen the grant. A Summon reserves nothing of its own: it observes the fixed project-reserved manifest only when its selection names it, and a bound Ritual path only when the project grant and selection both authorize it. The same path-scope grammar applies; Capture Summons do not introduce glob semantics. See [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

**`[ritual.<alias>]` binds a document to the history it consumes.** A Grimoire is portable historical identity that floats across projects; a project *consumes* one and never owns it, so the binding is ordinary tracked configuration rather than a history-authority record. Its `path` must also be included by the effective `[capture].include` grant; binding alone never expands Capture authority. `grimoire` is required and `default_bloodline` optional: a project may consume a Grimoire for inspection without maintaining a continuation through it. Both are `RecordId` spellings — a record family, a colon, and a UUID — and one whose family is not `grimoire` or `bloodline` respectively is a located error rather than an unchecked string. The alias and any Bloodline name are display affordances carrying no identity. One document is bound at most once; two aliases claiming one `path` would make every path-addressed command ambiguous, and the parser refuses it. See [`definition-revision-store.md`](definition-revision-store.md).

Still open: a default-Ritual pointer for invocations that name no document.

## Ritual root document

Three top-level domain tables, each independently normalized and digested under its own domain:

```toml
giwri_schema = "0.5.1"

[ritual]        # functional definition — normalized-definition domain
[fault_overlay] # execution overlay — its own domain; absent when unfaulted
[metadata]      # descriptive only — its own domain; never execution-affecting
```

No key may straddle domains; the table boundary is the domain boundary. The one cross-domain fact the overlay carries is a reference: each `[[fault_overlay.rule]]` `target` names a declared Summon whose Wakings the rule targets, and a target that resolves to nothing is a validation error rather than an inert rule. Each declared Summon carries **at most one** fault rule — a second rule over the same target is a validation error, because ordering competing rules would be an implicit precedence rule — and rule order is therefore not meaningful: normalization sorts the rule list.

The **`fault_overlay` 0.0.1 authored surface is closed and versioned**. Its accepted shape is `root_seed`, `derivation`, and zero or more rules containing `target`, `family`, and `probability`; unknown fields require a future schema-version change rather than being silently accepted. This small surface exists now so overlays can be validated and canonically identified before the fault engine ships. It does **not** settle the Milestone-7 fault engine: the `family` vocabulary remains open, and concrete fault families, intervention behavior, richer policies, and execution semantics remain deferred.

## Schema versions

An author declares **one** version, and only one: `giwri_schema`, a required top-level key of every authored file — Ritual root documents and `giwri.toml` alike.

```toml
giwri_schema = "0.5.1"
```

The value is a semver string of exactly `<major>.<minor>.<patch>` — decimal components, no leading zeros, and none of semver's pre-release or build suffixes, so every version has exactly one spelling. A release increments the major, a breaking surface change the minor while the major is 0, and a backward-compatible addition the patch. Versions start at `0.0.1`, and `1.0.0` is reserved for the complete public release.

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

**Implemented breaking Ritual-surface correction (2026-08-29):** `effect` leaves the filesystem binding vocabulary entirely and first-class engine-side Capture/Publish Summons join the Ritual surface under [`boundary-summon-semantics.md`](boundary-summon-semantics.md). The implemented parser is `0.3.0`, moving only the Ritual domain. `project.capture` remains the instance-admission Capture rather than becoming a hidden Summon; explicit Capture Summons may occur later but only refine the project `[capture]` grant; the initial Publish surface is safe/create-only with no `mode` key and no output slots; uncertain partial publication terminalizes as `publish_ambiguous`. The row is now present in the published mapping table above because the parser/normalizer implementation has landed on this branch. No backward-compatibility decoder or migration shim is required before 1.0.

The later rows are the property stated rather than asserted. `0.1.0` moves the `[ritual]` surface (`ambiguous_retry`, the closed capability vocabulary) and the `giwri.toml` surface, and deliberately leaves `fault_overlay` at `0.0.1` because nothing in the overlay surface changed. `0.2.0` moves only the `[ritual]` surface — named Runtime definitions, the retired per-Summon `runtime` table, and `timeout` as a Summon-level key — and leaves both other domains exactly where they were. `0.2.1` moves only the `[ritual]` surface again — Runtime-authored non-secret `env` (Milestone 2.1 R4) — and is a backward-compatible addition, hence a patch bump rather than a minor one. Every normalized-Ritual identity that declares `env` therefore changes across this row; a Ritual that omits `env` is byte-identical, because an omitted table is absent from the record exactly like every other omitted collection. `0.2.2` moves only the `[ritual]` surface once more — Runtime secret requirements (Milestone 2.1 R5) — and is likewise a backward-compatible addition and therefore a patch bump. It carries names only: which engine-private credential the environment requires and through which delivery adapter it reaches the payload, never a credential itself. `0.2.3` moves only the `[ritual]` surface once more — an optional `source` on a named Runtime (Milestone 2.2 O1), naming the OCI reference a hermetic provider realizes the Runtime from — and is again a backward-compatible addition and therefore a patch bump. A Runtime that omits `source` keeps meaning today's bootstrap/host realization, byte-identical to before this row. `0.2.4` moves only the `[ritual]` surface once more — a second provider tag, `source = { nix = "<installable>" }` (Milestone 2.3 N1), joining the `oci` tag beneath the same `source` key — and is again a backward-compatible addition and therefore a patch bump. Joining is all it does: the outer table, the `oci` tag, and every Runtime declaring neither record exactly what they recorded before this row. `0.3.0` is the one breaking row among them: it moves only the `[ritual]` surface — `effect` leaves the filesystem binding vocabulary and the two boundary Summon kinds join it — and, being a removal, advances the pre-1.0 minor rather than the patch. `0.3.1` moves only the `[ritual]` surface once more — the one-way STDIO boundary: a Summon-level `stdin`, a `stream` slot adapter with its own `limit`, and `diagnostic_capture` at both Summon and Ritual level — and is again a backward-compatible addition and therefore a patch bump. Every one of those is an addition: nothing already authorable changes meaning or spelling, and a Ritual declaring none of them records exactly what it recorded before this row. Every normalized fault-overlay record has stayed byte-identical across all eight bumps, which is what domain isolation is for. `0.4.0` is the first row that moves the `giwri.toml` surface since `0.1.0`, and the first that moves it in a breaking direction: `[project].id`, the project's own durable identity, becomes a **required** key, so a manifest accepted before this row is refused after it. That is a removal from the accepted set rather than an addition to it, hence the pre-1.0 minor on both the project domain and the authored constant. The `[ritual]` and `fault_overlay` surfaces are untouched, so every normalized-Ritual and normalized-overlay identity is byte-identical across it — a project declaring an `id` records exactly the Ritual bytes it recorded before. There is no migration: an already-initialized project is edited by hand, and `giwri init` mints the identity for a new one. `0.5.0` is the second breaking row on that surface and the second to move only it: Capture becomes an explicit allowlist, so `[capture] include` is required and a manifest that states none is refused; a grant `exclude` may not reach the fixed project-reserved manifest; every `[ritual.<alias>].path` must be covered by the effective grant and may not widen it; the `unmapped` policy key joins `[capture]`; and recorded Capture evidence gains the resolved `reserved` set, which is why one row covers both the authored break and the record's new member. The `[ritual]` and `fault_overlay` surfaces are untouched again, so every normalized-Ritual and normalized-overlay identity is byte-identical across it too. There is no migration and no versioned parser for a `0.4.0` document: it is the ordinary `unsupported_schema_version` refusal, located at the key.

`0.5.1` moves only the Ritual domain to `0.3.2` for the bounded-recurrence and typed-routing authoring surface: invocation arguments and shapes, visit-bounded carry, typed input sources and deliveries, and route rules join the grammar. The project and overlay surfaces are untouched. This is the latest-only parser cutover: 0.5.0 remains an immutable historical mapping for already-computed identities, while authored 0.5.0 files must be updated to 0.5.1 before they can be parsed by this build.

One authored constant therefore cannot name a combination of domain versions the build does not implement — the failure mode a per-domain key invites, where each key is individually valid and the combination is not — and an author has one thing to write and one thing to bump. This is the shape Rust editions and Compose file versions converged on for the same reason. The bookkeeping the table adds is engine-side and pinned by tests.

**The per-domain versions are what the normalized records carry**, never the authored constant. This is what keeps domain isolation intact across a bump: when a future `giwri_schema` moves only the overlay surface, its table row leaves `ritual` where it was, and every existing Ritual record stays byte-identical — the same definition still has the same `normalized-definition` identity. Had the records carried `giwri_schema` itself, that bump would silently renumber every domain of every document. None of these is the canonical *record* schema either, which is an engine-side encoding version carried inside digested bytes and never authored.

The mapping table is **history, not parser dispatch**. A build accepts exactly its current `SCHEMA_VERSION`; retaining older rows does not promise that the current parser understands those older authored surfaces. A different `giwri_schema` is a hard located error at the key unless a future design explicitly introduces versioned parsers or migration. Reconstructing an old workflow exactly therefore means running the binary that matches its declared version. Until `1.0.0` the surfaces remain in flux and a bump may well be breaking, so pinning the binary alongside the definition is the expected practice rather than a workaround.

Reserved for the multi-file definition layout of `definition-bundling-and-continuation-semantics.md` (a Ritual document beside its own `faults.giwri`): every file of one authored definition declares the same `giwri_schema`, and a disagreement between them is a typed error rather than a precedence question.

## Entries

Every Ritual declares its activation roots explicitly:

```toml
[ritual]
name = "ci-pipeline"
entries = ["fetch-sources"]
```

- `entries` is **required** and names declared Summons. Entry is never inferred from graph structure: a Summon with no derived incoming edges that is not a declared entry (and not an expansion template) is a validation error, not a silent second root.
- An entry Summon must have no derived incoming edges — a root that waits on predecessors could never activate.
- An expansion template may not be a declared entry: its activation flows through its declared expansion site rather than through an entry declaration, and naming it as a second activation root is a validation error.
- Every Summon must be reachable from a declared entry or be an expansion template; unreachable Summons are a validation error.
- **Selection**: at invocation (including deferred/queued starts) the invoker selects which entries activate. A Ritual with exactly one declared entry needs no selection — the sole entry is selected automatically. With two or more, selection is mandatory: invocation without one fails with a message enumerating the configured entry points and telling the user to pass one. Several entries may be selected together.
- The selected entry set is recorded in the effective configuration snapshot, never in the definition: same definition revision, different selections are different instance configurations.
- Why an entry was chosen — the external precondition — stays outside GIWRI, per semantic opacity. Alternative entries whose branches converge on a shared tail are reserved for the later OR-join/conditional-control work; V1 fan-in is an AND-join, so an unactivated alternative branch skips shared consumers.

The accepted `0.3.0` boundary-Summon surface does not make Capture special at entry selection: a command Summon or an explicit Capture Summon may be an entry if it otherwise satisfies the root rule. `project.capture` itself is not an authored entry; it is established once during GraphInstance admission before selected entries become eligible.

## Runtimes

A **Runtime** names the reusable execution environment and ambient authority from which a Waking is realized. Runtimes are declared once, at Ritual scope, and selected by name:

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

- **`[ritual.runtime.<name>]`** — one named Runtime definition. The V1 definition surface is `capabilities`, `env`, `secrets`, and `source`. `capabilities` is a **closed** set whose V1 membership is exactly `network`; an unknown capability string is a located validation error naming the accepted set rather than an inert declaration, because the `ambiguous_retry` default is derived from what the declared capabilities are classified as, and an open string list could not be classified without guessing what the process would do — exactly what AR-INV-01 forbids. `Capability` says what authority was granted, never what was done with it; widening the set is a `giwri_schema` change. **[Settled 2026-08-28]** `env` — a table of string keys to string values — is the Runtime's authored non-secret process environment (Milestone 2.1 R4): execution-relevant machinery configuration such as `RUST_LOG`, distinct from the workflow's semantic dataflow, and distinct from a provider's own default environment contribution, which `env` overrides on a name collision. It is a set-like keyed map like every other authored map here: authored key order is not identity, and an omitted or empty `env` are one contract. `env` participates in Runtime-definition identity exactly as `capabilities` does, because it is equally non-secret and equally execution-relevant; a secret **value** may never appear here. **[Settled 2026-08-28]** `secrets` — a list of `{ ref = "<name>", env = "<VARIABLE>" }` or `{ ref = "<name>", file = "<file-name>" }` entries — is the Runtime's declared secret requirements (Milestone 2.1 R5). Each entry names the engine-private credential the environment requires and exactly one of the two V1 delivery adapters: `env` delivers the resolved value as that process-environment variable, and `file` delivers it as an ephemeral file of that name inside a directory **GIWRI** owns. `memfd`/file-descriptor passing is a deliberately deferred third adapter and is not part of this surface. The file adapter names one path component and never a path: placement is a law (`docs/runtime-environment-and-secret-semantics.md` §8.0) — owner-only `0700` directory, `0600` file, outside every declared scope and outside the project and engine-private roots, unreachable by the alias walk and never a harvest candidate — and an authored absolute path would let a document defeat it, so a separator, `.`, or `..` is a located validation error. A Runtime requires each secret once and delivers at most one secret to each destination; a repeated `ref`, or two entries sharing an `env` variable or a `file` name, is a located validation error, because which credential landed where would otherwise depend on authored order. The destinations GIWRI itself names count as destinations under that same rule: the companion path variable below is derived from the `ref` by a **non-injective** canonicalization, so two file entries whose references canonicalize alike — `model-prod` and `model_prod` — claim one variable, as does a file entry whose companion variable is already an authored `env` key or an env-delivered secret's variable. Each is the same located duplicate-destination error at the Runtime's `secrets`. `secrets` participates in Runtime-definition identity exactly as `capabilities` and `env` do: which credential a Runtime requires, and the form it arrives in, is part of the environment contract, and a realization obtained for a Runtime that receives no credential must never be reused for one that receives a publishing token. The whole of an entry is two names, so a secret **value** has no key to occupy anywhere on this surface — an authored `value` key is refused as an unknown key on a closed surface. **[Settled 2026-08-28]** A `file` entry's *path* is likewise not authorable, and the payload is told it at launch instead: Milestone 2.1 R6 delivers a companion non-secret environment variable `GIWRI_SECRET_FILE_<REFERENCE>` — the entry's own `ref`, upper-cased, with every character that cannot appear in a variable name replaced by `_` — whose value is the absolute path the file was placed at. It is engine-supplied rather than authored, and it carries a path rather than a credential, which is why it belongs to the composed non-secret environment the Waking body explains. Because the canonicalization is lossy, distinct references can name one companion variable, and a companion variable can name what an authored `env` key or an env-delivered secret already claims; validation refuses every such collision at authoring rather than letting delivery arbitrate one, so a payload is never handed one variable carrying another credential's path. **[Settled 2026-08-31]** `source` — an optional tagged table naming the provider a hermetic Runtime realization comes from (Milestone 2.2 O1) — is the fourth and, for now, last member of the surface. It admits exactly one tag at a time, from a closed set of two. `source = { oci = "<reference>" }` names a reference following the ordinary `registry/repository[:tag][@sha256:<digest>]` grammar; a malformed reference is a located validation error at `source.oci` rather than an inert string. **[Settled 2026-09-01]** `source = { nix = "<installable>" }` (Milestone 2.3 N1) names one Nix *installable*, and GIWRI parses none of it: the installable grammar is Nix's own evolving question — flake URLs, registry aliases, attribute paths — and a second implementation of it here would be a second, disagreeing answer. What is validated at `source.nix` is only what GIWRI is answerable for: the text must name something (not empty), must be one argument rather than a way to reach the provider's own mode switches (it may not begin with `-`, which refuses `--impure` and every sibling at the authored line), must carry no control character, and must be at most 256 characters so the exact authored spelling can be retained beside the realization it produced. Everything past that boundary is a question for the provider, answered when the provider is asked rather than when the document is read. A `source` table naming both tags at once is a located validation error rather than a precedence question: one Runtime is realized by one provider. A digest-qualified reference is **immutable** — every valid resolution of it must agree — while a tag (including the implicit `latest` a reference with neither tag nor digest names) is **mutable** and different Wakings of one graph instance may truthfully resolve it to different realizations over time; the parsed `OciReference` states which case applies rather than leaving a reader to infer it from presence of `@`. A Runtime with no `source` keeps meaning exactly what it means today — the weak bootstrap/host userspace realization — so this addition changes no existing Runtime's behavior. `source` selects **which userspace** a Runtime realizes; it says nothing about **kernel confinement**, which is a wholly separate axis chosen once per invocation by execution mode (the default kernel sandbox, or `--unsandboxed`), not by anything on the Runtime. The two axes cross freely and V1 admits, refuses nothing among, and does not couple any of the four combinations:

| | default kernel sandbox | `--unsandboxed` |
| --- | --- | --- |
| no `source` (bootstrap/host) | ambient host userspace, kernel-confined | ambient host userspace, unconfined — the weak, unsandboxed bootstrap Runtime realization |
| `source = { oci = ... }` | resolved/materialized OCI image, kernel-confined | resolved/materialized OCI image, unconfined |
| `source = { nix = ... }` | Nix-realized store closure, kernel-confined | Nix-realized store closure, unconfined |

`source` participates in Runtime-definition identity exactly as `capabilities`, `env`, and `secrets` do: two Runtimes differing only in declared source — in which provider tag they name, in which of a repository's tag or digest they name, or in which installable they name — are two environment contracts, and a realization obtained for one must never be reused for the other. Nothing infers that an OCI userspace and a Nix closure are the same execution environment; equal outputs would not make them so. The tagged-table shape is deliberate, and Milestone 2.3 N1 is where it was measured rather than merely claimed: `nix` joined the outer table without displacing `oci` or changing what a Runtime declaring neither records, which is exactly what the shape promised. An authored key that is neither tag is still refused as unknown, so the surface stays closed. Declaring a source does not itself obtain a realization, and for OCI the two halves landed in separate slices: Milestone 2.2 O1 landed the authored grammar, the identity, and an executor that truthfully routes a sourced Runtime to a distinct provider adapter rather than silently falling back to the host, and O2 landed the real resolution behind it. Nix followed the same two-slice path: N1 landed the authored half, and Milestone 2.3 N2 landed the realization adapter behind it, so a Runtime declaring a Nix source now validates, carries its source into Runtime-definition identity, and is routed to a provider that composes ordinary Nix tooling to realize one executable environment and record the exact output path and stated runtime closure it obtained. It is never routed to the bootstrap provider, which would run a Waking on ambient host userspace under a record pinning a hermetic Runtime. N3 landed the projection of that closure into the sandbox: a Nix realization states one read-only projection per distinct closure member, each at its own native absolute store path inside the private root, with no synthetic root filesystem (see `docs/execution-sandbox-isolation.md`). N4 landed the environment contribution that completes the pair: the realized output's `bin` becomes the realization's `PATH` and nothing else is contributed, composing beneath this Runtime's authored `env` under the same collision rule any provider default follows — so `env` overrides a Nix contribution exactly as it overrides an OCI one, which is the whole of what an author has to know about either.
- **`default-runtime`** — optional, and names a declared Runtime. A dangling default is a validation error located at the key that wrote it, whether or not any command Summon falls back to it.
- **`diagnostic_capture`** — **[Settled 2026-09-05]** optional, and the Ritual-wide member of the same closed `"retain"` / `"discard"` pair the Summon-level key uses. It exists at this level, and `ambiguous_retry` deliberately does not, because the question it answers is a whole-graph one: "how much of this workflow's output am I willing to keep?" is a storage-budget statement, not a per-command safety statement. It is consulted third in the precedence law above — beneath an explicit Summon declaration and beneath the secret-derived `discard` — so a Ritual-wide `retain` can never silently re-enable retention for a Runtime that declares a credential.
- **Every command Summon resolves to exactly one Runtime definition**, directly or by Ritual default. Boundary Capture/Publish Summons do not select a Runtime because no payload process exists. There is no implicit third Runtime source: a command Summon that selects none in a Ritual that declares no `default-runtime` is a validation error, exactly as an activation root is declared rather than inferred. Runtime names are author-facing references; elaboration resolves them so every command Summon in the elaborated graph carries an explicit effective Runtime reference, and the graph pins the definitions themselves.
- **A command Summon selects a Runtime; it never narrows or extends that Runtime's authority.** There is no per-Summon capability list, no narrowing qualifier, and no extension qualifier. The least-authority idiom is therefore declaring *more* Runtimes, not qualifying one Runtime per call site: a Summon that needs less authority selects a smaller Runtime. Declaring `capabilities` on a Summon is a located validation error saying so, rather than an anonymous unknown key.
- A Runtime no command Summon selects is not an error. Declaring more environments than one traversal needs is the idiom, not a dead declaration.

See [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) for the Runtime layer's full semantics, including the Runtime-realization and provider boundaries this authored surface deliberately says nothing about.

## Summons

The implemented `0.3.0` surface has three mutually exclusive Summon kinds: the command Summon below, and the Capture and Publish boundary Summons under [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

### Command Summon (`0.2.3` and later)

```toml
[ritual.summon.build]
command = ["make", "build"]
reuse   = "exact"                    # omitted -> "never"
ambiguous_retry = "safe"             # omitted -> derived from declared authority
diagnostic_capture = "retain"        # omitted -> derived from declared authority
runtime = "offline"                  # omitted -> the Ritual's default-runtime
timeout = "15m"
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
- **`ambiguous_retry`** — whether replay is permitted after a recorded Waking that never produced an authoritative `WakingResult`. The vocabulary is the closed pair `"safe"` / `"unsafe"`, and the field is optional. Omitted, the effective value is **derived from declared external-effect authority**. The Summon's Runtime reference is resolved first, so the authority the derivation reads is the effective Waking external-effect authority. Today that means the effect-capable capabilities of the **resolved** Runtime definition; future typed effect interfaces join the same effective-authority set when they exist. The effective value is `unsafe` when that union is non-empty and `safe` otherwise. This is one derivation with one implementation; moving capabilities onto the Runtime moved where it looks, not what it is. An explicit declaration wins in both directions, including the one that merely restates the derived value — the normalized record keeps `ambiguous_retry` only when it was authored, because recovery provenance has to be able to say that an *explicit* declaration authorized or blocked replay. The elaborated graph records the effective value always. See [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md); this field governs only the missing-result state, never a known terminal outcome.
- **`runtime`** — the name of the Runtime this Summon selects. Omitted, it resolves to the Ritual's `default-runtime`. The value is a reference and nothing more: it never restates, narrows, or extends what the definition declares.
- **`timeout`** — the wall-clock member of `EffectiveResourceCeilings`. **[Settled 2026-08-27]** The grammar is a positive decimal count followed by one of the closed units `s` / `m` / `h`, with nothing else: no whitespace, no sign, no fraction, no compound `1h30m`, no bare number, and no fourth unit. A leading zero and a zero count are both rejected, so the accepted text and the parsed duration's own rendering are byte-identical and one duration has exactly one authoring. The grammar is enforced at parse time with a located error naming the authored key, because an executor that interpreted `"15m"` at run time would be deciding authored meaning, and two executors could decide differently. `60s` and `1m` are the same ceiling and remain distinct authorings, so the normalized record — which digests the authored document — still tells them apart. Widening the unit set or admitting compound durations is an additive `giwri_schema` change. **[Settled 2026-08-28]** The ceiling is one attempt's bound rather than part of the reusable environment envelope, so it is authored on the Summon and not on the Runtime that Summon selects. [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md) generalizes this law to generic machine resources. **[Closed 2026-09-06]** The V1 resource vocabulary is now closed on measurement, and it adds **no authored key**. The mechanism-truth spike ran, and [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md) §8 admits five dimensions, of which none needs a new spelling here: wall clock is this key; the two stream capture ceilings are the claiming slot's `limit`; core-file bytes is an engine constant fixed at zero, which no value a workflow could choose changes anything a Waking can observe; and the engine-provided writable-scratch footprint is pinned execution policy in V1. Five further `setrlimit` mechanisms were measured and *not* admitted, because each bounds one process — or, for `RLIMIT_NPROC`, one account — rather than one Waking. A later plan that admits an authored footprint, or a dimension a cgroup backend can honestly carry, adds the key deliberately; a test pins the absence so it cannot arrive by accident. **[Settled 2026-09-05, revised 2026-09-06]** The one-way STDIO boundary surfaces the second finite ceiling, and it *is* a member of that vocabulary: R0 admitted the two stream ceilings on the measured fact that the engine's bounded reader enforces a per-Waking, backend-independent bound on engine-owned storage, and the effective value is recorded in the Waking's `EffectiveResourceCeilings` beside every other ceiling. One authored spelling serves both readings — how much of a payload's output is admissible as that named value, and how many bytes the Waking may cause the engine to hold — and the slot-contract reading stands on admissibility while yielding on the vocabulary point. It is authored beside `stream`, and it is documented under [Stream slots](#stream-slots) below.
- **`stdin`** — **[Settled 2026-09-05]** the one declared immutable file value the payload reads on its standard input, written as one table: `stdin = { from = "<producer>.<slot>" }`. Omitted, the payload's standard input is empty. It is deliberately **not** an `input` entry and **not an input binding**: every binding states a `target` and an `access` and contributes a projection at that target in the execution view, and a stdin declaration has neither — the bytes reach the payload as an ephemeral descriptor and are never a node of the view, so no conflict or overlap rule has anything of it to see. What it *does* share with an input is the **derived edge**: the producer is ordered before the consumer, `--why` explains the dependency, and the "an ordinary `from` may be routed only on `resolved`" static rule applies unchanged, located at `ritual.summon.<name>.stdin.from`. The source slot's declared kind must be `file`: a tree has no single byte sequence to be, and delivering a collection's canonical bytes would make the surface's one structured value type indistinguishable from a file that happens to hold JSON. Both are located validation errors, as is `evidence-from`, which is claimed and refused by name because retained failure evidence has no standard-input form. One table, never a list: a payload has exactly one standard input, and a list would make its cardinality a runtime question. The table shape — rather than a bare `stdin = "producer.slot"` — is what lets a later source class join additively.
- **`diagnostic_capture`** — **[Settled 2026-09-05]** whether the engine keeps this Waking's *unclaimed* standard output and standard error as failure evidence. The vocabulary is the closed pair `"retain"` / `"discard"`, and the field is optional. It governs diagnostic capture only: a stream a slot claims is a semantic output, and this policy never touches it. Omitted, the effective value is **derived from declared authority**, and the precedence is a four-step law: an explicit Summon declaration in either direction wins; otherwise `discard` whenever the **resolved** Runtime declares any `secrets`; otherwise the Ritual-wide `[ritual] diagnostic_capture`; otherwise `retain`. The secret-derived refusal sits *above* the Ritual value on purpose — a Ritual-wide `retain` is a storage-budget statement made once for a whole graph, and letting it silently re-enable durable retention of a credential-bearing Runtime's stderr would turn a broad convenience into a narrow leak. Re-enabling stays possible and stays a per-command decision, which is exactly what an explicit Summon `retain` is. As with `ambiguous_retry`, the normalized record keeps the key only when it was authored and the elaborated graph records the effective value always. **The policy decides only what is kept, never what happens:** an unclaimed stream is always drained through the engine's own bounded reader whichever value is effective, so `retain` and `discard` present the payload with the identical execution contract and differ only in whether the engine writes anything down. See [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §3.1.
- **`binding`** — filesystem bindings only: `kind` is one of the closed four (`read` / `edit` / `create` / `scratch`); `path` names one node and its descendant scope under the settled path algebra. A trailing slash is insignificant. Equal scopes do not establish priority; the defined equal-scope composition remains `read + edit = edit`. **`effect` is not a binding kind in the settled V1 model.** Waking external-effect authority is declared through effect-capable Runtime capabilities and future typed effect interfaces, never a generic path-shaped binding. See [`effect-authority-semantics.md`](effect-authority-semantics.md).
- **`slots`** — the named semantic outputs of the Summon's result contract (below).
- **`input`** — consumer-side value bindings (below). A `read` binding for an input target is implied by the input entry itself and is not declared twice. `target` names one node under the same rule as `binding`, and the trailing slash is equally insignificant there: whether the bound value is a file, a tree, or a collection is settled by the **declared kind of the slot it binds**, never by the punctuation of the target. An `edit` binding may name that exact same scope: the input supplies the immutable base and the edit grants private mutable authority over the whole materialized value. This is especially useful for agents that may need to modify or create files anywhere in a workspace and whose eventual edit set cannot be predicted statically. Narrow edit scopes are an authoring convention for least authority and tighter envelopes, not a correctness requirement. Each input entry is stated once: two entries in one `input` list that bind the same value at the same node under the same access are a validation error, because the repetition would derive one binding twice while the elaborated graph carries it once — and, the slash being insignificant, `/in` and `/in/` are the same node for that comparison.

`create` names the origin/lifecycle of a filesystem scope, not whether that scope is a semantic result. It asserts fresh private writable state that is persistence-eligible. Semantic outputs are declared by `slots`; an `edit` scope may therefore be exposed as a downstream output by a slot without any `create` binding.

At the scope-algebra level, an equal-scope `read` plus `edit` pair reduces to one effective editable scope; a future linter or algebraic Ritual simplifier may report that reducibility as an authoring hint. Such a diagnostic must not imply that broad edit authority is itself redundant or undesirable: authors may deliberately grant a coding agent the entire workspace because the files it must touch do not exist or cannot be known in advance.

Path spelling is layered, like every other authored-versus-elaborated difference: the **normalized** document record digests the path exactly as authored, because that record is the authored document's identity, while the **elaborated** graph states the node with any trailing slash dropped. Two documents differing only in a trailing slash therefore have different normalized identities and byte-identical elaborated graphs.

### Boundary Summons (`0.3.0`)

Boundary Summons execute in the engine with no Waking and are distinguished from command Summons by exactly one of the mutually exclusive keys `capture` or `publish`.

```toml
[ritual.summon.observe]
capture = { source = "incoming/" }
slots.snapshot = { kind = "tree" }

[ritual.summon.release]
publish = { from = "build.artifacts", destination = "dist/" }
policy.publish_ambiguous = ["notify"]
```

- **Capture Summon** — a fresh later observation of mutable project state. `source` is project-root-relative and the effective observation must refine the project `[capture]` grant. The same path-scope include/exclude vocabulary may narrow it further; globs are not introduced. It declares exactly one file/tree slot, may be an entry or a later node, and has no Runtime, filesystem bindings, timeout, `ambiguous_retry`, or reuse substitution — a `reuse` key on a boundary Summon is refused by name, alongside every other command-only field.
- **Publish Summon** — applies one upstream immutable file/tree value to a project-root-relative destination through the engine. The initial `0.3.0` surface is safe/create-only and therefore has **no authored `mode` key**. It has no slots/value outputs, but may route ordinary control successors. An established pre-mutation collision is `execution_failed`; uncertain partial mutation is `publish_ambiguous` and may route diagnosis/notification/review but may not automatically route another Publish as recovery.
- `.giwri`, `.git`, CAS/registry state, and other engine-reserved paths are invalid Capture/Publish sources or destinations. Execution-time containment must be race-resistant against mutable aliases/symlinks.
- Merge/force Publish are implemented as standalone CLI operations (`giwri publish --mode`), not as authored Summons; an authored `mode` key would be additive. Destructive modes perform their own preservation Capture internally before mutation rather than requiring an authored Capture predecessor.

The `0.3.0` parser accepts both boundary keys, normalizes them, and elaborates them, and every GraphInstance is admitted through one real project Capture. What has **not** landed is the engine-side execution of a boundary Activation: a Capture or Publish Summon reached during `awaken` has no engine behaviour to run yet, and `giwri capture` / `giwri publish` remain the working direct operations. See `DEFERRED.md`.

### How a payload addresses its scopes

**[Settled 2026-08-29]** Declared **filesystem** view paths are addressed **relative to the payload's initial working directory**, and that convention is portable across realizations: inside a kernel sandbox the initial working directory is the namespace root, where each materialized filesystem scope sits at exactly its view path, and under the unsandboxed bootstrap it is the assembled view root, where each materialized filesystem scope sits at the same relative position. A command spelled `in/hello.sh` therefore means the same thing everywhere. An authored *absolute* spelling such as `/in/hello.sh` is only correct inside the sandbox — under the bootstrap it names the host's own root — so relative spelling is the convention, not merely an option.

A payload that changes directory loses that anchor, and real tools do. So the engine additionally tells every payload, per materialized filesystem scope, the absolute path that scope has **in the payload's own world**, through a companion variable in the ordinary composed environment: `GIWRI_SCOPE_<PATH>`, the view path upper-cased with every character that cannot appear in a variable name replaced by `_` and enclosing slashes contributing nothing — `/work/` becomes `GIWRI_SCOPE_WORK`, `/results/report.json` becomes `GIWRI_SCOPE_RESULTS_REPORT_JSON`. This is the same convention that names `GIWRI_SECRET_FILE_<REFERENCE>` for a file-delivered secret, and the variable is recorded on the Waking body as engine-supplied (`scope_path`) so nobody later mistakes it for authored environment. Two declared paths that would mangle to one variable name are a known non-launch naming both paths, never an arbitrary winner. Commands intended to survive a working-directory change — or to be portable to tools that manage their own — should prefer `"$GIWRI_SCOPE_WORK"` over either spelling of the raw path.

The legacy pre-alpha `effect` binding is not a materialized filesystem scope and acquires no `GIWRI_SCOPE_*` address merely because its old spelling was path-shaped. It is retired at the `0.3.0` correction rather than promoted into a process-visible filesystem object.

## Slots

A **slot is a definition-local named semantic output in a producer's result contract**. It is the stable authored address used to wire graph dataflow inside one normalized definition. For each terminal Waking, GIWRI may observe a candidate immutable value for each declared slot according to that slot's output adapter and contract. When an Activation resolves, its `ActivationResolution` maps the declared slot names to the recorded immutable semantic values exposed to downstream dataflow.

> **Slots name semantic values. They are not snapshots, storage objects, or filesystem paths.**

For an arbitrary shell Summon, V1 obtains slot values through one of exactly two output adapters:

```toml
slots.<name> = { path   = "<view path>",                       kind = "file" | "tree" | "collection" }
slots.<name> = { stream = "stdout" | "stderr", limit = "<bytes>", kind = "file" | "collection" }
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

That declaration exposes the resulting declared execution view as one semantic output. It does **not** imply that every Summon automatically exposes, persists, or routes a whole-view value.

### Stream slots

**[Settled 2026-09-05]** A slot may name one of the payload's own one-way output streams instead of a path:

```toml
slots.summary = { stream = "stdout", limit = "8MiB", kind = "collection" }
slots.log     = { stream = "stderr", kind = "file" }
```

This is the semantic half of the one-way STDIO boundary of [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §3.1. It is not streaming and it is not a channel: the bytes are drained by the engine while the Waking runs, and the **value** is observed once, after the Waking has ended, exactly as a path slot's value is. There is no pipe edge, no inter-Waking channel, and no partial value visible to anything downstream.

- **`stream`** — the closed pair `"stdout"` / `"stderr"`. There is no third member and no duplex form.
- **`kind`** — `"file"` or `"collection"`. `"tree"` is a located validation error: a byte stream has no directory structure to be observed as one. `kind = "stream"` is likewise refused, with a hint, because a stream is an *adapter* and the slot still has to say what its bytes are.
- **`limit`** — the finite ceiling this capture is enforced under: one authored spelling serving both the **slot contract** — how much of a payload's output is admissible as that named value — and, since R0 closed the resource vocabulary on measurement, the corresponding dimension of `EffectiveResourceCeilings`, whose effective value the Waking's envelope records beside every other ceiling. The grammar is a positive decimal count followed by one of the closed units `B` / `KiB` / `MiB` / `GiB`, with nothing else: no whitespace, no sign, no fraction, no compound `1MiB512KiB`, no bare number, and no decimal `kB`/`MB` beside the binary units — a surface offering both would make `1MB` a question rather than a ceiling. A leading zero and a zero count are both rejected, so the accepted text and the parsed ceiling's own rendering are byte-identical and one ceiling has exactly one authoring; `1024B` and `1KiB` remain two authorings of one ceiling, exactly as `60s` and `1m` do for `timeout`. The grammar is enforced at parse time with a located error naming the authored key. `limit` is optional, and an omitted one selects the executor's stated default rather than "no ceiling" — there is no unbounded stream capture. The **effective** ceiling, authored or defaulted, is recorded on the Waking's envelope — in `EffectiveResourceCeilings`, once, rather than beside the stream's mode; see [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md).
- **One stream, one slot.** Two slots of one Summon may not claim the same stream: nothing on this surface says how one sequence of bytes divides between two named values. A command that wants both streams in one value writes `2>&1` in its own argv, which is the shell's answer and is visible in the recorded command.
- **An empty stream is a value, not a failure.** For `kind = "file"` it is the empty file value. For `kind = "collection"` — and for the stream adapter only — zero bytes is the empty collection `[]`, recorded canonically. That asymmetry is deliberate and is stated rather than smoothed over: a path collection slot whose file exists and is empty stays `contract_failed` with `slot_adapter_failed`, because an existing empty file is a producer that wrote something wrong, while a command that printed nothing is a command that found nothing. The engine records `retained_bytes = 0` on the stream's own fact, so `why` can join the empty capture to the candidate rather than leaving a reader to infer it.
- **Overflow is a failure, not a truncation.** A semantic capture is exact or it is failed. A capture that exceeds its ceiling produces no value: the Waking terminalizes `execution_failed` with the registered detail code `stdio_capture_limit_exceeded`, per [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §3.1, and the ceiling is *enforced* — the engine stops reading and ends the Waking — rather than observed after the fact. Whatever bytes were already retained are failure evidence only.
- A boundary Capture or Publish Summon has no payload and therefore no stream a slot could adapt; declaring one is a located validation error. A gather's slot table has no adapter vocabulary at all, and `stream` there is the unknown key it is.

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

## Edges are derived, not declared

There is no authored edge list. The declared edge set of the elaborated graph is derived from three authored sources:

1. **Consumer `input` entries** — `from = "<producer>.<slot>"` or `evidence-from = "<producer>.<slot>"` derives a value-carrying edge. The entry *is* the consumer-side binding: `target` and `access` are facts about the consumer's view and appear nowhere else. For a Summon producer, that edge must be activatable by the producer's effective policy on at least one disposition compatible with the input source class.
2. **Producer `policy` entries** — successors named in a disposition class that declare no `input`/`after` from this producer derive a no-value-binding edge (the order-only case).
3. **Consumer `after` entries** — `after = ["<producer>"]` derives a no-value-binding edge for pure ordering under the producer's default policy.
4. **A consumer `stdin` declaration** — `stdin = { from = "<producer>.<slot>" }` derives an edge carrying **no** binding. The value is real dataflow and is subject to the same "routable only on `resolved`" rule an ordinary `from` is, but it contributes no projection at any target, so the derived edge is order-only in exactly the sense the elaborated record means: an edge with no binding moves no value *into the view*.

Each edge fact is stated exactly once, by the side that owns it: consumers own value flow; producers own activation routing. Multiple slots flowing between one producer/consumer pair are multiple input entries under one derived edge relation.

For Publish boundary Summons, `from` is the operation's single immutable source and does not create a slot on Publish. Publish can still derive outgoing **order-only** control edges from its terminal policy; it is a dataflow sink, not necessarily a control-flow leaf.

## Output policy

```toml
[ritual.summon.unit-tests]
# ...
policy.resolved         = ["report", "audit-log"]
policy.contract_failed  = ["diagnose", "audit-log"]
policy.execution_failed = ["audit-log"]
policy.abandoned        = ["audit-log"]
policy.skipped          = ["audit-log"]
```

Policy maps the closed disposition vocabulary available to that Summon kind to sets of **successor Summon names** (not edge identifiers). Omitted entirely, the settled default applies: all derived successors activate on `resolved`, none otherwise. An explicitly empty class activates nothing. Envelope predicates remain reserved and are not authorable in V1.

For command Summons the implemented vocabulary remains the current Waking/Activation vocabulary. The accepted `0.3.0` Publish boundary kind additionally admits `publish_ambiguous`, scoped only to a Publish Activation. `publish_ambiguous` can route order-only diagnosis/notification/review control, but never a value and never an automatic second Publish as retry/recovery. This widening does not silently alter the independent frozen GatherPopulation schema-1 encoding; expansion-template eligibility for boundary Summons must be settled before that record family changes.

For a value-carrying command-Summon edge, policy routing and the consumer's input source must be statically compatible. An ordinary `from` binding may be routed only on `resolved`; an `evidence-from` binding may be routed only on `execution_failed` or `contract_failed`. If the effective policy never activates an input-derived edge at all, or activates it on any disposition that cannot supply its declared source class, the Ritual is rejected during static graph validation rather than left to dead-end at runtime. Order-only edges have no value-source availability requirement.

## Fan-in

Nothing is authored for fan-in. A consumer with multiple derived incoming edges is an AND-join under the settled rules: each activated incoming value binds at its declared target; incompatible overlaps or different values at one target are a typed input-resolution conflict surfaced before any Waking. There is no join-mode field; reconciliation of divergent values is an ordinary downstream Summon.

Mapped Expansion/Gather population handling is separate from this edge fan-in rule. Population success/failure tolerance is expressed by ordinary Summon computation over Gather-projected values, not by another `join_mode`.

## Evidence inputs

An `input` entry may bind **retained failure evidence** instead of an `ActivationResolution` output:

```toml
[ritual.summon.diagnose]
command = ["scripts/diagnose.sh"]
input = [
  { evidence-from = "implement.workspace", target = "/workspace/", access = "read" },
]
```

The V1 source classes have a closed disposition-availability rule for command-Summon-produced inputs:

| input source | producer dispositions that may activate the edge |
| --- | --- |
| `from` | `resolved` |
| `evidence-from` | `execution_failed`, `contract_failed` |

- `from` resolves the named slot against the producer's recorded `ActivationResolution`. Successful semantic dataflow always goes through that resolution, including when exact substitution produced it without a Waking.
- `evidence-from` resolves the same definition-local slot name against the **retained candidate slot evidence of the triggering failed Waking** — the terminal physical attempt whose `execution_failed` or `contract_failed` disposition activated the edge into this consumer. It is the V1 failure-recovery mechanism for requesting an output candidate observed from that specific failed attempt rather than searching historical evidence by recency.
- `evidence-from` is deliberately **invalid on `resolved`**, even when that particular resolution happened to come from a physical Waking. A resolved producer already has an authoritative `ActivationResolution`, and permitting successful consumers to reach back into the incidental Waking would make graph satisfiability depend on whether execution or exact substitution happened to satisfy the Activation.
- `input_conflicted` cannot supply either source class from the conflicted Activation: it has no `ActivationResolution` and no Waking. `skipped` likewise has neither. `abandoned` is not a V1 evidence-producing failure disposition; recovery that needs retained physical-attempt evidence routes from `execution_failed` or `contract_failed`.
- Static validation considers the producer's **effective** policy, including the default policy. An input-derived Summon edge must be activated by at least one disposition, and every disposition that can activate that edge must be compatible with every value binding carried by it. Thus a `from` edge routed on both `resolved` and `contract_failed` is invalid, as is an `evidence-from` edge routed on both `contract_failed` and `resolved`.
- Evidence availability after a statically valid failure route is still factual and persistence-dependent. If the triggering failed Waking did not produce a valid candidate for that slot, or policy did not retain the required value, the evidence binding cannot resolve. A contract failure caused by a missing `report` slot therefore cannot magically supply `report` as evidence, while another successfully observed `workspace` slot from the same failed Waking may be available.
- Once resolved, ordinary and evidence inputs are identical to the consumer and to the reuse envelope — an exact immutable semantic value bound at a target — but the durable resolved-input record preserves which source class supplied it.

`project.capture` and Gather outputs are not Summon-terminal-disposition sources: the former is instance-initial immutable state and the latter becomes available when the Gather projection is recorded. Their ordinary `from` bindings therefore do not use the Summon disposition matrix above.

This preserves the frozen rule that retained evidence becomes visible to fresh execution only through explicit failure-recovery binding and never as ambient CAS context.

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
template   = "run-scenario"                 # already-declared Summon
collection = "list-scenarios.scenarios"     # preserved finite collection slot
key        = "scenario_id"                  # unique mapped key within membership
item       = { target = "/scenario.json", access = "read" }

[ritual.gather.scenario-results]
expansion   = "scenario-runs"
member-slot = "result"                      # member output selected by this projection
slots.population = { kind = "collection" }
```

- The mapped-item binding is declared **on the expansion site** (`item`), wiring each recorded occurrence's value into the template's view; the template itself declares no input for it.
- A template's activation flows through its declared expansion site, not through a derived edge. No derived edge may route into it, whichever authored source would derive that edge — a producer's `policy` successor list, or the template's own `after` or `input` entries — and each of those is a validation error.
- A Gather names the **Expansion population it projects**, not merely the reusable template Summon. The same Summon template may therefore be used by several expansion sites without combining their populations; each Gather's `expansion` reference identifies exactly which authoritative membership it observes.
- **Gather is a projection declaration.** It closes when the named Expansion's authoritative population is terminal and turns the author-selected member facts/outputs into ordinary immutable Gather slot values. Gather options describe **which observations become data**, not whether the population is acceptable or which control branch should run.
- In the current `ritual` surface, `member-slot` is the minimal projection selector: it names one declared template output to include per member, and `slots.population` names the resulting canonical collection value. The semantic model also permits richer projections—such as terminal disposition/counts, mapped key/ordinal information, several selected member outputs, or deliberately selected retained failure evidence—but the exact additional authored syntax is deferred rather than being smuggled into the Milestone-1 parser.
- Facts not projected by Gather remain provenance/history rather than ambient semantic context. Full population provenance remains inspectable independently.
- Summons, expansion sites, and gathers share **one producer namespace**: names must be unique across all three. Gather slots are consumed through ordinary consumer `input`, e.g. `from = "scenario-results.population"`; Gather does not bind itself directly to a particular consumer.
- A Gather demonstrates why slot identity is more general than `(snapshot, path)`: `scenario-results.population` is an engine-produced canonical semantic value and therefore needs no filesystem `path` adapter.
- Gather has no Summon-style acceptance or output-branching policy. A downstream ordinary Summon consumes the projected population and may perform arbitrary acceptance, selection, scoring, reconciliation, failure classification, or branching logic through the normal Summon result/output-policy machinery.
- GIWRI may ship predefined reusable Summons or authoring sugar for common population decisions—require all resolved, require any resolved, use successful results while separately routing failures, require a resolved fraction/count—but these are composition conveniences over ordinary Gather outputs, not privileged Gather modes. Arbitrary rules such as “select top-k if at least 80% resolved” remain standard authored Summon logic.

Boundary Capture/Publish Summons **may not serve as expansion templates** in `giwri_schema = "0.3.0"`. That decision was a schema gate, because `publish_ambiguous` is not present in the frozen GatherPopulation schema-1 disposition encoding, and the two available answers were prohibiting boundary templates or evolving the population schema. [`boundary-summon-expansion-template-decision.md`](boundary-summon-expansion-template-decision.md) records the prohibition as the chosen arm, and graph validation enforces it: an expansion whose template names a Capture or Publish Summon is a located validation error at `ritual.expansion.<name>.template`. The frozen schema-1 encoding is therefore unchanged.

> **Expansion defines who exists. Gather declares which facts about that population become data. Summons decide what those facts mean.**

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
  { kind = "create", path = "/report.json" },
]
slots.report = { path = "/report.json", kind = "file" }
policy.resolved = ["review"]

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

## Worked example

The worked example below uses the producer-routed `0.5.1` / Ritual `0.3.2` mapping (the shipped `examples/boundary-summons` is the same boundary shape on the 0.6.0 surface) while illustrating the boundary shape the release surface exists for: a later explicit Capture re-observes mutable project state after the report is built, a Vigil inspects both immutable values, and only then does a safe Publish apply the report to the project's mutable `published/` destination. The Publish declares no slots, so nothing downstream reads the published files back as a graph value.

```toml
giwri_schema = "0.5.1"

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
  { kind = "create", path = "/results/report.json" },
  { kind = "create", path = "/test-workspace/" },
]
slots.test-report = { path = "/results/report.json", kind = "file" }
slots.workspace   = { path = "/test-workspace/", kind = "tree" }
policy.resolved         = ["report", "audit-log"]
policy.contract_failed  = ["diagnose", "audit-log"]
policy.execution_failed = ["audit-log"]
policy.abandoned        = ["audit-log"]
policy.skipped          = ["audit-log"]

[ritual.summon.lint]
command = ["make", "lint"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "create", path = "/results/lint.json" },
]
slots.lint-report = { path = "/results/lint.json", kind = "file" }

[ritual.summon.diagnose]
command = ["scripts/diagnose.sh"]
input = [
  { evidence-from = "unit-tests.workspace", target = "/evidence/workspace/", access = "read" },
]
binding = [
  { kind = "create", path = "/diagnosis.json" },
]
slots.diagnosis = { path = "/diagnosis.json", kind = "file" }

[ritual.summon.audit-log]
command = ["scripts/send-audit.sh"]
runtime = "networked"
diagnostic_capture = "discard"

[ritual.summon.list-scenarios]
command = ["scripts/list-scenarios.sh"]
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
slots.scenarios = { stream = "stdout", limit = "8MiB", kind = "collection" }

[ritual.summon.run-scenario]
command = ["scripts/run-scenario.sh", "/scenario.json"]
binding = [
  { kind = "create", path = "/result.json" },
]
slots.result = { path = "/result.json", kind = "file" }

[ritual.expansion.scenario-runs]
template   = "run-scenario"
collection = "list-scenarios.scenarios"
key        = "scenario_id"
item       = { target = "/scenario.json", access = "read" }

[ritual.gather.scenario-results]
expansion   = "scenario-runs"
member-slot = "result"
slots.population = { kind = "collection" }

[ritual.summon.report]
command = ["scripts/report.sh"]
input = [
  { from = "unit-tests.test-report",      target = "/inputs/tests.json", access = "read" },
  { from = "lint.lint-report",            target = "/inputs/lint.json",  access = "read" },
  { from = "scenario-results.population", target = "/inputs/scenarios/", access = "read" },
]
binding = [
  { kind = "create", path = "/report.html" },
]
slots.report = { path = "/report.html", kind = "file" }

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

## Deliberately open

- typed Waking-effect interfaces beyond the current Runtime capability vocabulary (for example selected devices, sockets, service/process channels, and hardware adapters);
- **Runtime provider sources beyond `oci` and `nix`** — `source` landed at `0.2.3` (Milestone 2.2 O1) as a tagged table so a later provider's own tag could join it without a second surface, and `nix` did exactly that at `0.2.4` (Milestone 2.3 N1); a `source` key naming any third provider remains an unknown key on this closed surface, and a table naming both admitted tags at once is refused rather than arbitrated by authored order;
- per-Summon narrowing or extension of a selected Runtime's authority, which is deliberately excluded rather than deferred;
- the full runtime/capability/resource vocabulary beyond the closed V1 `{ network }` capability set and the settled `timeout` grammar — compound durations, sub-second precision, and units beyond `s` / `m` / `h` are all additive and none is offered;
- the typed result-envelope contract (reserved for future policy predicates);
- the fault-family vocabulary and Milestone-7 fault execution semantics beyond the closed `fault_overlay` 0.0.1 authored shape;
- the default-Ritual pointer in `giwri.toml` — the tracked-Ritual registry itself is settled as `[ritual.<alias>]` above;
- richer Gather projection authoring syntax beyond the `0.0.1` single `member-slot` projection, including multiple projected member slots, selected disposition/count facts, and selected retained evidence;
- JSONL acceptance as a producer convenience for collection slots;
- the composed-slot primitive (a derived output adapter that composes base-plus-overlay state with recomposing substitution) for narrow-envelope workspace threading;
- consumer-side input narrowing (`from` plus a subpath, with the envelope reduced to the subtree digest) — the read-side twin of the composed slot;
- boundary-Summon expansion-template eligibility, which must be settled together with the independent GatherPopulation encoding consequence rather than implicitly.

Everything open is additive at the semantic level except the pre-1.0 `0.3.0` correction described above, which has landed. Because the implemented authored `0.3.0` surface is closed, exposing a new authored field still requires an appropriate `giwri_schema` version change rather than silent parser acceptance. Nothing above may be resolved implicitly by implementation.

## Explicitly rejected

**Glob patterns in Capture entries are a non-goal.** The boundary is the binding path-scope algebra — a named node and everything beneath it — and nothing else. A glob language would make the boundary a matching question rather than a containment one, and every refinement rule, every warning, and the recorded evidence a replay re-derives its boundary from all rest on containment being decidable by comparing two authored spellings.

**There is no admission-time `.gitignore`, and no ignore file of GIWRI's own.** `giwri.toml` alone answers what participates. `giwri init` reads the root's top level *once*, when the project is established, to write a mapping the author can see and edit; nothing consults a `.gitignore` at Capture time, then or ever, because a boundary that depended on a file GIWRI does not own would be a boundary no recorded observation could replay.

**There are no versioned parsers.** A build accepts exactly one `giwri_schema`, by equality. A `0.4.0` document is the ordinary `unsupported_schema_version` refusal located at the key, not a document a compatibility path reads; before `1.0.0` the manifest is edited by hand, by owner decision.

**Streaming pipe/channel dataflow between Summons is a non-goal, not a deferred feature.** Named streaming pipes would require OS-specific integration, make provenance instrumentation of in-flight data intractable, and destroy crash recovery — a partially consumed stream cannot resume from recorded facts, so any crash discards the run. The intended agentic workloads exchange recorded values, not streams, and a genuine streaming stage always has an escape hatch: run the entire pipe inside a single Summon command, where it is one action with one recorded result. This rejection is recorded so the idea is not re-litigated as a hypothetical.

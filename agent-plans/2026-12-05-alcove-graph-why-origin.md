# Plan: Ritual composition, first slice — component origin in `giwri graph`, `check` and `why`

**Date:** 2026-12-05
**Status:** Not Started
**Scope:** This plan finishes the first slice's display (note §5 *What each reader sees*, §11.12), split out of [`2026-12-05-alcove-first-slice.md`](2026-12-05-alcove-first-slice.md) as §11.12 allows. It is not needed by the SDLC loop, so it lands after the first plan without hurry.
- The static topology document and the instance overlay say which Alcove's fill defined each node.
- `giwri check` reports are prefixed with the file they concern.
- `why summon <alcove>/<name>` says which pinned fill text defined the Summon.

Nothing is executed or recorded differently.
**Consumes:** the first plan's `Composition::component_of`, flattened-definition identity, schema 3 configuration snapshot, and pinned loader.
**Does not implement:** matching a fill text to a RitualRevision in `why` (it would resolve through the live `giwri.toml`, which can change after the run; review 1 I3); per-component RitualRevision links; `ritual status` contract digests; desktop rendering of Alcove boundaries beyond carrying the new fields; any change to admission, reuse or records.

## Design

1. **Static topology document.** `STATIC_TOPOLOGY_SCHEMA` gains one version.
   - **Node member.** A node defined by a fill gains `component: "<alcove>"`. Parent nodes omit the member.
   - **Document member.** A composed document gains `composition = { flattened_definition, fills: [{ alcove, normalized_definition }] }`.
   - **`normalized_definition`** stays the parent's, which is what the GraphInstance records and what RitualRevision association uses.
   - **Identity (owner Q1 condition).** A composed document is identified by `normalized_definition` *and* `composition` together, never by `flattened_definition` alone. A composed parent and its inline twin share a flattened-definition identity, but they differ in component labels.
   - **Standalone fill.** Its document is the plain document of the fill's own text: `normalized_definition` is the fill's, and there is no `composition` member and no component labels. Its topology is a pure function of that text.
   - **Plain Ritual.** Its document is byte-identical to today's apart from the schema version.
   - **Text view.** Each Alcove's nodes are listed under an `alcove <name>:` heading.
   - **Carriers.** `giwri-protocol`'s topology type carries the new members.
2. **Overlay.** A composed instance's overlay carries the same `composition` member, so a renderer pairs it with the right static document. `graph <instance>` renders the composed document. `graph <definition-text>` of an Alcove-bearing text stays refused, as the first plan leaves it.
3. **`check` reports.** Each non-refusal report line is prefixed with the file of the component its subject belongs to (`component_of`), as refusals already are. In JSON that is a `file` member.
4. **`why summon <alcove>/<name>`** adds `defined_by = { alcove, definition_text, normalized_definition }` from the pinned snapshot and text. `why ritual-revision` on a parent already lists its runs whatever their fills, because runs link the parent; a test pins it.

## Implementation checklist

### Step 1 — Tests first (red)

- [ ] 1.1 Static document of `examples/composed-feature-loop`:
  - fill nodes carry the right `component`, and parent nodes omit it;
  - `composition` is correct, and `normalized_definition` is the parent's;
  - the text view groups nodes by Alcove.
- [ ] 1.2 A plain Ritual's document is byte-identical apart from the schema version. A standalone fill's is its plain document.
- [ ] 1.3 The composed document and the inline twin's document differ, although their flattened-definition identities are equal.
- [ ] 1.4 A composed instance's overlay carries `composition`, and `graph <instance>` renders the composed document.
- [ ] 1.5 `check` of the composed example prefixes each report with the right file, in text and JSON.
- [ ] 1.6 `why summon build/compile` reports `defined_by`, a plain run's `why summon` has none, and `why ritual-revision <parent>` lists composed runs under two different fills.

### Step 2 — Topology document, overlay and `check`

- [ ] 2.1 Bump `STATIC_TOPOLOGY_SCHEMA`; add `component` and `composition` in `graph_command` and `giwri-protocol`; group the text view.
- [ ] 2.2 Carry `composition` in the overlay.
- [ ] 2.3 Prefix `check` reports with their file.

### Step 3 — `why`

- [ ] 3.1 Add `defined_by` to `why summon`.

### Step 4 — Docs

- [ ] 4.1 `ritual-composition-and-alcoves.md` §5 *What each reader sees*: the implemented members and the identity rule. `developer-tooling.md` and `gui-visual-design.md` only where they describe the topology document's members.

### Step 5 — Validation

- [ ] 5.1 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh` (pre-commit rules, formatting, pedantic Clippy with warnings denied, the full workspace tests, `scripts/coverage.sh`), plus `scripts/dylint.sh` and `scripts/portable-check.sh`. Fix all failures, set **Status:** Complete, and run `cargo clean`.

## Revision 2 changes

| Finding | Addressed in |
| --- | --- |
| I12 identity | Design 1: `normalized_definition` stays the parent's; the document is identified by it plus `composition`, never by the flattened identity alone; 1.3 |
| I12 test contradiction | Design 1: parent nodes omit `component`; 1.2 |
| I12 standalone identity | Design 1: a standalone fill's document is its plain document; 1.2 |
| I3 alias | `defined_by` uses only pinned values; revision matching is in *Does not implement* |
| I10 report mapping | Design 3, moved here from the first plan; 1.5 |
| Scope | The Scope line says this plan is not needed by the SDLC loop |

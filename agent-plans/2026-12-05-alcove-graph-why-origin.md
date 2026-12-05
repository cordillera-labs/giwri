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
   - **Standalone fill.** Its document is the topology of the *standalone-flattened* Ritual (the fill with `contract.*` replaced by `project.capture` and no contract). `normalized_definition` is the fill text's own, which is what its GraphInstance records, and there is no `composition` member and no component labels. The flattening is a pure function of that text, so the key identifies the document.
   - **Plain Ritual.** Its document is byte-identical to today's apart from the schema version.
   - **Text view.** Each Alcove's nodes are listed under an `alcove <name>:` heading.
   - **Carriers.** `giwri-protocol`'s topology type carries the new members.
2. **Fetch path and overlay (review 2, N5).**
   - **Fetch path.** `giwri graph <instance> --static` renders the static document of the instance's pinned definition: the plain, standalone or composed document, through the pinned loader. For every run this is the canonical way to fetch the document an overlay pairs with. `graph <definition-text>` keeps working for plain and standalone texts, and stays refused for Alcove-bearing texts, as the first plan leaves it.
   - **Overlay.** A composed instance's overlay carries the same `composition` member. `RUNTIME_OVERLAY_SCHEMA` goes from 1 to 2, because the overlay's shape changes.
   - **Protocol doc comments** (`giwri-protocol/src/overlay.rs:34-40`) change to say:
     - the static document is `giwri graph <graph_instance> --static`, or `giwri graph <definition_text>` when the overlay has no `composition`;
     - a renderer's document matches when its `normalized_definition` *and* its `composition` (both absent, or equal) match the overlay's.
   - **Lifting the first plan's refusal.** The `--json` refusal of composed static and overlay documents is removed here.
3. **`check` reports.** Each non-refusal report line is prefixed with the file of the component its subject belongs to (`component_of`), as refusals already are. In JSON that is a `file` member.
4. **`why summon <alcove>/<name>`** adds `defined_by = { alcove, definition_text, normalized_definition }` from the pinned snapshot and text. `why ritual-revision` on a parent already lists its runs whatever their fills, because runs link the parent; a test pins it.

## Implementation checklist

### Step 1 — Tests first (red)

- [ ] 1.1 Static document of `examples/composed-feature-loop`:
  - fill nodes carry the right `component`, and parent nodes omit it;
  - `composition` is correct, and `normalized_definition` is the parent's;
  - the text view groups nodes by Alcove.
- [ ] 1.2 A plain Ritual's document is byte-identical apart from the schema version. A standalone fill's document is the topology of its standalone-flattened Ritual, under the fill text's `normalized_definition`, with no `composition` and no `component`.
- [ ] 1.3 The composed document and the inline twin's document differ, although their flattened-definition identities are equal.
- [ ] 1.4 Fetch path and overlay:
  - a composed instance's overlay carries `composition` and `overlay_schema = 2`;
  - `graph <instance> --static --json` renders the composed document, which pairs with that overlay under the amended rule;
  - for a plain run, `--static` equals `graph <definition_text>`;
  - the first plan's `--json` refusal is gone.
- [ ] 1.5 `check` of the composed example prefixes each report with the right file, in text and JSON.
- [ ] 1.6 `why summon build/compile` reports `defined_by`, a plain run's `why summon` has none, and `why ritual-revision <parent>` lists composed runs under two different fills.

### Step 2 — Topology document, overlay and `check`

- [ ] 2.1 Bump `STATIC_TOPOLOGY_SCHEMA`; add `component` and `composition` in `graph_command` and `giwri-protocol`; group the text view.
- [ ] 2.2 Carry `composition` in the overlay; bump `RUNTIME_OVERLAY_SCHEMA` to 2; add `graph <instance> --static`; amend the `giwri-protocol` overlay doc comments; lift the first plan's `--json` refusal.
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

## Revision 3 changes

| Finding | Addressed in |
| --- | --- |
| Review 2 N5 (pairing contract) | Design 2: `graph <instance> --static` fetch path, `RUNTIME_OVERLAY_SCHEMA` 1 → 2, protocol doc comments amended, the first plan's refusal lifted; 1.4; 2.2 |
| Review 2 nit 8 (1.2 ambiguity) | Design 1 *Standalone fill*: the standalone-flattened topology under the fill text's `normalized_definition`; 1.2 |

# Plan: Ritual composition, first slice — component origin in `giwri graph` and `why`

**Date:** 2026-12-05
**Status:** Not Started
**Scope:** This plan finishes the first slice's display (note §5 *What each reader sees*, §11.12), split out of [`2026-12-05-alcove-first-slice.md`](2026-12-05-alcove-first-slice.md) as §11.12 allows. The static topology document and the instance overlay say which component defined each node, and they group each Alcove's nodes under a labelled boundary. `why summon <alcove>/<name>` names the fill that defined the Summon, and the revision of it when one matches. A composed definition is identified by its composition digest, not by the parent's normalized definition. Nothing is executed or recorded differently.
**Consumes:** the first-slice plan: `Composition::component_of`, the composition digest, the schema 3 configuration snapshot, and the pinned loader.
**Does not implement:** per-component RitualRevision links on a GraphInstance; `ritual status` contract digests; desktop (Tauri) rendering of Alcove boundaries beyond carrying the new fields; any change to admission, reuse, or record families.

## Design

1. **Static topology document.** `STATIC_TOPOLOGY_SCHEMA` gains one version.
   - Each node gains `component`: `null` for the parent, or the Alcove name.
   - The document gains `composition`, absent for a plain Ritual: `{ digest, alcoves: [{ alcove, ritual, definition_text, result }] }`.
   - For a composed definition, `normalized_definition` becomes the composition digest, which is what it identifies. For a plain Ritual the two are equal, so plain documents keep their identity line.
   - `giwri-protocol`'s topology type carries the new fields, so renderers can draw the boundary. The text view lists each Alcove's nodes under an `alcove build (ritual build):` heading.
   - Component is derived by `component_of`, never stored.
2. **Overlay.** A composed instance's overlay names the composition digest beside `definition_text`, so a renderer pairs it with the right static document. `giwri graph <definition-text digest>` of an Alcove-bearing text stays refused (the first slice's pointer to the instance form); `giwri graph <instance>` renders the composed document.
3. **`why`.**
   - `why summon <alcove>/<name>` adds a `defined_by` member: alcove, alias, the pinned fill `definition_text`, and, when the fill's normalized definition matches a recorded RitualRevision in its bound Grimoire, that revision. The match is derived at query time, like the existing association check; no link is recorded.
   - `why ritual-revision` on a parent lists its runs whatever their fills, which already holds because runs link the parent. A test pins it.

## Implementation checklist

### Step 1 — Tests first (red)

- [ ] 1.1 Static document of `examples/composed-feature-loop`: every node's `component` is right; the `composition` member is right; `normalized_definition` equals the composition digest; the text view groups by Alcove.
- [ ] 1.2 Plain Rituals: the document is byte-identical apart from the schema version, with no `composition` member and `component: null`. Existing golden outputs are updated only for the version.
- [ ] 1.3 Overlay of a composed instance names the composition digest. `graph <instance>` renders the composed document.
- [ ] 1.4 `why summon build/compile` reports `defined_by` with and without a matching fill revision. A plain run's `why summon` has no `defined_by`.
- [ ] 1.5 `why ritual-revision <parent>` lists composed runs under two different fills.

### Step 2 — Topology document and overlay

- [ ] 2.1 Bump `STATIC_TOPOLOGY_SCHEMA`; add `component` and `composition` in `graph_command` and `giwri-protocol`; group the text view.
- [ ] 2.2 Overlay composition digest; `graph <instance>` through the pinned loader.

### Step 3 — `why`

- [ ] 3.1 `defined_by` on `why summon`, with derived revision matching.

### Step 4 — Docs

- [ ] 4.1 `ritual-composition-and-alcoves.md` §5 *What each reader sees*: point at the implemented fields. `docs/developer-tooling.md` / `gui-visual-design.md` only if they describe the topology document's members.

### Step 5 — Validation

- [ ] 5.1 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh` (pre-commit rules, formatting, pedantic Clippy with warnings denied, the full workspace tests, `scripts/coverage.sh`), plus `scripts/dylint.sh` and `scripts/portable-check.sh`. Fix all failures, set **Status:** Complete, and run `cargo clean`.

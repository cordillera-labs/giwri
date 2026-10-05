# Plan: M3 `why` queries for durable workflow history

**Date:** 2026-10-01
**Status:** Complete
**Scope:** Add read-only explanations for the authoritative workflow-history entities in the existing `giwri why` family. Query `Grimoire`, `RitualRevision`, and `Bloodline` by their typed IDs and derive every statement from the project's admitted `HistoryClosure`; do not create new authority or consult the current Ritual document.

**Consumes:** `giwri-history`'s frozen record families and derived queries; the settled names in `docs/history-identity-vocabulary.md`.
**Unblocks:** Direct operator inspection of immutable Ritual-definition history without relying on `ritual status`'s working-file comparison.
**Does not implement:** Mutation-command renaming; `Chronicle`/`Quill` queries; separate query nouns for `TetherResolution`, `BloodlineAdvance`, or `GrimoireDerivation`; history federation/network sync; schema or persistence changes; inferred author/source ancestry.

## Contract

The accepted query spellings are:

```text
giwri why grimoire <grimoire-id>
giwri why ritual-revision <ritual-revision-id>
giwri why bloodline <bloodline-id>
```

The command reads one initialized project's local workflow-history closure through a non-creating, non-recovering read path. It must not create engine/history directories or repair rebuildable indexes as a side effect. A missing identity is reported as absent from that closure, not as globally nonexistent. Typed IDs are parsed as their specific history family. Reports are deterministic projections over admitted immutable records; identity iteration may be canonical, but neither UUID nor report position means chronology. Timestamps are not interpreted as causal order.

`why grimoire` reports the Grimoire's creation authority and label, its locally held Root/revision set and Bloodlines, plus held derivation links. `why ritual-revision` reports its Grimoire, intrinsic and effective parent claims, available ancestry evidence, placement classification with missing local records distinguished from untethered history, content digests/schema, and recorded authorship/source evidence without upgrading correspondence into provenance. `why bloodline` reports its owning Grimoire/name, immutable advancement observations/frontiers, and derived `Unselected`, `Scion`, or `Rival` selection.

## Implementation checklist

### 1. Pin parser and report behavior with tests first

- [x] Add CLI parse tests for the three typed questions with the exact settled noun/ID shapes and no Ritual document positional; retain all static and execution `why` parsing behavior. The first red run showed Clap consuming the entity noun as `[PATH]` and rejecting the typed ID.
- [x] Add report/render and `--json` tests for a Grimoire with a Root, multiple revisions, Bloodlines, and a derivation; a RitualRevision with intrinsic and tethered ancestry plus authored/source evidence; and Bloodline states that are unselected, resolved, and divergent with rival claimants. The red end-to-end tests now construct those facts through the ordinary history facade and assert command-level answers.
- [x] Add failure/invariant tests for malformed, wrong-family, and unknown-local IDs; a project with no local history substrate; fail-closed handling of absent required bodies; and canonical report ordering across reopen. The history layer already owns arbitrary admission-order invariance; the CLI tests pin that it does not reinterpret its canonical identity order as chronology. Assert queries do not create absent store state or modify authoritative records, and do not render content correspondence as origin. The tests verify refused queries leave an absent `.giwri` absent and that missing object content is not recreated.

### 2. Implement the read-only history projections

- [x] Add a non-creating `LoreStore::open_read_only` path over existing object/registry/index adapters, then add a dedicated `why_history_command` module with typed report payloads and human renderers. Do not recover/rebuild metadata or mutate the history store.
- [x] Build the three reports from public typed records and canonical `giwri-history` projections (`grimoire_root`, `effective_parents`, `tethered`, `advance_frontier`, and `scion`). Add only the minimal read-only closure query needed to include held derivation links.
- [x] Distinguish local incompleteness from historical unresolved placement. Missing required record bodies fail closed at store load; explicit `Unresolved` placement remains a valid report state. Never use the current filesystem, current project binding, content equality, wall-clock timestamps, or UUID ordering to assert authoring origin, ancestry, or selection.

### 3. Integrate and document the settled CLI surface

- [x] Add `why grimoire`, `why ritual-revision`, and `why bloodline` to `WhyQuestion` and dispatch them to the history-query module with the project-root semantics of other recorded-history queries.
- [x] Export the intended library API, update CLI help/as-built documentation, and add actual-binary examples for all three commands.
- [x] Reconcile the M3 roadmap to describe this query slice as operator-facing provenance inspection, without claiming it closes the broader typed causal-history surface.

### 4. Validate

- [x] Run focused parser, report, and actual-binary tests.
- [x] Run repository architecture checks, formatting, pedantic Clippy with warnings denied, full workspace unit/integration/doc tests, and the root coverage gate. Coverage passed at 100% function coverage, 99.17% regions, and zero uncovered lines.
- [x] Update the vulnerable transitive desktop dependency in `pnpm-lock.yaml` from `devalue@5.9.2` to `5.9.4` (within Svelte's existing range; no manifest override or package-version change). The desktop audit now reports no known vulnerabilities.
- [x] Run the full aggregate `bash scripts/check.sh`; repository checks, Clippy, workspace tests/doc tests, coverage (100% functions, 99.17% regions, zero uncovered lines), desktop typecheck/lint/build, Tauri format/Clippy/tests, and Cargo dependency policy all passed.

## Safety invariants

- A `why` invocation reads only records already admitted to the named project's local history.
- No query creates or admits records, changes selection, or rewrites source content.
- Concurrent Bloodline advancements remain visible as rival claimants; no last-writer-wins or timestamp ordering is introduced.
- Same-content observations remain correspondence only. Authorship, source, ancestry, and derivation are reported only from their own typed evidence.

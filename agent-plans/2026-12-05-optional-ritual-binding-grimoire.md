# Plan: Optional `grimoire` on a `giwri.toml` Ritual binding

**Date:** 2026-12-05
**Status:** Complete
**Scope:** A `[ritual.<alias>]` binding may omit `grimoire`. Such an *untracked* binding only says "this alias names this file": `check`, `awaken` and composition treat it as a bound path with no history, and the history commands that need a Grimoire refuse it with a hint to run `giwri ritual track`. Authorized by the owner, 2026-12-05 ("Sure, make it optional").
**Does not implement:** lazy Grimoire provisioning (a locally minted ID forks history per clone, because `track` never rewrites config; a config-chosen ID raises a Root-convergence question); any rewriting of `giwri.toml`; any schema bump.

## Design

- **Grammar.** `RitualBinding::grimoire` becomes `Option<RecordId>`. Bindings that name a Grimoire parse exactly as before. `default_bloodline` without `grimoire` is refused at `ritual.<alias>.default_bloodline` (`bloodline_without_grimoire`): a continuation is a continuation *through* a Grimoire.
- **History facade.** `LoreStore::resolve` and `resolve_grimoire` refuse an untracked binding with `LoreErrorKind::BindingUntracked` (`binding_untracked`), whose message names `giwri ritual track`. From the command table in `definition-revision-store.md`, `status`, `record` and `snapshot` resolve a binding's Grimoire, so all three refuse an untracked one through that single refusal. `track`, `import` and `verify` never read a binding's Grimoire. `track` already works on a bound path; it still only *reports* the stanza.
- **Awaken association.** `history_association::resolve` treats an untracked binding exactly like no binding. It never opens the history store and takes the same `NoBinding` path that a plain path takes. That avoids the store lookup described in the next bullet.
- **What `awaken` looks up in the store with `--unlinked`.** For a bound path, `resolve_bound` opens and fully verifies the store, resolves the binding's Grimoire (`UnknownReferent` if it is not held), and collects the revisions that match semantically. `--unlinked` is then refused if exactly one revision matches. The reason is integrity: a binding asserts history, and `--unlinked` may not skip an unverifiable or absent bound history, nor suppress an unambiguous match. A placeholder Grimoire therefore failed with `store_not_initialized` or `unknown_referent`, even with `--unlinked`.
- **Hint.** `check` (with `--project`) and `awaken` add one non-fatal `MachineWarning`, `binding_untracked`, at `ritual.<alias>`: "untracked; `giwri ritual track` starts its history". It is the same warning channel the Capture narrowing warnings use, so `check --strict` does not fail on it.
- **Composition.** This needs no change: fills resolve by alias and path, and pinned fill texts never involve a Grimoire.
- **Identity.** No binding is in any identity. The bytes of an existing `giwri.toml` are unchanged, so every identity is unchanged.

## Checklist

### 1. Tests first (red)

- [x] Grammar: a binding without `grimoire` parses to `None`. `default_bloodline` without `grimoire` is refused at its own key. The existing "requires path and grimoire" test now requires only `path`.
- [x] Lore: `resolve`, `resolve_grimoire` and `status` refuse an untracked binding with `binding_untracked`, and the message names `giwri ritual track`.
- [x] CLI `ritual`: `status`, `record` and `snapshot` refuse an untracked bound path. `track` on one succeeds, reports the stanza, and leaves `giwri.toml` byte-identical.
- [x] CLI association: an untracked binding awakens `--unlinked` with no history store present, and `Automatic` asks the `NoBinding` question.
- [x] CLI hint: `check --strict` and `awaken` on an untracked binding succeed and carry one `binding_untracked` warning.
- [x] Example: the shipped `examples/composed-feature-loop/giwri.toml` is checked and awakened as shipped (the fills are untracked bindings).

### 2. Implementation (green)

- [x] Grammar `Option<RecordId>`, the new refusal kind, and its CLI error code.
- [x] `LoreErrorKind::BindingUntracked`, and the refusal in `resolve` and `resolve_grimoire`.
- [x] Association routes untracked bindings through the no-binding path.
- [x] The `binding_untracked` hint in `check` and `awaken`.
- [x] Example: remove the placeholder Grimoires, update the README so tracking is optional, and re-point the test helpers that tracked by placeholder replacement.

### 3. Docs

- [x] `authored-surface-schema.md` § `giwri.toml`, `definition-revision-store.md` (binding and command table), and any other statement that `grimoire` is required.

### 4. Validation

- [x] `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh` (includes coverage).
- [x] `scripts/dylint.sh`, `scripts/portable-check.sh`.
- [x] `cargo +1.100.0 clippy --workspace --all-targets -- -D warnings -W clippy::pedantic`.
- [x] Commit, Status Complete, `cargo clean`.

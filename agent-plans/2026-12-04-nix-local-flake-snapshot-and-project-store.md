# Plan: Snapshotted local flakes and an opt-in project-local Nix store

**Date:** 2026-12-04
**Status:** Not Started
**Owner decision (2026-12-04):** custom local flakes are allowed and snapshotted, not refused: they have particular value for Nix-based dev-workflow Rituals, where the sandbox is developed beside the Ritual that uses it. The opt-in project-store setting lives in `giwri.toml` (owner, 2026-12-04); a host-local override is not planned. Sequenced after `agent-plans/2026-12-04-nix-runtime-definitions.md` (slice A), whose `provider_input`, refusal pieces and feature-flag handling it consumes.
**Scope:** Stop handing Nix a working-tree path. A relative installable (`./dir#attr`) is snapshotted into the CAS through the Capture walk and evaluated from an engine-private materialization via `path:`. Add an opt-in chroot store under `.giwri/`, kept out of every identity.
**Consumes:** the parent plan's `provider_input`, refusal pieces, and feature-flag handling.
**Does not implement:** shipping Nix, Nix GC (the operator runs `nix store gc --store …`), or recording locked URLs for floating remote references (possible follow-up).

## Decisions (local-flake snapshotting and the `giwri.toml` store setting owner-decided 2026-12-04; the rest proposed)

- **Local flakes are classified by GIWRI.**
  - **Local:** a spelling beginning `./`, or `.`/`.#…`. It must stay inside the project with no `..`, name a directory holding `flake.nix`, and be covered by `[capture].include`, since preserving it is a persistent filesystem crossing.
  - **Refused:** absolute paths, `path:`, `git+file:`, `file:`.
  - **Remote:** passed through unchanged.
- **Snapshot handling.**
  - **Taking it:** the snapshot is taken under the durable `RuntimeResolution` with `preserve_subtree`, then materialized under `.giwri/runtime/nix-inputs/<digest>/`.
  - **Evaluating it:** Nix evaluates `path:<materialization>#<attr>` with `--no-update-lock-file`, so Nix itself refuses an unlocked flake.
  - **Identity:** definition identity stays the authored string, and the result's `provider_input` is the tree digest.
  - **Timing:** the snapshot is taken at each executor's first resolution.
- **Breaking change.** Untracked files become visible, `../` reach is removed, and some spellings are refused. Under #178 this moves the Ritual domain `0.4.0 → 0.5.0` and `giwri_schema` to the next minor. Lineage is unbroken: older results are lower fidelity, with no provider input.
- **Store setting.** `[nix] store = "system" | "project"` in `giwri.toml` (placement open: committed config versus a host-local setting).
  - **Location:** `"project"` uses a chroot store at `.giwri/runtime/nix-store/`, with `--store` on every invocation.
  - **Identity:** the setting is in no identity and not in the reuse key. A `realization-store` provenance fact records it.
- **Projection.**
  - **Mapping:** each member is projected from its physical path to its logical `/nix/store` path. `available()` and the CA-bundle presence check read the physical path.
  - **Unsandboxed:** a project-store realization run with `--unsandboxed` is refused with `nix_store_unprojected`. This is the first coupling of the `source × confinement` matrix.

## Conflicts to amend if revived

- `authored-surface-schema.md` (2026-12-03): "identity stays the authored string, whose meaning is now stable". That is false under git semantics.
- `authored-surface-schema.md`: the four `source × confinement` combinations are "not coupled".
- `NixRealization::projected`: assumes source equals target.
- `execution-sandbox-isolation.md`: the package-store projection paragraph.

## Checklist (outline; expand to full red-green on revival)

- [ ] 0 Measure: `path:` in a git checkout ignores git; `--no-update-lock-file` refuses an unlocked flake; the chroot store substitutes and builds unprivileged, roots out-links, prints logical paths, and gives the same output path as the system store.
- [ ] 1 Tests first:
  - classification and refusals;
  - the schema row;
  - the Capture-grant check;
  - the snapshot, edit and reuse cycle;
  - an untracked flake realizes;
  - store-setting parse, argv and identity invariants;
  - physical-to-logical projection;
  - the unsandboxed refusal;
  - reclamation of chroot-store roots;
  - kernel conformance from a chroot closure.
- [ ] 2 Grammar classification and the schema bump in the single schema-version source.
- [ ] 3 Snapshot path in the provider.
- [ ] 4 Logical and physical store split, `--store`, and the unsandboxed refusal.
- [ ] 5 Docs: the conflicts above, the schema-row note, and §7.3 for project stores.
- [ ] 6 Run `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`, `scripts/dylint.sh` and `scripts/portable-check.sh`. End-to-end probe: an untracked local flake in a git checkout, and a project store; then run `cargo clean`.

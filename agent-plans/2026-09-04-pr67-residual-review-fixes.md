# Plan: Anchor the engine-private root, serialize reclamation, index Waking admissions, and attest daemon isolation

**Date:** 2026-09-04
**Status:** Complete
**Scope:** Four residual confirmation-round findings across the descriptor-anchored
filesystem boundary, the runtime-cache reclamation lifecycle, the execution-record
authorization path, and the Nix provider's isolation contract. The common thread of the
first two is that a pathname the *engine* composed is not a claim anybody made, so every
component of it must be resolved through held descriptors and every destructive act on a
leaf must address a name nothing else is racing for. The third replaces a linear history
scan on the completion path with an in-memory admission index that falls back to the scan.
The fourth makes daemon-owned build isolation a fail-closed precondition rather than an
assumption.

**Consumes:** the exchange-acquire protocol (`acquire`/`release`/`vacate`,
`Directory::exchange_within`) and the `openat2` witness shape landed by the PR #64/#65/#66
waves, merged into this branch first.

**Unblocks:** nothing downstream; these are the last residual findings on the boundary
train.

**Does not implement:** RRH-F1 (the stdout-cap descendant-pipe block) — that is PR #68's
code and out of scope. No new durable record family, no change to any frozen record shape,
no change to the reclamation report vocabulary beyond what a new refusal reason requires.

## 1. Tests first (red)

- [x] `anchored_walk.rs`: a symlink standing at an *intermediate* component of an
  engine-private path is refused, not followed — the case the existing final-component test
  does not reach.
- [x] `anchored_walk.rs`: the engine-private open agrees with `openat2`'s
  `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS` answer on every shape the witness can be asked,
  and says so when the kernel has no witness.
- [x] `anchored_walk.rs`: a relative engine-private path containing `..` or an absolute
  component is refused rather than resolved.
- [x] `runtime_cache_reclamation.rs`: a symlinked `.giwri` parent makes reclamation refuse,
  and the directory the link pointed at is untouched afterwards.
- [x] `hermetic_blob_cache.rs`: a symlinked parent component beneath the engine-state root
  makes blob-cache creation refuse, and the link's target is untouched.
- [x] `hermetic_store_resolution.rs`: a symlinked parent component makes the held-root
  creation refuse, and the link's target is untouched.
- [x] `runtime_cache_reclamation.rs`: an entry replaced between assessment and staging is
  refused through the acquire protocol — the replacement is neither renamed nor removed —
  and the report says the entry was replaced.
- [x] `runtime_cache_reclamation.rs`: an entry replaced between staging and removal is left
  standing and reported, not deleted.
- [x] `runtime_cache_reclamation.rs`: the exchange being unavailable falls back to the
  no-replace rename and reports honestly.
- [x] `runtime_cache_reclamation.rs`: the reclamation lock excludes a second exclusive
  holder and a provider-side shared holder, and a provider write does not exclude another
  provider write.
- [x] `exec_records.rs`: a terminal recorded for a Waking this process admitted is
  authorized from the index; one for a Waking it did not admit is authorized from the scan;
  an index entry naming a body that no longer decodes or whose identity disagrees is
  refused exactly as the scan refuses it.
- [x] `hermetic_store_resolution.rs`: an explicit `sandbox = false` in the scripted system
  configuration refuses the realization and names the file and setting; `sandbox = relaxed`
  likewise; `sandbox = true` and an absent setting proceed; a drop-in overrides the base
  file last-wins; a comment or an unrelated setting is not read as a disablement.

## 2. Anchor every engine-private path from a trusted root (CAP-S2 / BCT-S2 / RRH-S1)

- [x] Add `AnchoredDirectory::open_engine_private_beneath(root, relative)` and
  `create_engine_private_beneath`: resolve `relative` beneath a held `root` descriptor,
  primary through one `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`, and build the
  verified component chain by `O_DIRECTORY | O_NOFOLLOW` descent bound to that answer;
  fall back to the descent alone where the kernel has no `openat2`.
- [x] Refuse any `relative` component that is not an ordinary name.
- [x] Reroute `open_engine_private` onto it, splitting the engine-state root from the
  relative remainder at the call sites rather than at `path.parent()`.
- [x] Reroute the blob cache's creation and the Nix provider's held-root creation through
  `create_engine_private_beneath`.

## 3. Make the reclamation mutation identity-bound and serialized (RRH-F2)

- [x] Extract the exchange-acquire protocol into one module both publication and
  reclamation use, rather than restating it.
- [x] Stage through `acquire` under the releasing name, re-prove the assessed identity
  through the acquired descriptor, and `release` on mismatch.
- [x] Prove `HeldEntry::remove` the same way.
- [x] Add an OS-level lock beneath the engine-private root: exclusive for reclamation
  staging and removal, shared for provider cache writes, opened through the anchored
  descriptor.
- [x] Document what the lock does and does not serialize, referencing the threat-model
  paragraph rather than restating it.

## 4. Index Waking admissions (PEI-F2)

- [x] Add an in-memory `WakingAdmissions` index from Waking identity to the record that
  admitted it, populated by `record_waking` and consulted by `record_terminal`.
- [x] Validate an indexed body exactly as the scan validates one; a miss, a stale entry, or
  a disagreeing body falls back to the enumeration.
- [x] Give the executor the index so one invocation's admissions serve its own terminals.

## 5. Attest daemon-owned build isolation (RAP-S1)

- [x] Keep the forced `--option sandbox true`.
- [x] Before building, read the system-wide provider configuration and refuse a realization
  whose configuration explicitly disables or relaxes the build boundary, naming the file
  and the setting.
- [x] Record the attested fact truthfully wherever the existing shapes can carry it without
  widening a frozen record.
- [x] Update `BUILD_ISOLATION_SETTING`'s contract and the conformance notes.

## 6. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh` to completion, twice consecutively green.
- [x] `cargo clean`. _(verified 2026-09-04: no worktree holds a target/.)_

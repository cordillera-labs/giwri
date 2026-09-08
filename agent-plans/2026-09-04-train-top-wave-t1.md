# Plan: Train-top wave T1 — exec-crate concurrency and provider cluster

**Date:** 2026-09-04
**Status:** Complete
**Scope:** Resolve the confirmed round-4/round-6 review findings that cluster in the `giwri-engine` concurrency and provider surfaces at the top of the six-PR stacked train. Three concerns dominate: (1) descriptor-anchored name acquisition and publish rollback must never act on, or destroy, an object whose identity was not proven — every removal or restoration needs a captured identity and an ambiguity report when the proof fails; (2) the runtime cache reclamation and blob-cache mutation paths must not proceed when their exclusive/shared hold was never established, and corruption decisions must be re-made under the hold; (3) the hermetic provider boundary must fail closed — unreadable configuration and `include` directives become typed refusals rather than clean attestations, store-path acceptance gains no-follow validation, and the tooling transport gains a genuine wall-clock bound that never signals a reaped process group.

**Consumes:** the descriptor-anchored `Directory`/`NodeIdentity` walk primitives in `anchored_walk.rs`, the reclamation lock protocol in `runtime_cache_reclamation.rs`, and the `posix` platform alias for `waitid`/`WNOWAIT` and `flock`.

**Does not implement:** the pathname-versus-anchor threading findings (BSA-F1, BND-F2/S1, CAP-F1) that belong to later waves; the network-authority narrowing (BSA-S1); the durable-detail redaction boundary (BCAT-S1); recursive Nix `include` parsing, which the author has explicitly ruled out in favour of a typed refusal.

## 1. Verification pass (adversarial, before any fix)

- [x] Confirm each of the 15 findings against THIS tree (1924eef), not the lower branches they were reported against; record rejections with evidence.

## 2. Red tests — name acquisition

- [x] Test: a post-exchange identity-read failure reports the completed acquisition (staged name + placeholder), not a clean refusal (BSA-F2).
- [x] Test: the `Unsupported` fallback captures the occupant identity before the rename and reports ambiguity when the private name does not carry it afterwards (BCAT-F1).
- [x] Decide and test the `Mutations::remove` seam: either the protocol's removals route through it or the method and its documentation are narrowed (BND-M1). _(rejected: `Mutations::remove` is live at `publish.rs:2071`, `publish_mutation.rs:232` and `publish_mutation.rs:1776`; the trait doc's "apply and its rollback" is the publish transition, and `vacate` already documents why the private placeholder bookkeeping stays outside the seam. The seam did gain `identity`, whose refusal the acquisition now has to survive.)

## 3. Red tests — publish rollback and directory listing

- [x] Test: `Ancestry::unwind` leaves a concurrently replaced ancestor directory in place and reports ambiguity (PUB-S1).
- [x] Test: two consecutive `Directory::entry_names()` calls on one held `Directory` return identical results (BCAT-M1). _(rejected: the specimen is green against the unmodified reader. `nix::dir::Iter`'s `Drop` calls `rewinddir`, which resets the offset the duplicate shares with the held descriptor, so the second listing starts at the beginning. The specimen is kept, because the invariant was previously resting on a dependency's habit rather than on anything stated here.)
- [x] Test: `preserve_directory_of` keeps canonical ordering after the parent-to-children index replaces the rescan (PUB-M1).

## 4. Red tests — reclamation and blob-cache holds

- [x] Test: a refused reclamation lock stages nothing and surfaces a typed `ReclamationError` (HRSR-F1/M1, PML-F1/M1/S1, RUN-M1).
- [x] Test: `BlobCache::held` re-verifies corruption under the shared hold and does not delete a blob a locked `store` just replaced; `open`'s sweep runs under the hold (RUN-M2).

## 5. Red tests — provider attestation, store paths, transport

- [x] Test: an unreadable-but-existing configuration file, and an unreadable conf.d directory, each produce a typed refusal naming the file; a genuinely absent file still proceeds (HRSR-S1).
- [x] Test: `include` and `!include` lines produce a typed unattestable-configuration refusal naming the directive and file; a commented-out `include` does not (HRSR-S2/F2, RUN-S1).
- [x] Test: a symlinked closure member or a symlinked `bin` is refused with a typed refusal, using the scripted fixture store (RUN-S2).
- [x] Test: `AttemptOutcome::validate` rejects exited/signalled details outside `i32` and negative `timed_out` values (BCAT-F2).
- [x] Test: `CaptureRecord::decode` rejects a non-tree digest domain for `tree`; sweep sibling record decoders for the same omission (CAT-F1).
- [x] Test: `ProjectAnchor::read` rejects `..`, separators, absolute paths, and the empty name (CAP-S1).
- [x] Test: a `setsid` descendant holding stdout — `invoke` returns within the grace bound with the child's real status; the group minus the escapee is dead; the test never waits on the escapee (HRP-S2/F1/F2).

## 6. Implementation

- [x] Name acquisition: post-exchange error handling, fallback identity capture, seam decision.
- [x] Publish: ancestor identity recording and proof-gated unwind; parent-to-children projection index.
- [x] Anchored walk: independent open file description per listing; single-component name validation.
- [x] Reclamation and blob cache: typed lock propagation; hold-covered sweep and re-verified corrupt-entry removal.
- [x] Provider: fail-closed configuration reading, include refusal, no-follow store-path validation.
- [x] Transport redesign: join-free reader shutdown over a shared buffer; `waitid(WNOWAIT)` peek so the group is signalled while the leader is still a zombie, then reap.
- [x] Docs: update `BUILD_ISOLATION_SETTING`/attestation documentation for the include refusal; rewrite the `DEFERRED.md` group-escape entry as completed.

## 7. Validation

- [x] `bash scripts/dylint.sh` to completion.
- [x] `bash scripts/check.sh` to completion: architecture checks, formatting, pedantic Clippy denied, full workspace tests, and the coverage gate (100% lines and functions, documented region threshold), plus the duplication ratchet.
- [x] If any existing test needed adjustment, prove the final gate with two consecutive green full runs.
- [x] `cargo clean` and snapshot.

# Plan: PR #67 round-2 and PR #69 review fixes — engine-private destructive anchoring, leaf identity, and Publish ambiguity

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Close the check-then-act seams that remain in the engine-private destructive path. The runtime-cache reclamation root is opened through an ordinary pathname resolution, so a symbolic link standing where the engine-private cache root should be anchors every later rename and removal inside a directory the engine never chose; the anchor becomes a parent-anchored, no-follow final component instead. Beneath that anchor, the sameness predicate a destructive confirmation uses becomes kind-aware: a directory's change time legitimately moves while a walk empties it, but a file's or symlink's does not, so a leaf confirmation consults the recorded change time and an inode-reused impostor is refused rather than deleted. Reclamation carries the identity it assessed all the way to the rename and to the removal, so a leaf swapped in after assessment is retained and reported instead of staged. Beside that, the Nix provider stops trusting the account configuration for the one setting that decides realization isolation, and the awaken CLI stops reporting an unrecorded Publish mutation as a failure that changed nothing.

**Consumes:** `docs/waking-host-filesystem-boundary.md`, `docs/boundary-summon-semantics.md`, `docs/effect-ambiguity-and-retry-semantics.md`, `docs/execution-sandbox-isolation.md`, `docs/payload-release-and-cremation-semantics.md`, and the descriptor-anchored walk this branch already carries.

**Does not implement:** any change to the generic caller-named boundary-walk anchors (`capture_walk`, `publish`, `capture`), whose ordinary resolution of the caller's own named root is a documented decision; any new reclamation policy, disposition, or report vocabulary; any Nix option beyond the one that decides build isolation.

## 0. Merge the down-stack fix waves

- [x] Merge `origin/agent/merge-force-publish` and resolve the `anchored_walk.rs` conflict preserving both intents.
- [x] Build the workspace and run the `giwri-engine` suite before starting fixes.

## 1. Tests first (red)

- [x] `anchored_walk.rs`: a file removed and recreated at the same name with the same inode is refused by the leaf confirmation, while a directory whose change time moved during its own emptying is still confirmed.
- [x] `runtime_cache_reclamation.rs`: a cache root replaced by a symbolic link to a victim directory reclaims nothing and leaves the victim untouched.
- [x] `runtime_cache_reclamation.rs`: an assessed leaf replaced between assessment and staging is retained and reported, not staged.
- [x] `runtime_cache_reclamation.rs`: an abandoned staging entry whose identity no longer matches is reported rather than removed.
- [x] `hermetic_store_resolution.rs`: the realization invocation states the isolation setting itself.
- [x] `awaken_command.rs`: an unrecorded Publish mutation terminalizes `publish_ambiguous`, carries its established paths, and names the recording reason; every other Publish failure keeps `execution_failed`.

## 2. The engine-private destructive anchor (HRP-F1)

- [x] Add an `AnchoredDirectory` constructor that opens the parent and descends the final component with a no-follow directory open, and use it for the reclamation cache root.
- [x] Document at both sites why a caller-named boundary anchor and an engine-private destructive anchor answer this question differently.

## 3. The leaf identity predicate (DACR-S1, HRP-F2, DACR-M1)

- [x] Add a leaf-specific sameness predicate that includes the recorded change time, keep the object-only predicate where directory mutation is legitimate, and dispatch by kind in the pre-removal confirmation.
- [x] Restate the `changed` field's documentation to say exactly where it is and is not consulted.

## 4. Identity-checked staging and removal (DACR-F1)

- [x] Carry the assessed `NodeIdentity` in `HeldEntry`, confirm it immediately before the staging rename, and confirm it again before every removal.
- [x] Retain and report an entry whose identity no longer matches rather than staging or removing it.

## 5. Realization isolation (HRP-S1)

- [x] State the isolation setting on the realization command line, where it outranks every configuration file, and document what the module still trusts the account configuration for and what that costs.

## 6. Unrecorded Publish mutation (BSD-F1)

- [x] Branch the awaken Publish error arm on the unrecorded outcome, terminalize `publish_ambiguous`, and carry the established paths and the recording reason.

## 7. Documentation links (DACT-M1, FPRM-M3)

- [x] Verify the linked decision record against the tree and reconcile the index.

## 8. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh`

# Plan: Descriptor-anchor runtime cache reclamation

**Date:** 2026-09-03
**Status:** In Progress
**Scope:** Route runtime-cache reclamation scanning, staging, restoration, deletion, and freshness observations through the existing descriptor-anchored walk, preventing parent-component symlink swaps without changing reclamation policy.
**Does not implement:** Changes to reclamation eligibility, grouping, hold/release semantics, registry behavior, or cache layout.

## 1. Red tests and anchored primitive extension

- [x] Add focused anchored-walk coverage for the fd-relative operations reclamation requires, including no-follow recursive deletion.
- [x] Add a reclamation race test using the injected staging seam: swap a sweep parent after staging and prove removal refuses without touching an external sentinel.

## 2. Descriptor-anchored reclamation

- [x] Extend the canonical anchored-walk primitive for relative rename, listing, timestamps, and recursive removal while preserving no-follow identity checks.
- [x] Replace reclamation's path-based sweeping, staging/rollback, removal, and freshness checks with held descriptor operations.
- [x] Preserve and verify existing reclamation reports and rollback behavior.

## 3. Validation and delivery

- [x] Run formatting and the required dylint and aggregate checks; address failures and confirm coverage thresholds.
- [ ] Create logical signed-off commits, clean only this worktree's Cargo artifacts, push the branch, and open the requested draft PR.

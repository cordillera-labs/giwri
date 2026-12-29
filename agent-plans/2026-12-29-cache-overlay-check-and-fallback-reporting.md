# Plan: Accept a default nofollow cache overlay, and report every unpublished cache

**Date:** 2026-12-29
**Status:** Complete
**Scope:** The sandbox helper's cache-overlay read-back rule, one optional `WakingResult` member stating which caches an attempt did not publish, and how `invoke` and `report` show it.
**Consumes:** `agent-plans/2026-12-08-reusable-cache-mount-binding.md`, whose read-back rule and "local diagnostic" provenance rule this amends.
**Does not implement:** a seccomp filter; recording which generation a Waking mounted; changing when a cache falls back or publishes; `why` output.

## Problem

1. overlayfs omits `redirect_dir` from mountinfo when it equals the module's own default. Where `redirect_dir=N` and `redirect_always_follow=N`, that default is `nofollow`, so a correct mount does not list it. The helper then refuses the mount, and caches never work on such a host.
2. A cache that ran empty is mentioned only at the end of `invoke`'s summary line. It is not recorded, so `report` cannot say it at all.

## Measurement (2026-12-29, Linux 6.18.44)

Every combination of the module's `redirect_dir` and `redirect_always_follow` was tried with `userxattr`:

- `redirect_dir=on`, `redirect_dir=follow` and `metacopy=on` are refused under all four.
- `redirect_dir=nofollow` always mounts. It is listed under three, and omitted only when both parameters are `N`.
- A mount given no redirect option at all is `nofollow` too.

So a mount that lists `userxattr` can only be `nofollow`.

## Decisions

- **Read-back rule.** The mount must list `userxattr`. A listed `redirect_dir` must be `nofollow`; an omitted one is accepted. `metacopy=on` and `index=on` stay refused.
- **Record.** `WakingResult` gains an optional `unpublished_caches` array of `{cache, detail, reason}`, where `reason` is `fallback`, `discarded` or `miss`. It is absent when every cache published or none was bound, so every earlier body, and every body of an attempt without such a cache, keeps its bytes. It is a fact about the attempt, not about cache contents, and decides nothing.
- **`invoke`.** Each unpublished cache gets its own `warning:` line under the summary.
- **`report`.** The run tree shows a line beneath the Activation, the `--json` answer lists them per branch, and the runtime overlay carries them on the Activation.

## Step 1: Tests first

- [x] Read-back rule: omitted and listed `nofollow` accepted; missing `userxattr`, another redirect mode, `metacopy=on` and `index=on` refused.
- [x] Kernel test: a renamed lower directory is copied whole into `upper/`, which shows `nofollow` by behavior whatever mountinfo lists.
- [x] Record: round trip, absent member, and refusal of malformed members.
- [x] CLI: `invoke` warning lines; the tree, `--json` and the overlay each naming every attempt's caches.

## Step 2: Implementation

- [x] Read-back rule in the sandbox library, used by the helper.
- [x] `unpublished_caches` written, validated and projected.
- [x] `invoke`, `report` and overlay rendering.

## Step 3: Documentation

- [x] Storage semantics, persistence freeze requirements, and the amended cache plan.

## Step 4: Validation

- [x] Kernel-isolation cache tests pass on a host that omits `redirect_dir`, and a real sandboxed cache Ritual is cold and then warm.
- [x] Architecture checks, formatting, pedantic Clippy, workspace tests and the coverage gate. One kernel-isolation test, `criterion_4_a_read_only_scope_on_a_nosuid_nodev_mount_is_staged`, cannot run in the validating container, whose `/dev/shm` lacks `nosuid,nodev`; it failed there before this change too.

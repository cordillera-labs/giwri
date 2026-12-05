# Plan: Project-declared Nix environments and an opt-in project-local Nix store

**Date:** 2026-12-04
**Status:** Not Started
**Shelved:** 2026-12-04. Follows `agent-plans/2026-12-04-nix-runtime-definitions.md` (slice A), which serves Rituals whose environment is their own. **Brings it back:** a real Nix dev-workflow Ritual (one whose environment is the subject project's own) or a host that has no system-wide Nix.
**Scope:** Two independent parts.
- **Part 1:** a Ritual may run a Summon in the environment *the project it is working on* declares: the project's own `flake.nix` output or devShell, evaluated from the project tree GIWRI already captured. The environment is thus part of the run's input, not of the Ritual's definition, and a Ritual that floats between projects runs in each project's own environment.
- **Part 2:** an opt-in Nix chroot store under `.giwri/`, configured in `giwri.toml`.

**Consumes:** slice A's `provider_input`, refusal pieces and feature-flag handling; `docs/boundary-summon-semantics.md` (instance-admission Capture); `docs/runtime-environment-and-secret-semantics.md`.
**Does not implement:**
- **Ritual-carried local flakes,** a sandbox flake developed beside one Ritual. Owner, 2026-12-04: omitted. It is meta-development that can always climb another abstraction level, and a pinned remote flake serves it.
- **A `./…` installable resolved against the project root.** It is refused or removed (see 1.1), because in a Ritual that floats between projects it silently names a different flake per project under one definition identity.
- **Shipping or downloading Nix, and Nix GC.**

## 1. Design (owner decisions 2026-12-04 marked; the rest proposed)

### 1.1 Why the `./` form goes

A `./runtime#toolchain` in Ritual text is ambiguous between the Ritual's own sandbox (omitted, above) and the project's environment (Part 1). It also resolves through Nix's git semantics:
- untracked files are invisible;
- the whole repository is copied to the store;
- dirty trees warn.

The form is removed, which is a breaking change: the Ritual domain moves to the next minor and `giwri_schema` moves with it (#178). It is replaced by Part 1's explicit spelling. Owner question: remove it in slice A already, since it is already a trap, or here.

### 1.2 Part 1: project-declared environments (owner: useful but tricky)

- **Spelling (proposed):** `source = { nix = { from = "capture", attr = "<flake output attribute>" } }`. It says "evaluate this attribute of the flake at the root of the captured project tree". Whether a sub-path is allowed is an open question.
- **Evaluation:** GIWRI evaluates the flake from the instance's admitted Capture tree, materialized engine-private and passed to Nix as `path:` with `--no-update-lock-file`. It never uses the working tree, so no git semantics apply. No separate snapshot is taken: the Capture already is one.
- **Identity:** definition identity is the authored text, which states that the environment comes from the subject. Each result records the captured flake subtree's digest as `provider_input`. Two projects therefore share a definition and differ, visibly, by input. That is the honest statement of "this Ritual uses each project's environment".
- **The tricky part, settled by Step 0:**
  - A devShell is not a package. `nix develop` exposes environment variables and a shell hook, not a `bin` to put on `PATH`.
  - Options:
    - accept only package-like outputs (`packages.<system>.<name>`, a `buildEnv`) at first;
    - derive a userspace and environment from `nix print-dev-env --json`;
    - require projects to expose a dedicated output.
  - Step 0 measures what `print-dev-env` gives for a real Rust devShell, and whether it can be honoured without running the shell hook (arbitrary code).

### 1.3 Part 2: project store (owner: opt-in, in `giwri.toml`)

- **Spelling:** `[nix] store = "system" | "project"` in `giwri.toml`, defaulting to `"system"`. It is an additive table, so no version bump.
- **Identity:** excluded from every identity and from the reuse key, because one definition reproduces the same outputs in either store. It is recorded as a provenance fact.
- **Projection:** each closure member's physical path under `.giwri/nix/` is projected at its logical `/nix/store/…` path.
- **Unsandboxed runs:** refused with `nix_store_unprojected`, because nothing can project those paths there.

## 2. Checklist (outline, to be expanded when unshelved)

- [ ] 0 Measure (pre-implementation):
  - what `nix print-dev-env --json` yields for a Rust devShell;
  - that `path:` of a materialized tree ignores git;
  - that `--no-update-lock-file` refuses an unlocked flake;
  - that a chroot store substitutes and builds unprivileged, roots out-links, prints logical paths, and gives the same output path as the system store.
- [ ] 1 Tests first:
  - the `from = "capture"` spelling and its refusals;
  - evaluation from the captured tree, not the working tree, including an untracked edit;
  - `provider_input` per project;
  - the `./` refusal;
  - store identity exclusion;
  - projection;
  - the unsandboxed refusal.
- [ ] 2 Part 1 implementation and doc amendments (`authored-surface-schema.md`, runtime-environment §4).
- [ ] 3 Part 2 implementation.
- [ ] 4 Validation:
  - an end-to-end Ritual in two projects with different flakes, each running its own environment;
  - `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`, dylint, portable-check;
  - `cargo clean`.

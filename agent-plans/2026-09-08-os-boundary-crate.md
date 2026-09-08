# Plan: a crate that owns the operating-system boundary

**Date:** 2026-09-08
**Status:** Not Started
**Scope:** GIWRI acquires one crate whose subject is touching the operating system correctly. It owns the *mechanism* of the short process lifecycle — a child that leads its own group when its backend wants one, a start that waits out a transient `ETXTBSY`, and an end that reaches everything the child started without signalling a reaped identifier — and later the filesystem mechanisms that carry the same kind of rule. Every production execution of a `std::process::Command` moves behind it, the parallel copies in the engine are deleted, and a type-aware dylint lint refuses a `Command` started anywhere else. The crate is Linux-gated, so nothing it needs reaches the portable types.
**Consumes:** `crates/giwri-sandbox/src/supervision.rs` (`spawn_past_transient_busy`, `BUSY_ATTEMPTS`, `BUSY_INTERVAL`, `Supervised::terminate_group`, `StreamDrain::settle`), `crates/giwri-engine/src/hermetic_store_tooling.rs` (`spawn_through_busy`, `BUSY_GRACE`, `terminate_group`), `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs`, `crates/giwri-engine/src/git_provenance.rs`, `lints/giwri_lints/src/lib.rs`, `scripts/dylint.sh`, `scripts/portable-check.sh`, `docs/engineering-rules.md`, `docs/execution-sandbox-isolation.md`.
**Supersedes:** an earlier draft that proposed putting these mechanisms in the base types crate. One round of adversarial review refuted its central premise — `giwri-sandbox` does not depend on that crate at all, and the crate's worth is precisely that it has no dependencies and no I/O — along with twelve other findings. That draft was abandoned rather than patched; every finding it drew is folded in here, and the branch `plans/command-primitives` holds it and its review for provenance.
**Depends on:** the crate renames on `refactor/crate-names` (`giwri-core` → `giwri-domain`, `giwri-exec` → `giwri-engine`). This plan uses the new names throughout.
**Unblocks:** a home for the filesystem mechanisms that keep producing the same class of defect, and for any later launch-time property — a cgroup applied at spawn, a descriptor sweep before exec, an audit record of what the engine started — as one edit rather than a search for every call site.
**Does not implement:** the filesystem slice. This plan lands the crate and moves the process mechanisms into it; which filesystem invariants follow, and in what order, is the next plan. No change to `Command` *construction* — callers keep their own argv, environment, streams and `pre_exec`, because a sandbox stage's namespace plumbing is not this crate's business. No change to *when* a group is ended: every ceiling, deadline and backstop keeps its own policy. No renaming of `giwri-store`'s or the engine's existing filesystem code.

## Why

GIWRI has no crate whose subject is the operating system, and the shape of the codebase says so. Filesystem call density runs opposite to the crate names: roughly 924 calls in the engine, 248 in the CLI, 132 in the sandbox, and 40 in `giwri-store` — the crate whose own doc calls it "the durable substrate everything else in GIWRI eventually rests on".

The defects follow the gap. Five, each found separately and fixed where it was found:

- a FIFO opened without close-on-exec;
- the stage-1 helper refusing a payload with `ETXTBSY` because the wait-out it needed was private to another crate, while the engine's own tooling had grown a second copy of that wait-out;
- a `SIGKILL` addressed to a process group derived from an identifier `try_wait` had already reaped, which the kernel is free to have reused;
- an inherited `GIT_INDEX_FILE` letting a hook's witness harnesses write into the developer's real index, in a linked worktree, while reporting success;
- a bind-mount whose source could be replaced between the check and the mount.

Every one of them is the same kind of mistake: a syscall used without the rule that makes it safe here. They are not related by subsystem — they are related by being at the boundary. Five instances is a missing module, not a run of bad luck.

Process and filesystem belong in one crate rather than two, because the boundary does not divide there. A close-on-exec flag on a FIFO is both; an inherited index descriptor is both; `ETXTBSY` is a *write descriptor* making an *exec* fail. Splitting them re-creates the seam that let those through.

The crate owns mechanism and not policy. What a tree means belongs to the store; when a ceiling fires belongs to the engine and the sandbox; how to touch the operating system without losing belongs here.

It cannot be `giwri-domain`. That crate's worth is that it has no dependencies and no I/O, which is what lets `scripts/portable-check.sh` cross-compile the chain that reaches it; `nix` and `std::process` would end both properties. The name it replaced — `core` — is what made that mistake attractive in the first place.

## Non-goals

- Not a general process-management layer. The crate owns a child's start and its end, and nothing between them: no waiting, no reaping, no stream draining, no ceiling.
- Not universal group leadership. `docs/execution-sandbox-isolation.md` records that the two backends end a Waking by two different mechanisms on purpose — `kill(-1)` from the namespace's PID 1 on the sandboxed path, `kill(-pgid)` on the unsandboxed one — and that whether a group is the whole Waking is a property of the recorded `SandboxKind`. Leadership is therefore a stated choice at each call, never a property of starting.
- Not a rules-check rule. Matching `.spawn()`, `.status()` and `.output()` by name would fire on domain types that legitimately use those words, and the repository keeps a type-aware lint tier for exactly this.
- Not the routing-to-`Stdio` mapping. The sandbox helper and the unsandboxed backend each convert an `OutputRouting`/`InputRouting` for themselves, which is real duplication carrying no marker — but those are sandbox types with sandbox meanings, so their one home is `giwri-sandbox`. Separate change.
- Not `std::process::id`. Five production sites call it, and every one is minting a staging or incoming name stamped with its writer's identity, which publish then parses and reads as a liveness claim. The invariant there is the name scheme and what a dead writer's residue means, not the call that supplies a number. It belongs with the store and publish semantics.

## Implementation checklist

### 1. Tests for the mechanisms, before they exist

- [ ] A child whose executable is held open for writing, released part-way through the wait, starts and runs.
- [ ] A child whose executable is held open for the whole wait is refused with the kernel's own `ExecutableFileBusy`, not renamed into another fault and not waited on forever.
- [ ] A start that fails for any other reason — an executable that is not there — is returned unchanged and immediately, without spending the busy budget.
- [ ] The same three properties for the output-collecting entry point, which runs a command to completion rather than handing back a child.
- [ ] A child asked to lead its own group does; one not asked to stays in its parent's, so that a caller which must remain in the group its own supervisor signals is not moved out of it.
- [ ] Ending a group reaches a descendant the child forked away and left running.
- [ ] Ending a group whose last member has already gone is not a failure.
- [ ] Ending a group is refused, or is statically unreachable, when the child has already been reaped — the defect that the two existing copies disagree about.
- [ ] Place every one of these as a `#[cfg(test)]` unit test inside the crate's own source, because the coverage gate measures `--lib` only and would count nothing under a `tests/` directory while reporting the module as uncovered.
- [ ] Add whatever dev-dependency the scratch-executable fixtures need, or state the mechanism that avoids one.
- [ ] Confirm the new tests fail against the empty crate, then write it.

### 2. The crate

- [ ] Create the crate, Linux-gated, depending on nothing above it. Its module doc states the subject: touching the operating system correctly, mechanism and not policy.
- [ ] One busy budget with one stated rationale: the window is the setup a holder can plausibly be part-way through — a stage that unshares namespaces, mounts a view and pivots into it — not the length of a scheduling hiccup. Record which of the two existing budgets it takes and why; they differ five-fold today, and the wider one is the one the rationale supports.
- [ ] One entry point per execution verb the workspace actually uses, each named for its intent, each documenting its `# Errors` as the underlying errno unchanged. Add no entry point that has no caller: the coverage gate requires every function to be exercised.
- [ ] Group leadership is a parameter of starting, not an assumption of it.
- [ ] The group end carries its precondition structurally rather than in prose — a token minted at spawn that borrows the unreaped child, or an exit question the caller asks without reaping. A signature that accepts a bare child invites the reaped-identifier defect at every future call site.

### 3. Every caller through it

- [ ] `giwri-sandbox/src/supervision.rs`: delete the local wait-out and its constants; the start, the ceiling kill and the backstop kill call the crate. When a group is ended stays here; how it is ended does not.
- [ ] `giwri-sandbox/src/supervision.rs`: `StreamDrain::settle` signals a group derived from an identifier its caller reaped with `try_wait`. Fix it as part of moving it, and keep a test that fails against the old ordering.
- [ ] `giwri-sandbox/src/bin/giwri-sandbox-helper.rs`: the payload launch calls the crate, without asking for group leadership — inside the PID namespace the helper ends the Waking with `kill(-1)`, and a group is not the mechanism there.
- [ ] `giwri-sandbox/src/bin/giwri-sandbox-helper.rs`: the stage-1 to stage-2 re-exec calls the crate, without asking for group leadership — stage 2 must stay in the group the engine's ceiling signals.
- [ ] `giwri-engine/src/hermetic_store_tooling.rs`: delete `spawn_through_busy`, `BUSY_GRACE` and `terminate_group`; the tooling launch and its deadline kill call the crate. Keep the existing grace and escaped-descendant tests.
- [ ] `giwri-engine/src/git_provenance.rs`: the provenance command calls the output-collecting entry point, which takes no group.
- [ ] Confirm no production execution of a `Command`, no `process_group` call, and no group signal remains outside the crate, and that each remaining `kill` to a negative identifier is either the crate's or a documented non-group case.
- [ ] Re-record the duplication baseline, which falls when the parallel copies go.

### 4. The lint

- [ ] Add a lint firing on a method call whose receiver is a `std::process::Command` and whose method starts the process, anywhere outside the crate. Resolve the receiver by type, so a domain type with a `status` or `output` method is untouched.
- [ ] Decide and state what happens in test targets. The gate runs `--all-targets` and the lints are `Deny`, and roughly twenty test call sites start a `Command` deliberately — some of them, such as a capability probe running `/bin/true`, must not route through the crate. Either exempt test targets in the lint or annotate each site with the sanctioned form, and say which mechanism and why.
- [ ] Add the `process_group` leg: a `process_group` call on a `Command` outside the crate. This one is type-anchored like the first.
- [ ] Do not lint "a signal to a negated identifier" as a syntactic pattern. It is not type information, it is evaded by binding the negation to a local, and the helper's `kill(-1)` inside the PID namespace is a production counter-example that is not a group kill at all. If the signal leg is wanted, express it as the type-anchored rule that every `kill` outside the crate is a violation, and enumerate that call as a sanctioned exception beside its justification.
- [ ] Give each lint a message naming what to call instead, so the diagnostic is the instruction.
- [ ] Test the lints as the library's existing ones are tested, covering a violation, a call inside the crate itself, and a domain type whose method shares a name with an execution verb. State the mechanism the in-crate fixture uses to exercise the location exemption, since every existing lint's exemption case is the attribute form rather than a location rule.

### 5. Documentation

- [ ] `docs/engineering-rules.md`: record where the boundary lives and what the lint keeps true, alongside the repository's other one-home rules, and why this is a lint rather than a ratchet or a review habit — the invariant was documented in prose and re-implemented twice anyway, in forms no textual clone detector could match.
- [ ] `docs/execution-sandbox-isolation.md`: state that the per-backend end mechanism is now expressed as a choice the shared primitive takes, so the document and the code say the same thing.

### 6. Validation

- [ ] `scripts/check.sh` green, in full rather than by enumerated stage.
- [ ] `scripts/portable-check.sh` green — the crate is Linux-gated precisely so this keeps working, and it is the gate most likely to catch a mistake in that gating.
- [ ] `scripts/dylint.sh` green, and observed to fail on each call site this plan migrated, reintroduced one at a time and reverted. A lint that recognizes a toy violation and not the shapes the workspace actually had would pass its own tests while guarding nothing.
- [ ] Long runs launched detached, and `cargo clean` in the worktree once the revision is recorded.

## Review history

_(No review rounds yet. Rounds are recorded here, and only here, so that this section can be removed mechanically without touching the plan above.)_

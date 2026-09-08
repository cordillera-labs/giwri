# Plan: one home for starting a process, and a lint that keeps it the only one

**Date:** 2026-09-07
**Status:** Not Started
**Scope:** Running a child process becomes a GIWRI primitive with one implementation in `giwri-core`, rather than a `std` call each crate makes for itself. The primitive is the whole short lifecycle GIWRI depends on — a child that leads its own process group, a start that waits out a transient `ETXTBSY`, and an end that reaches everything the child started — because all three are already implemented twice and can drift apart independently. Every production execution of a `std::process::Command` moves behind that module, `giwri-exec`'s parallel copies are deleted in favour of it, and a type-aware dylint lint refuses a `Command` started anywhere else, so the next author cannot re-implement any leg of it without the gate saying so.
**Consumes:** `crates/giwri-sandbox/src/supervision.rs` (`spawn_past_transient_busy`, `BUSY_ATTEMPTS`, `BUSY_INTERVAL`, `process_group(0)`, the negated-group `SIGKILL`), `crates/giwri-exec/src/hermetic_store_tooling.rs` (`spawn_through_busy`, `BUSY_GRACE`, `process_group(0)`, `terminate_group`), `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs`, `crates/giwri-exec/src/git_provenance.rs`, `lints/giwri_lints/src/lib.rs`, `scripts/dylint.sh`, `docs/engineering-rules.md`.
**Unblocks:** Any later launch-time property — a cgroup or ceiling applied at spawn, a descriptor sweep before exec, an audit record of what the engine started — becomes one edit in one module instead of a search for every call site.
**Does not implement:** No change to *when* a group is ended. The primitive owns the mechanism — leading a group, and signalling the whole of it — while every ceiling, deadline and backstop that decides the moment stays with its own caller. No change to `Command` *construction*. Callers keep building their own command with their own argv, environment, streams and `pre_exec`, because a sandbox stage's namespace plumbing is not core's business. No change to supervision (ceilings, process groups, stream draining), to the sandbox helper protocol, or to what any caller does with the child once it is running.

## Why

`ETXTBSY` at exec is a race, not a fault: the engine writes an executable into an execution view, and a process that forked while that write was open holds an inherited descriptor to it until its own exec clears the close-on-exec flag. Refusing there fails a Waking that nothing is wrong with.

The repository already knew this. `supervision.rs` carries the mitigation and says, in its own words, that it sits in a shared primitive "rather than at either call site" because "a mitigation at one call site would leave the others exposed". That reasoning was right and it did not hold:

- `giwri-exec/src/hermetic_store_tooling.rs` grew a **second implementation**, `spawn_through_busy`, with its own constant and a deadline loop instead of an attempt count.
- `giwri-sandbox/src/bin/giwri-sandbox-helper.rs` started the payload with a bare `.spawn()` and reported the race as `SpawnFailed`. That is the exec of a *just-materialized* image — the site most exposed to this, and the one CI sampled as a flaky conformance failure.

The wait-out turned out to be one leg of a three-legged duplication. `supervision.rs` and `hermetic_store_tooling.rs` each make their child a process-group leader with `process_group(0)`, and each end that group by signalling the negated group identifier with `SIGKILL` — the same mechanism, written twice, in two crates. GIWRI's requirement that ending a Waking ends everything it started is a semantic law of the engine, not a detail of either caller, and two copies of it can gain an escalation, a grace, or a different signal on one side only. Centralizing the start without the group and the end would leave two thirds of the same drift in place.

The two implementations agreed on half a second only by coincidence, and only after the sandbox side was widened; before that they disagreed by a factor of five. Both also justified their budget with the same wrong claim — that the window is "microseconds", as it would be for a bare `fork`/`exec` pair — when the descriptor's holder may be a sandbox stage that unshares namespaces, mounts a view and pivots into it before reaching its own exec.

A convention that states itself plainly in a doc comment and is then violated twice is evidence for a gate. The duplication ratchet cannot supply it: the two implementations are in different crates with different loop shapes, so they are semantically identical and textually unalike, which is precisely what a clone detector does not see.

## Non-goals

- Not a general process-management layer. The module owns a child's start and its end, and nothing between them: no waiting, no reaping, no stream draining, no ceiling.
- Not a new crate. `giwri-core` is the base every other crate already depends on; a crate for one module would be a scaling answer to a present-scale question.
- Not a rules-check rule. Matching `.spawn()`, `.status()` and `.output()` by name would fire on any domain type that happens to use those words, and the repository has a type-aware lint tier for exactly this.
- Not a change to the dylint gate's placement. It runs in CI and not in `scripts/check.sh`, which stays true here.
- Not the routing-to-`Stdio` mapping. `giwri-sandbox`'s helper and its unsandboxed backend each turn an `OutputRouting`/`InputRouting` into a `Stdio` for themselves, which is a real duplication and carries no marker — but those are sandbox types with sandbox meanings, so its one home is `giwri-sandbox`, not the base crate. It is a separate change.
- Not `std::process::id`. Four production sites call it, and every one of them is minting a staging or incoming name stamped with its writer's identity, which `publish` then parses and reads as a liveness claim. The invariant there is the name scheme and what a dead writer's residue means, not the call that supplies a number; centralizing the call would move a syscall and leave the contract exactly as scattered. It belongs with the store and publish semantics, and is a separate question.

## Implementation checklist

### 1. Tests for the primitive, before it exists

- [ ] `giwri-core`: a test that a child whose executable is held open for writing, and released part-way through the wait, starts and runs — the race the primitive exists for.
- [ ] `giwri-core`: a test that a child whose executable is held open for the whole wait is refused with the kernel's own `ExecutableFileBusy`, not renamed into another fault and not waited on forever.
- [ ] `giwri-core`: a test that a spawn failing for any other reason — an executable that is not there — is returned unchanged and immediately, without spending the busy budget.
- [ ] `giwri-core`: the same three properties for the output-collecting entry point, which runs a command to completion rather than handing back a child.
- [ ] `giwri-core`: a test that a child started through the primitive leads its own process group, so that a descendant which outlives it is still addressable.
- [ ] `giwri-core`: a test that ending a child's group reaches a descendant the child forked away and left running, and that a group whose last member has already gone is not a failure.
- [ ] Confirm the new tests fail against the empty module, then write the module.

### 2. The module

- [ ] Add `crates/giwri-core/src/process.rs`: GIWRI's one way to start a process, with a module doc stating that every production execution of a `Command` goes through it and why.
- [ ] Move `BUSY_ATTEMPTS` and `BUSY_INTERVAL` here as one pair, carrying the corrected rationale: the window is the setup a holder can plausibly be part-way through, not the length of a scheduling hiccup.
- [ ] Make group leadership part of starting rather than a step each caller remembers: a child started through this module leads its own group, so no caller can acquire a payload it cannot fully end.
- [ ] Give the group's end one implementation, addressed to the negated group identifier, with a last member that has already gone treated as the ordinary race it is rather than a fault.
- [ ] Expose one entry point per execution verb the workspace actually uses, each named for its intent and each documenting its `# Errors` as the underlying errno unchanged. Add no entry point that has no caller — an unexercised function fails the coverage gate and states a capability nobody wanted.
- [ ] Export the module from `giwri-core`'s root.

### 3. Every caller through it

- [ ] `giwri-sandbox/src/supervision.rs`: delete the local wait-out and its constants; `Supervised::start` calls core. Keep the existing behavioural tests, which now witness the shared primitive through its caller.
- [ ] `giwri-sandbox/src/bin/giwri-sandbox-helper.rs`: the payload launch calls core.
- [ ] `giwri-sandbox/src/bin/giwri-sandbox-helper.rs`: the stage-1 to stage-2 re-exec calls core. It runs `current_exe()`, which a package upgrade or a rebuilt development tree can be part-way through replacing, and a refusal there surfaces as a setup failure rather than as the race it is.
- [ ] `giwri-exec/src/hermetic_store_tooling.rs`: delete `spawn_through_busy`, `BUSY_GRACE` and `terminate_group`; the tooling launch and its deadline kill call core. Keep the existing grace and escaped-descendant tests, repointed at the shared primitive.
- [ ] `giwri-sandbox/src/supervision.rs`: the ceiling kill and the backstop kill call core's group end rather than signalling for themselves. When the group is ended stays here; how it is ended does not.
- [ ] `giwri-exec/src/git_provenance.rs`: the provenance command calls core's output-collecting entry point.
- [ ] Confirm no production execution of a `Command`, no `process_group` call and no group signal remains outside the module.

### 4. The lint

- [ ] Add a lint to `lints/giwri_lints` that fires on a method call whose receiver is a `std::process::Command` and whose method starts the process, anywhere outside `giwri-core`'s process module. Resolve the receiver by type rather than by name, so a domain type with a `status` or `output` method is untouched.
- [ ] Extend the same lint, or add its pair, to the other two legs: a `process_group` call on a `Command`, and a signal addressed to a negated process group. Each is the mechanism the module owns, and each was the leg that drifted.
- [ ] Register it in the lint pass and its `declare_lint_pass!` list.
- [ ] Give the lint a message that names the module to call instead, so the diagnostic is the instruction.
- [ ] Test the lint the way the library's existing lints are tested, covering a violation, a call inside the module itself, and a domain type whose method shares a name with an execution verb.
- [ ] Confirm the sanctioned-exception form documented in `scripts/dylint.sh` suppresses it, so a future exception is spelled in source beside its justification rather than by weakening the lint.

### 5. Documentation

- [ ] `docs/engineering-rules.md`: record the rule where the repository's other one-home rules live — starting a process has one home, the lint is what keeps it one, and an exception is an attribute beside a justification.
- [ ] State in the same place why this is a lint rather than a ratchet or a review habit: the invariant was documented, and re-implemented twice anyway, in forms no textual clone detector could match.

### 6. Validation

- [ ] `scripts/rules-check.sh`, `scripts/alias-check.test.sh`, `scripts/duplication.sh` green.
- [ ] `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings` green.
- [ ] `cargo test --workspace --all-features` green.
- [ ] `scripts/coverage.sh` green at the documented thresholds.
- [ ] `scripts/dylint.sh` green, and observed to fail on **each** call site this plan migrated, reintroduced one at a time and reverted. A lint that recognizes a toy violation and not the shapes the workspace actually had — a `&mut Command` receiver, a command built in one function and started in another — would pass its own tests while guarding nothing, which is worse than no lint at all.
- [ ] Long runs launched detached, and `cargo clean` in the worktree once the revision is recorded.

## Review history

_(No review rounds yet. Rounds are recorded here, and only here, so that this section can be removed mechanically without touching the plan above.)_

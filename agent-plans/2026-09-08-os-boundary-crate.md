# Plan: `giwri-threshold`, a crate that owns the operating-system boundary

**Date:** 2026-09-08
**Status:** Complete
**Scope:** GIWRI acquires one crate, `giwri-threshold`, whose subject is touching the operating system correctly. It owns the *mechanism* of the short process lifecycle — a child that leads its own group when its backend wants one, a start that waits out a transient `ETXTBSY`, an end that reaches everything the child started, and the non-reaping question that keeps the identifier valid long enough to address — and later the filesystem mechanisms that carry the same kind of rule. Every production execution of a `std::process::Command` moves behind it, the parallel copies in the engine and the sandbox are deleted, and a type-aware dylint lint refuses a `Command` started anywhere else. The crate is reached by `scripts/portable-check.sh`'s cross-compiled graph as a `giwri-sandbox` dependency, so it carries `nix` under `[target.'cfg(target_os = "linux")'.dependencies]` and gates its own body exactly as `giwri-sandbox` does.
**Consumes:** `crates/giwri-sandbox/src/supervision.rs` (`spawn_past_transient_busy`, `BUSY_ATTEMPTS`, `BUSY_INTERVAL`, `Supervised::terminate_group`, `StreamDrain::settle`, `exited`), `crates/giwri-engine/src/hermetic_store_tooling.rs` (`spawn_through_busy`, `BUSY_GRACE`, `terminate_group`, `exited`), `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs`, `crates/giwri-engine/src/git_provenance.rs`, `crates/giwri-sandbox/src/unsandboxed.rs` and `crates/giwri-sandbox/src/linux_namespaces.rs` (both *construct* a `Command` and reach the start through `Supervised::start`/`start_telling`; the phase-3 audit expects them to remain), `Cargo.toml` (workspace `members`), `lints/giwri_lints/src/lib.rs`, `scripts/dylint.sh`, `scripts/portable-check.sh`, `docs/engineering-rules.md`, `docs/execution-sandbox-isolation.md`.
**Unblocks:** a home for the filesystem mechanisms that keep producing the same class of defect, and for any later launch-time property — a cgroup applied at spawn, a descriptor sweep before exec, an audit record of what the engine started — as one edit rather than a search for every call site.
**Does not implement:** the filesystem slice. This plan lands the crate and moves the process mechanisms into it; which filesystem invariants follow, and in what order, is the next plan. That next plan is not free of prior art: `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md` already covers `bind_scope`'s inspect-then-mount race, is `Pending` in `DEFERRED.md`, and is evidence-first by design (measure exploitability on a real kernel before hardening). The filesystem slice **consumes** that plan rather than superseding it: the descriptor-based binding it specifies is exactly the kind of mechanism this crate should end up owning, but the measurement it demands comes first and is not this plan's to pre-empt. No change to `Command` *construction* — callers keep their own argv, environment, streams and `pre_exec`, because a sandbox stage's namespace plumbing is not this crate's business. No change to *when* a group is ended: every ceiling, deadline and backstop keeps its own policy. No renaming of `giwri-store`'s or the engine's existing filesystem code.

## Why

GIWRI has no crate whose subject is the operating system. Filesystem-call density does not distinguish these crates and is not part of this plan's case; what carries it is the defect list and the duplication table below. The defects follow the gap: five, each found separately, four fixed where they were found and one still open.

- a FIFO opened without close-on-exec (fixed, `c3c6f94`);
- the stage-1 helper refusing a payload with `ETXTBSY` because the wait-out it needed was private to another crate, while the engine's own tooling had grown a second copy of that wait-out (fixed, #92);
- a `SIGKILL` addressed to a process group derived from an identifier `try_wait` had already reaped, which the kernel is free to have reused (fixed, #95 — and see below for *how* it was fixed);
- an inherited `GIT_INDEX_FILE` letting a hook's witness harnesses write into the developer's real index, in a linked worktree, while reporting success (fixed, #89);
- a bind-mount whose source could be replaced between the check and the mount (**open**: `DEFERRED.md`, "Descriptor-based scope binding (TOCTOU)", `Status: Pending`).

Every one of them is the same kind of mistake: a syscall used without the rule that makes it safe here. They are not related by subsystem — they are related by being at the boundary. Five instances is a missing module, not a run of bad luck, and the one still open is the one nobody has a home for.

The mechanisms are already duplicated, and the duplication is growing rather than shrinking. Three pairs stand today:

| mechanism | in `giwri-sandbox` | in `giwri-engine` |
| --- | --- | --- |
| wait out a transient `ETXTBSY` | `supervision.rs:115` `spawn_past_transient_busy` | `hermetic_store_tooling.rs:805` `spawn_through_busy` |
| end everything the child started | `supervision.rs:300` `Supervised::terminate_group` **and** `supervision.rs:452`, inside `StreamDrain::settle`, which re-derives the negated group from `child.id()` rather than calling the method beside it | `hermetic_store_tooling.rs:1082` `terminate_group` |
| ask whether a child ended, without reaping | `supervision.rs:346` `exited` | `hermetic_store_tooling.rs:1055` `exited` |

The group-end row holds three implementations, not two: `giwri-sandbox` contains the mechanism twice over, once as a method on the retained pid and once inline in `settle` against a borrowed `&Child`.

The `exited` pair is hours old. It was created by #95 — the fix for the third defect in the list above — which resolved the reaped-identifier bug in `giwri-sandbox` by copying the engine's solution rather than reaching for it, because there was nowhere to reach. **The duplication ratchet did not see it.** The inference: `scripts/duplication.sh` goes red on a production clone occurrence with no `clone-accepted:` marker beside it (it also goes red on a ceiling breach, and warns on a rise against the recorded baseline); neither file carries a marker; at the pre-implementation snapshot this plan was written against, `scripts/duplication-baseline.json` still recorded `2026-09-07`; and #95 merged with the gate green. Therefore the detector did not report the pair as a clone at all. The two bodies compute the same `Pid`, build the same `WEXITED | WNOWAIT | WNOHANG`, and negate the same `matches!`; they differ only in that the engine path-qualifies through `posix::sys::wait::` where the sandbox uses imported names. That textual difference over semantic identity is precisely what a clone detector cannot be asked to catch.

This is the plan's central evidence, and it is stronger than the argument the plan was originally written with. The intervals, as measurements rather than as elapsed-time phrases that go stale by the day: the plan was authored at 00:14 on 2026-09-08 (`59f28e6`) and merged at 01:07 (`e5c76b4`, #93); the duplicate landed at 01:31 (`aa0ffd0`, #95). Twenty-four minutes after the document describing the defect class merged, a fix for that very class introduced another instance of it — written by a competent contributor, with the ratchet green.

The crate owns mechanism and not policy. What a tree means belongs to the store; when a ceiling fires belongs to the engine and the sandbox; how to touch the operating system without losing belongs here.

It cannot be `giwri-domain`. That crate carries no I/O — `std::fs`, `std::io`, `std::process` and `std::net` appear nowhere in its source — and its three dependencies are chosen so that a foreign-target `cargo check` needs no cross C toolchain (`crates/giwri-domain/Cargo.toml:22-23` selects blake3's `pure` backend off Linux, and `scripts/portable-check.sh:7` says so). `nix` and `std::process` have no non-Linux story at all; putting them there would end the property the portable check rests on. The name `giwri-domain` replaced — `core` — is what made that mistake attractive in the first place.

## Non-goals

- Not a general process-management layer. The crate owns a child's start, the non-reaping question about its end, and its group end. Nothing between them: no waiting, no reaping, no stream draining, no ceiling.
- Not universal group leadership. `docs/execution-sandbox-isolation.md:86` records that the two backends end a Waking by two different mechanisms on purpose — `kill(-1)` from the namespace's PID 1 on the sandboxed path, `kill(-pgid)` on the unsandboxed one — and that whether a group is the whole Waking is a property of the recorded `SandboxKind`. Leadership is therefore a stated choice at each call, never a property of starting.
- Not a rules-check rule. Matching `.spawn()`, `.status()` and `.output()` by name would fire on domain types that legitimately use those words — `hermetic_store_tooling.rs` has eleven `.status()` calls on `NixStatus` — and the repository keeps a type-aware lint tier for exactly this.
- Not the routing-to-`Stdio` mapping. The sandbox helper and the unsandboxed backend each convert an `OutputRouting`/`InputRouting` for themselves, which is real duplication carrying no marker — but those are sandbox types with sandbox meanings, so their one home is `giwri-sandbox`. Separate change.
- Not `std::process::id`. Five production sites call it, and every one is minting a staging or incoming name stamped with its writer's identity, which publish then parses and reads as a liveness claim. The invariant there is the name scheme and what a dead writer's residue means, not the call that supplies a number. It belongs with the store and publish semantics.

## Implementation checklist

### 1. Tests for the mechanisms, before they exist

- [x] A child whose executable is held open for writing, released part-way through the wait, starts and runs.
- [x] A child whose executable is held open for the whole wait is refused with the kernel's own `ExecutableFileBusy`, not renamed into another fault and not waited on forever.
- [x] A start that fails for any other reason — an executable that is not there — is returned unchanged and immediately, without spending the busy budget.
- [x] The same three properties for the output-collecting entry point, which runs a command to completion rather than handing back a child.
- [x] A child asked to lead its own group does; one not asked to stays in its parent's, so that a caller which must remain in the group its own supervisor signals is not moved out of it.
- [x] The non-reaping question answers "not yet" for a live child and "ended" for one that has exited, and in the second case leaves the child still addressable — the property that makes the group end safe.
- [x] Ending a group reaches a descendant the child forked away and left running.
- [x] Ending a group whose last member has already gone is not a failure.
- [x] Ending a group is refused, or is statically unreachable, when the child has already been reaped.
- [x] Place every one of these as a `#[cfg(test)]` unit test inside the crate's own source: `scripts/coverage.sh` measures `--lib` only, so a `tests/` target contributes nothing to the measured numbers while the module reports as uncovered. An integration target may be added *in addition* — never instead — when a property needs a separate process, as `crates/giwri-sandbox/tests/kernel_isolation.rs` does; `scripts/check.sh` runs those independently.
- [x] Add whatever dev-dependency the scratch-executable fixtures need, or state the mechanism that avoids one.
- [x] Confirm the new tests fail against the empty crate, then write it.

### 2. The crate

- [x] Create `crates/giwri-threshold`, add it to `Cargo.toml`'s `members`, and depend on nothing above it. Its module doc states the subject: touching the operating system correctly, mechanism and not policy.
- [x] State the crate's dependency position explicitly in its module doc: it sits beside `giwri-domain` rather than beneath it, because mechanism and vocabulary are different subjects. A reader will otherwise assume it depends on `giwri-domain`.
- [x] Gate it the way `giwri-sandbox` gates itself — `nix` under `[target.'cfg(target_os = "linux")'.dependencies]`, `#[cfg(target_os = "linux")]` on the body, and whatever non-Linux surface the dependents need to still compile. `scripts/portable-check.sh:21` cross-compiles `giwri-sandbox`, which will depend on this crate, so the crate is inside the portable graph regardless of its own `cfg`; the gating is what makes that check pass, not a reason it does not apply.
- [x] One busy budget with one stated rationale: the window is the setup a holder can plausibly be part-way through — a stage that unshares namespaces, mounts a view and pivots into it — not the length of a scheduling hiccup. Record that the two existing budgets both encode 500 ms today, by two different mechanisms (`BUSY_ATTEMPTS = 125` × `BUSY_INTERVAL = 4 ms` against `BUSY_GRACE = 500 ms`), and that they agreed only after #92 widened the sandbox side from 100 ms; the equality is recent and is not to be treated as load-bearing.
- [x] Decide, and record, whether the single budget is encoded as an attempt count times an interval or as a deadline. The two existing copies differ on this and the plan does not prefer one; a deadline survives a slow host without changing its meaning, an attempt count bounds the number of syscalls. State which property matters here.
- [x] One entry point per execution verb the workspace actually uses, each named for its intent, each documenting its `# Errors` as the underlying errno unchanged. Add no entry point that has no caller: the coverage gate requires every function to be exercised.
- [x] Group leadership is a parameter of starting, not an assumption of it. Only a leadership-requesting start returns a group-end token; a start that declines leadership returns a plain child handle that cannot name the group end at all. Without that split the crate would let the helper's stage-2 re-exec — which must stay in the group the engine's ceiling signals — name a `SIGKILL` against the engine's own group, which is the class of defect this crate exists to make unnameable.
- [x] The group end and the non-reaping question are one mechanism exposed as two calls, and the crate makes that structural rather than documentary: a token minted at spawn that borrows the unreaped child, or an exit question the caller asks without reaping, such that the group end cannot be named without one. A signature that accepts a bare child invites the reaped-identifier defect at every future call site — which is what #95 had to fix by hand.
- [x] Keep the token's trait surface minimal. `scripts/coverage.sh` admits no uncovered function, so a derived `Debug`, a `Drop`, or any trait impl the workspace never calls will fail the gate. The same caution the entry-point item states applies to the token.

### 3. Every caller through it

- [x] `giwri-sandbox/src/supervision.rs`: delete the local wait-out, its constants, and `exited`; the start, the ceiling kill, the backstop kill and the non-reaping question call the crate. When a group is ended stays here; how it is ended does not.
- [x] `giwri-sandbox/src/supervision.rs`: `wait_draining` currently keeps `StreamDrain::settle`'s precondition — an unreaped `&Child` — by ordering alone, in prose added by #95. Moving it must make that structural per phase 2, and the regression test `a_child_is_still_a_zombie_when_settle_is_asked_to_signal_its_group` must keep passing against the moved mechanism. This item is not a bug fix: the bug is already fixed on `main`.
- [x] `giwri-sandbox/src/supervision.rs`: `StreamDrain::settle` issues its own group end (`:452`) rather than calling `Supervised::terminate_group` beside it. Route it through the crate. This is the item that forces the phase-2 token to work for a caller holding only a borrowed `&Child`, which is the hardest constraint on that design.
- [x] `giwri-engine/src/hermetic_store_tooling.rs`: delete `spawn_through_busy`, `BUSY_GRACE`, `terminate_group` and `exited`; the tooling launch, its deadline kill and its exit question call the crate. Keep the existing grace and escaped-descendant tests.
- [x] `giwri-sandbox/src/bin/giwri-sandbox-helper.rs`: the payload launch already goes through the shared primitive (#92); re-point it at the crate. This is a one-line import relocation, not a behaviour change.
- [x] `giwri-sandbox/src/bin/giwri-sandbox-helper.rs`: the stage-1 to stage-2 re-exec is still a bare `.spawn()` (`:252-260`); route it through the crate, without asking for group leadership — stage 2 must stay in the group the engine's ceiling signals. This one *is* a behaviour change: it gains the busy wait-out it does not have.
- [x] Narrow `spawn_past_transient_busy`'s visibility as it goes. It is `pub` only because the helper is a separate binary target that could not otherwise reach it (#92); once the helper calls the crate, nothing outside needs it.
- [x] `giwri-engine/src/git_provenance.rs`: the provenance command calls the output-collecting entry point, which takes no group.
- [x] Confirm no production execution of a `Command`, no `process_group` call, and no non-reaping wait remains outside the crate, and that each remaining `kill` to a negative identifier is either the crate's or a documented non-group case. Expect `giwri-sandbox/src/unsandboxed.rs:121` and `giwri-sandbox/src/linux_namespaces.rs:121` to remain: they construct a `Command` and start it through `Supervised::start` and `Supervised::start_telling` respectively — two `pub(crate)` entry points, not one — which are the crate's callers, not a second start path.
- [x] Re-record the duplication baseline, which falls when the parallel copies go. _(re-recorded; the production clone lines did not fall — see below)_

### 4. The lint

- [x] Produce the evidence package `docs/engineering-rules.md:312-321` requires for a blocking rule, as the lint's own documentation: the failure class, the real examples, why it is mechanically recognizable with low ambiguity, valid and forbidden fixtures, known false-positive boundaries, current repository hits, whether a ratchet is required rather than an unconditional ban, and expected maintenance and execution cost. The plan is not authoritative over `docs/`; this item is what makes the lint admissible.
- [x] Decide the test-target disposition as a three-way comparison, not a two-way one. `scripts/dylint.sh:38` runs `--all-targets` and the lints are `Deny`, and 22 test call sites start a `Command` deliberately — some of them, such as the `/bin/true` capability probe at `crates/giwri-sandbox/tests/resource_ceiling_mechanisms.rs:1300`, must not route through the crate. The options are: exempt test targets in the lint; annotate each site with the sanctioned form; or the ratchet `docs/engineering-rules.md:17` prefers by default — freeze new violations against a baseline and burn it down. Note that exempting test targets arguably *is* the ratchet's outcome reached in one step, and say so if that is the choice.
- [x] Add a lint firing on a method call whose receiver is a `std::process::Command` and whose method starts the process, anywhere outside the crate. Resolve the receiver by type, so a domain type with a `status` or `output` method — `NixStatus` is the live example — is untouched.
- [x] Add the `process_group` leg: a `process_group` call on a `Command` outside the crate. This one is type-anchored like the first.
- [x] Do not lint "a signal to a negated identifier" as a syntactic pattern. It is not type information, it is evaded by binding the negation to a local, and the helper's `kill(-1)` inside the PID namespace is a production counter-example that is not a group kill at all. If the signal leg is wanted, express it as the type-anchored rule that every `kill` outside the crate is a violation, and enumerate that call as a sanctioned exception beside its justification.
- [x] Note what the lint cannot reach: a third copy of the non-reaping question would be a `waitid` on a raw `Pid` with no `Command` receiver, so neither leg above would see it. Either add a leg for it or record in `docs/engineering-rules.md` that this mechanism is guarded by review and by the crate's existence rather than by the lint.
- [x] Give each lint a message naming what to call instead, so the diagnostic is the instruction.
- [x] Test the lints as the library's existing ones are tested — `dylint_testing::ui_test` over `ui/*.rs` and `.stderr` pairs, with an auxiliary stand-in crate as `ui/auxiliary/giwri_store.rs` does — covering a violation, a call inside the crate itself, and a domain type whose method shares a name with an execution verb. Exercise the location exemption with a ui fixture whose **filename is the crate's underscored name** (`ui/giwri_threshold.rs`, empty `.stderr`): a fixture's crate name is its file stem, so a `crate_name(LOCAL_CRATE)` check matches inside it. Measured on the pinned nightly, along with the `// compile-flags: --crate-name=` header alternative, in `agent-plans/2026-09-08-dylint-local-crate-exemption-spike.md`. The exemption therefore stays a location rule and does not fall back to the `cfg_attr` attribute form the five existing lints use. Two riders: compare against the underscored symbol, with a comment on why the package and crate spellings differ; and give the exemption its own fixture file, because a crate name is per-compilation and one fixture cannot hold both cases.
- [x] Do not reuse the location exemption for the test-target question. A `crate_name(LOCAL_CRATE)` check does not distinguish a crate's lib from its own unit tests, and does not exempt an integration test under `tests/`, which compiles as its own crate named for its file stem. "Inside the boundary crate" and "in a test target" are different predicates; the second is unmeasured, and a session-options `--test` check is the candidate.

### 5. Documentation

- [x] `docs/engineering-rules.md`: record where the boundary lives and what the lint keeps true, alongside the repository's other one-home rules, and why this is a lint rather than a ratchet or a review habit. Cite the #95 instance by date: the invariant was documented in prose, and was re-implemented anyway *by the fix for the very defect it describes*, in a form the duplication ratchet did not flag.
- [x] `docs/execution-sandbox-isolation.md`: state that the per-backend end mechanism is now expressed as a choice the shared primitive takes, so the document and the code say the same thing.

### 6. Validation

- [x] `scripts/check.sh` green, in full rather than by enumerated stage.
- [x] `scripts/portable-check.sh` green, run separately — `scripts/check.sh` does not include it, and for a new Linux-gated crate it is the gate most likely to catch a mistake. It prints no verdict line, so capture its exit code.
- [x] `scripts/dylint.sh` green, and observed to fail on each call site this plan migrated, reintroduced one at a time and reverted. A lint that recognizes a toy violation and not the shapes the workspace actually had would pass its own tests while guarding nothing.
- [x] Long runs launched detached, and `cargo clean` in the worktree once the revision is recorded.

## Review history

### Round 1 — 2026-09-08, snapshot `aa0ffd05f221c9a6bb76b550946fbe720ca185d4`

Adversarial round by an Opus reviewer, following `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (prose; `workflows/plan-review/PROCESS.md` does not exist yet). Verdict `findings`: 13 findings (3 blocking, 6 major, 4 minor) and 4 questions. Full record: `agent-plans/2026-09-08-os-boundary-crate-review-round-1.md`, committed beside this plan and immutable.

The reviewer's summary judgment was that the plan's *design* drew no blocking finding, and that the defects were concentrated in present-tense factual assertions that `main` falsified between the plan's commit and the snapshot. (Round 1 described that window as 48 hours; round 2 measured it as under ninety minutes — see N1.)

**Provenance.** This plan supersedes `agent-plans/2026-09-07-command-primitives-in-core.md`, which had one adversarial round producing 13 findings, 4 blocking — including that its central premise was false, since `giwri-sandbox` does not depend on the base types crate. That draft was abandoned rather than patched; the branch `plans/command-primitives` holds it and its review.

### Fold — 2026-09-08

Per §2's between-rounds requirement, each finding's premise was re-verified against the snapshot before editing, options were enumerated, and one was chosen with a reason. Recorded here rather than in the plan body.

| finding | transition | disposition |
| --- | --- | --- |
| F1 budgets no longer differ five-fold | resolved | Premise verified: 125 × 4 ms = 500 ms = `BUSY_GRACE`. Options: (a) restate as equality; (b) drop the item; (c) keep a discriminator on other grounds. Chose (a) *plus* a new item, because the review revealed the plan had never posed the real design question — attempt-count versus deadline encoding — and (b) would have lost it. |
| F2 `settle` fix already landed | resolved | Verified: the fix is the snapshot's own HEAD. Options: (a) delete the item; (b) restate it as the invariant to preserve. Chose (b): deleting it would let an executor move the mechanism and lose the ordering that #95 established in prose alone. |
| F3 `exited` is a third parallel copy | resolved | Verified both bodies and the absent markers. Options: (a) add it to scope; (b) scope it out as too small; (c) add it *and* rebuild the argument around it. Chose (c). It is the strongest evidence in the line — a duplication introduced by a fix for the defect class, with the ratchet green — so it now leads the Why, appears in `Consumes` and both delete lists, and phase 4 records that neither lint leg would catch a fourth copy. |
| F4 the fifth defect is not fixed | resolved | Verified `DEFERRED.md:360 Status: Pending`. Options: (a) drop it from the list; (b) correct the count and reconcile the sibling plan. Chose (b): an open defect is *better* evidence than a fixed one, and the sibling plan needed declaring either way. `Does not implement` now states the filesystem slice **consumes** the TOCTOU plan rather than superseding it, because that plan's evidence-first sequencing is not this plan's to pre-empt. |
| F5 `giwri-domain` has dependencies | resolved | Verified: blake3, serde, uuid; the portable check rests on blake3's `pure` feature, not on dependency-freedom. Options: (a) delete the sentence; (b) replace the premise. Chose (b) — the conclusion is right and load-bearing, and this is the second time this line has asserted a false dependency shape, so the accurate mechanism is worth stating once. |
| F6 density figures unreproducible | resolved | Could not reproduce the original numbers; the reviewer's normalized measurement inverts the ordering. Options: (a) re-measure and keep the argument; (b) withdraw it. Chose (b), explicitly and in place, because the honest measurement does not support the claim and the plan does not need it. The withdrawal is stated rather than silent so a later reader does not re-derive it. |
| F7 `Supersedes:` is review residue | resolved | Layout rule verified. Replaced with a reference-free design sentence (`Builds on:`); the round count, finding count, fold claim and branch name moved into this section. |
| F8 no evidence package for a `Deny` rule | resolved | Verified `docs/engineering-rules.md:312-321` and the ratchet preference at `:17`. Options: (a) add the package as a phase-4 item; (b) argue the lint is exempt. Chose (a) — the plan is not authoritative over `docs/` — and made the test-target disposition a three-way comparison including the ratchet. |
| F9 Linux gating does not exempt the crate | resolved | Verified `portable-check.sh:24` cross-compiles `giwri-sandbox`, which will depend on the crate. Scope sentence replaced with the truthful mechanism, and phase 2 gained the gating-shape and `members` items. |
| F10 `Depends on:` is stale | resolved | Renames landed in `ad978ea`. Line removed; the plan already used the new names throughout. |
| F11 helper payload launch already fixed | resolved | Verified `:922` goes through the primitive and `:253-259` does not. Both items reworded, and the visibility narrowing the reviewer noticed added as its own item. |
| F12 `tests/` over-read | resolved | Premise correct, instruction over-broad. Added the "in addition, never instead" clause rather than weakening the coverage reason. |
| F13 crate unnamed; two files missing from `Consumes` | resolved | Named `giwri-threshold`. A threshold is the warded crossing between one domain and another, which is what the crate is; it is a coherent responsibility name per `docs/lore.md:150` and is not on the generic-name ban list. `giwri-host` was the alternative and was rejected as ambiguous with the host *machine* in a codebase that already says "host filesystem" and "host installation". Both construct-only files added to `Consumes` with a note that the phase-3 audit expects them. |
| Q1 in-crate lint exemption unmeasured | carried | Promoted to a spike (phase 0), per §2's spike provision. It is the only unmeasured premise left. |
| Q2 token trait surface vs coverage | resolved | Folded into phase 2 as a caution rather than left as a question; the gate admits no uncovered function. |
| Q3 dylint `--all-targets` on a new member | carried | Not settleable read-only; phase 6 already observes the lint failing on each migrated site, which would expose it. |
| Q4 dependency position | resolved | Stated in phase 2: the crate sits beside `giwri-domain`, not beneath it. |

The round-1 fold's instruction to round 2 was to check three things only, and not to re-litigate the crate's existence: that the Why section's factual claims held; that `exited` was in scope with a stated home; and that no review residue sat above this section. Round 2 executed that scope.

### Withdrawn: the call-density argument

The plan's first version argued from filesystem-call counts across crates: "roughly 924 calls in the engine, 248 in the CLI, 132 in the sandbox, and 40 in `giwri-store`", presented as density running "opposite to the crate names". Round 1's F6 could not reproduce those figures under any stated definition and measured the normalized form, counting `std::fs::`/`fs::` calls plus `File::open|create` and `OpenOptions` over production regions (each file truncated at its first `mod tests`):

| crate | production fs calls | production lines | per kloc |
| --- | --- | --- | --- |
| `giwri-engine` | 130 | 45000 | 2.9 |
| `giwri-cli` | 5 | 10119 | 0.5 |
| `giwri-sandbox` | 48 | 6882 | 7.0 |
| `giwri-store` | 14 | 7178 | 2.0 |

Normalized, `giwri-sandbox` — the crate whose name *does* say OS — is the densest by a wide margin, and `giwri-store` and `giwri-engine` are within 50% of each other. The ordering does not run opposite to the crate names, and the distribution is not evidence for this plan either way. The argument is withdrawn. It is recorded here rather than deleted so that a later reader does not re-derive it from the same raw counts.

### Round 2 — 2026-09-08, snapshot `5eb75ba`

Adversarial round by an Opus reviewer, held to the narrow scope round 1 prescribed. Verdict `findings`. Full record: `agent-plans/2026-09-08-os-boundary-crate-review-round-2.md`.

Round 1 closure as assessed by round 2: eleven of thirteen findings genuinely closed, all three blockers gone, and the crate's design drew no finding. F3 closed for its stated scope but the rebuilt Why carried two new defects. **F7 reopened** — the `Supersedes:` residue went and a round number came back in the `**Date:**` line, with a superseded-route sentence in `Builds on:`.

Nine new findings: 0 blocking, 4 major, 5 minor. Six of the nine were second-order — introduced by the round-1 fold rather than present before it.

### Fold — round 2

| finding | transition | disposition |
| --- | --- | --- |
| F7 (reopened) round number and superseded route above the cut | resolved | Both removed. The `**Date:**` line is a date. `Builds on:` is deleted outright rather than reworded: the only design fact it carried — that the base types crate is the wrong home — is already stated in Why with its own evidence, so the line was carrying nothing but provenance, which belongs here. |
| N1 "two days old" is false | resolved | Verified: plan authored 00:14, merged 01:07 (#93), duplicate landed 01:31 (#95), all 2026-09-08. Options: (a) correct to "hours"; (b) state the timestamps as measurements; (c) drop the interval. Chose (b). An elapsed-time phrase goes stale by the day, which is the exact failure mode this line keeps repeating; timestamps do not. The true interval is also the stronger evidence — twenty-four minutes, not two days. |
| N2 `settle` is a third group-end copy | resolved | Verified `supervision.rs:452` re-derives the group from `child.id()` rather than calling the method beside it. Options: (a) note it in the table only; (b) route it in phase 3 as well; (c) leave it, since phase 3's `settle` item already exists for the ordering. Chose (b). (c) was tempting and wrong: phase 3's audit item demands every remaining negated-identifier `kill` be the crate's or a documented non-group case, and under (a) or (c) the plan's own migration would fail its own audit. Routing it is also what pins the phase-2 token to a borrowed `&Child`, which is the hardest constraint on that design and was otherwise unstated. |
| N3 withdrawn density argument above the cut | resolved | Options: (a) delete it entirely; (b) move it here; (c) keep it above the cut as an honest correction. Chose (b). (a) loses the reason a future reader should not re-derive it from the same raw counts; (c) is what the layout rule assigns to this section by name ("the narrative of superseded routes"). One design sentence stays above the cut saying density does not distinguish these crates and is not part of the case. |
| N4 the token witnesses unreaped but not leadership | resolved | Verified the composition defect is created by the plan, not present in code: `start_telling` welds leadership to spawning today (`supervision.rs:165`), so no live caller can hold a non-leader in a group-endable handle. Options: (a) the token witnesses both facts; (b) only a leadership-requesting start returns a group-end token, and a declining start returns a plain handle. Chose (b) — it makes the bad call unnameable rather than merely wrong, which is the standard the plan sets for itself in the same item. |
| N5 three citations past end-of-file | resolved | Corrected to `portable-check.sh:21`, `dylint.sh:38`, `portable-check.sh:7`. Two were copied from round 1's record without re-verification, which is precisely what §2's between-rounds step 1 exists to prevent; the lesson is recorded here rather than as a plan item. |
| N6 `linux_namespaces.rs` uses `start_telling` | resolved | Verified two `pub(crate)` start entry points. Both glosses corrected. |
| N7 phase 0 contradicts the spike-authorization rule | resolved by execution | The spike ran during this round and answered its question, so the item is gone rather than reworded. Its result is folded into phase 4's fixture item and its report committed beside this plan. Recorded for the process: the reviewer was right that a plan may not grant itself an exemption from the authorization rule that governs it, and a future spike proposal must state what it must *not* do and the form its evidence takes. |
| N8 `duplication.sh` has more than one red condition | resolved | Rewritten as the inference it is, with the other conditions named. |
| N9 "a fourth copy" miscounts | resolved | Corrected to third. |

### Spike — 2026-09-08, `agent-plans/2026-09-08-dylint-local-crate-exemption-spike.md`

**Answered: yes.** A `dylint_testing::ui_test` fixture's crate name is its file stem, so `ui/giwri_threshold.rs` compiles as crate `giwri_threshold` and a `crate_name(LOCAL_CRATE)` exemption fires inside it; a `// compile-flags: --crate-name=` header works as an alternative. Measured with a throwaway lint and three fixtures: the control produced the diagnostic, both exempt fixtures produced nothing, `8 passed; 0 failed`. Phase 4's exemption stays a location rule.

The spike also established a negative the plan needed: a `LOCAL_CRATE` name check does **not** exempt test targets — a crate's unit tests share its name, but an integration test compiles as its own crate — so phase 4's test-target disposition remains open and is a different predicate. That is now its own phase-4 item.

## Execution record — 2026-09-08

Branch `feat/os-boundary-crate`, from `origin/main` at `a6b3ed0`.

A preflight pass came first, and its record is
`agent-plans/2026-09-08-os-boundary-crate-preflight.md`. Every citation, symbol,
constant and count this plan states was re-derived against the snapshot before
any code was written; almost all held, three citation-level discrepancies did
not, and one fact the plan does not have was found — the twelfth `.status()` on
`NixStatus` is production code, in `hermetic_store_resolution.rs:800`, which
makes the type-aware requirement load-bearing for the shipped sources rather
than only for the suite.

**The test-target disposition, decided.** Exempt test targets in the lint,
through a session `--test` check. The reasoning is written out in
`docs/engineering-rules.md` under "Why test targets are exempt": the ratchet's
baseline could never reach zero because some witnesses *must* reach the kernel
directly, and annotating twenty-two sites would encode the false premise that a
witness is an exception to a rule that applies to it. It is the ratchet's
outcome reached in one step, and the document says so in as many words. The two
exemptions are separate predicates with separate fixtures, as the spike's
negative result requires.

**The budget encoding, decided.** A deadline. What is waited out is a stretch of
setup measured in wall-clock time, and a deadline keeps saying that on a host
where each attempt costs more than it does here; a count of attempts would bound
syscalls instead, which is not a property anything here needs.

**One thing the plan warned about, measured.** Phase 2's caution that a `Debug`
nobody calls fails the coverage gate is true of a *hand-written* impl and false
of a derived one: an unused derive is elided before it reaches the coverage map.
Writing `Supervised`'s `Debug` out by hand — to spare `giwri-threshold` a trait
it did not need — cost a gate failure at one missed function, and the fix was to
derive it in both places. Recorded because the distinction is not obvious and
the gate is the only thing that reveals it.

**Gate results.** `scripts/check.sh` exit 0, with functions 100.00% (7809/7809),
regions 99.23% (against the documented 99% floor), and the authoritative lcov
line pass reporting zero uncovered lines. `scripts/portable-check.sh` exit 0 —
run separately, as this plan requires, since `check.sh` does not include it. Two
warnings appear in that cross-compile (`boundary.rs`'s unused imports and
`StreamCapture::observed` never used off Linux); both predate this change.
`scripts/dylint.sh` exit 0 with zero diagnostics.

**The lint observed to bite.** Each migrated site was reintroduced on its own and
`scripts/dylint.sh` run against it, eight times: the sandbox start, its group end
inside `settle`, its exit question, the engine tooling's start and group end, the
helper's payload launch, the helper's stage-2 re-exec, and the provenance output
call. Every one produced the expected diagnostic and was reverted. The one
standing hit in the clean workspace is the helper's namespace-wide `kill(-1)`,
which states its justification beside itself.

**The duplication baseline, re-recorded — and the number that did not move.**
Production clone lines stayed at 375 across the deletion of two wait-outs, three
group ends and two non-reaping exit questions. That is this plan's central claim
measured rather than argued: the detector never saw those pairs as clones, so
removing them frees nothing it was counting.

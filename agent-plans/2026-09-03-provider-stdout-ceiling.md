# Plan: Bound the provider tool's standard-output transport (EPR-S1)

**Date:** 2026-09-03
**Status:** Complete
**Scope:** The Nix provider transport in `crates/giwri-engine/src/hermetic_store_tooling.rs` reads a located tool's standard output with an unbounded `read_to_end`. The wall-clock ceiling bounds how long a tool may run, not how much it may say, so an operator-supplied executable reached through `GIWRI_NIX` can exhaust this process's memory before the ceiling has any opinion. This slice adds a stated byte ceiling to the same transport, alongside the wall-clock one and argued in the same voice: a tool that says more than the transport accepts is ended — whole process group, promptly, not an hour later — and becomes its own typed refusal rather than a truncated statement anything downstream might read as complete.

**Consumes:** The existing ceiling machinery — `terminate_group`, the poll loop in `HostInstallation::wait`, and the `NixStatus`/`Unrealized` refusal vocabulary.
**Unblocks:** Closes `DEFERRED.md` "Bounded transport for provider tool stdout" (PR #65 EPR-S1).
**Does not implement:** No change to what the wall-clock ceiling is or how it is reached; no change to standard-error handling, the argument surface, the environment scrub, or any other provider or transport in the workspace. The byte ceiling is stated by the engine, not authored: no authored surface gains a knob here.

## 1. Tests first (red)

- [x] In `hermetic_store_tooling::tests`, a tool whose standard output exceeds the transport's byte ceiling is answered as the new oversaid status rather than as a truncated success.
- [x] The same test proves the kill is prompt: the tool forks a heartbeat and then sleeps far past the measurement, the invocation runs under a wall-clock ceiling of many seconds, and the test asserts both that the whole group stopped and that the invocation returned in a small fraction of that ceiling.
- [x] A tool that says exactly the ceiling succeeds and its whole statement survives, and an ordinary short statement is untouched.
- [x] In `hermetic_store_conformance`, a scripted oversaid realization renders the new refusal code, names the ceiling in bytes, and records a failed provider operation that authorizes no Waking.

## 2. The transport (green)

- [x] Add a stated byte ceiling constant with its rationale, and a test-only builder that states a smaller one, mirroring `HostNix::waiting`.
- [x] Read the stream through `Read::take(ceiling + 1)`; a read that reaches `ceiling + 1` bytes is the breach, and the reader thread stops there.
- [x] Signal the breach to the waiting thread through a shared flag so `wait` ends the process group at once, by the same path the deadline takes.
- [x] Add `NixStatus::Oversaid(usize)`, carrying the ceiling that was exceeded, and let it take precedence over what the wait observed.
- [x] Thread the variant through every site that matches `NixStatus`: the refusal in `hermetic_store_resolution::ask` with a new refusal code, and the scripted fixture.

## 3. Documentation and history

- [x] Extend the module's ceiling section with the byte ceiling's argument, and the resolution module's refusal-vocabulary section with the new code.
- [x] Mark the `DEFERRED.md` entry Completed with a `**Completion:**` line.

## 4. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh` — formatting, pedantic Clippy denied, architecture check, duplication ratchet, the whole workspace suite, and the coverage gate.
- [x] Snapshot the work locally, then `cargo clean`.

## Note on the duplication ratchet

The new conformance specimen is deliberately parallel to the overdue one — same
setup, same recorded-history assertions, a different code and a different
detail — which is the readable spelling this file already uses across its
specimens. The ratchet's warning was therefore recorded rather than extracted
away (`scripts/duplication.sh --update`, 0.74% -> 0.75%, far under the 1.5%
ceiling), so the next rise is measured from here.

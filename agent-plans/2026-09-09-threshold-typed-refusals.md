# Plan: the boundary crate refuses in its own vocabulary

**Date:** 2026-09-09
**Status:** Not Started
**Scope:** Every refusal `giwri-threshold` can make today is a `std::io::Error`. For the process module that is nearly right, because what it passes through *is* the kernel's answer. For the descriptor-anchored walk it is wrong: the walk mints twelve refusals of its own — a symbolic link at a component, two resolutions that disagree, an identity that changed under a hold, a remainder that is not ordinary names — and half of them are `io::Error::other`, which carries no `ErrorKind` at all. A caller receives one type, one kind, and a different sentence, so the only way to tell the refusals apart is to read the prose. The module's own tests do exactly that, eleven times, and every consumer that needs to distinguish "absent" from "refused" matches on whichever `io::ErrorKind` the walk happened to choose. This plan gives the boundary crate a refusal type per module in the workspace's own `Kind`-plus-located-struct shape, with a kernel-passthrough variant so nothing the operating system said is lost; changes the walk's signatures to return it; migrates the consumers that match on kind to match on variant; and replaces every substring assertion with a variant match. Refusal *conditions* do not change: the same inputs are refused, and the same inputs are admitted. What changes is that a refusal says what it is in a form a program can read.
**Consumes:** `agent-plans/2026-09-09-anchored-walk-to-threshold.md` (must be Complete first — the walk has to be in the boundary crate before the boundary crate can own its refusals); `crates/giwri-threshold/src/anchored_walk.rs` and `crates/giwri-threshold/src/process.rs` as they stand after that plan; the workspace error convention, of which `crates/giwri-engine/src/materialization_cache.rs:89-140` (`CacheErrorKind` / `CacheError { location, kind }` with a `kind()` accessor and a hand-written `Display`) is one representative among `DefinitionError`, `GraphError`, `CliError`, `ExecError` and `StoreError`; `NodeCreation` (`anchored_walk.rs:341`), the one typed refusal the walk already has, which wraps an `io::Error` and is the seed of the shape rather than something to replace.
**Unblocks:** the `bind_scope` hardening in `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`, which will read walk refusals from the sandbox helper and should read a variant rather than a sentence; any later boundary lint that wants to know a refusal's class; the removal of every `to_string().contains(` in the walk's tests.
**Does not implement:** any change to which inputs are refused; any new mechanism; a typed error for `giwri-sandbox` or the engine (their types exist); a `thiserror` dependency, which the workspace does not use and this plan does not introduce; the relocation itself, which is the prior plan's.

## The claim under test

> After this plan, a caller of `giwri-threshold` can learn *why* it was refused without reading a string, and nothing the kernel said is lost in the telling.

The second half is the one that is easy to get wrong. A typed refusal that swallows the errno is worse than an `io::Error`, because a reader who is debugging an `EACCES` needs the `EACCES`. Every variant that wraps a kernel answer keeps the `io::Error`, and `std::error::Error::source` returns it.

## What is established, and how

Measured on `c690984`. The walk is measured in its present home, `crates/giwri-engine/src/anchored_walk.rs`; line numbers move with the relocation and are re-derived at execution.

| Claim | Evidence |
|---|---|
| The walk mints its own refusals as strings | Twelve `io::Error::other` / `io::Error::new` sites at `:784, :924, :1056, :1202, :1239, :1259, :1422, :1435, :1438, :1465, :1694, :1772`; six use `other`, which is `ErrorKind::Other` |
| The tests distinguish refusals by prose | Eleven `to_string().contains(` / `contains("` assertions below `:1774`, e.g. `:2163` "left exactly as it is", `:2928` "ordinary names", `:3027` "neither resolution is trusted" |
| Consumers distinguish by whichever kind the walk chose | `slot_observation.rs:409` and `hermetic_store_resolution.rs:475,548` match `NotFound`; `publish.rs:3957,3964,4033` match `AlreadyExists`; `capture.rs:683,998,1008` `InvalidInput`. The full set is a question for phase 1, not a premise |
| The walk's surface is 44 `io::Result` signatures | `grep -c "io::Result" anchored_walk.rs` → 44 |
| The process module's surface is 6 `io::Result` signatures and mints no string error | `grep -c "io::Result" process.rs` → 6; no `io::Error::other` or `io::Error::new` in the file. Its consumers match real kernel kinds: `supervision.rs:158,168,592,606,706` (`ExecutableFileBusy`, `BrokenPipe`, `NotFound`, `TimedOut`) |
| The workspace shape is `Kind` enum + located struct, hand-written `Display`, no `thiserror` | `materialization_cache.rs:89-140`; `grep thiserror Cargo.toml crates/*/Cargo.toml` → nothing |
| A typed walk refusal already exists in embryo | `NodeCreation::{Refused, Incomplete}` at `:341`, each wrapping an `io::Error`, with `error()` and `created()` accessors and `source()` returning the wrapped error |
| `giwri-threshold` may depend on no GIWRI crate | Its `Cargo.toml` and crate doc; enforced by the prior plan's `rules-check.sh` assertion. The type therefore cannot borrow `giwri-domain`'s or `giwri-fault`'s error shapes — it defines its own |

## Decisions

**D1 — one refusal type per module, not one for the crate.** `anchored_walk::WalkError` and `process::ProcessError` (names provisional; the module decides). The two modules refuse for unrelated reasons, and a crate-wide enum would put "a link stood at a component" beside "the child was already reaped" for no reader's benefit. The shape is shared: `XxxErrorKind` enum, `XxxError { kind, kernel: Option<io::Error> }` or a per-variant wrapped error, `kind()` accessor, `Display` that says the sentence the string used to say, `source()` that yields the kernel error when there is one.

**D2 — the walk's signatures change; the process module's are decided by measurement.** The walk's 44 `io::Result` signatures become `Result<T, WalkError>`, with `impl From<WalkError> for io::Error` so a consumer that does not care keeps compiling through `?`. The process module mints nothing of its own and its consumers match on genuine kernel kinds; whether wrapping those in a `ProcessError` that says *which operation* refused (start, reap, end, collect) buys anything is a phase-1 measurement, and the recommendation is to do it only if a consumer is found guessing the operation from the kind.

**D3 — the kernel's answer is never dropped.** Every variant that arises from a syscall failure carries the `io::Error` it arose from. Variants that arise from the walk's own reasoning — the two resolutions disagreed, the identity changed under the hold, the remainder was not ordinary names, the created directory was replaced before it was proven — carry the evidence instead: the two identities, the name, the component. That is what makes the type more than a string with a tag.

**D4 — `NodeCreation` is absorbed, not duplicated.** Its two variants become two `WalkErrorKind` variants (`Refused`, `Incomplete`) and its `created()` question becomes a method on the new type, so the walk has one refusal type rather than one-and-a-half. Its consumers in `publish.rs` are migrated in phase 3.

**D5 — a consumer that matched on `io::ErrorKind` now matches on the variant; a consumer that only propagated keeps propagating.** The `From` impl is what makes the second class free. The first class is enumerated in phase 1 and migrated one at a time, each with its existing test run before and after, because each is a place where the walk's choice of kind was load-bearing and the variant must say the same thing.

**D6 — tests assert variants, and the `Display` text is asserted exactly once per variant.** The eleven substring assertions are replaced by `matches!(refused.kind(), WalkErrorKind::…)`. One test per module pins each variant's `Display` output, so the sentence is still under test — as a sentence, in one place — and a rewording is one edit rather than a hunt.

## Implementation checklist

### 1. Enumerate, then write the laws as failing tests

- [ ] Enumerate every site in the workspace that matches on the `io::ErrorKind` of a result that came from the walk (the three files above are a start, not the set), and every site that reads a walk error's `to_string()`. Record the list with file:line in this plan; it is the migration inventory for phase 3.
- [ ] Enumerate every consumer of the process module's results that inspects `kind()`, and decide D2 for that module from what is found. Record the decision here.
- [ ] Write the variant-match replacements for the eleven substring assertions **red**: each names the variant it expects, and fails to compile until the type exists.
- [ ] Write the `Display` pin test per module **red**: one assertion per variant, exact text.
- [ ] Write the passthrough law **red**: for every variant that wraps a kernel error, `source()` is `Some` and downcasts to the `io::Error` with the original `raw_os_error()`.
- [ ] Write the `From<WalkError> for io::Error` law **red**: the converted error's `kind()` is the kind the walk used to return for that refusal (so a consumer that was never migrated sees no change), and its `source()` still reaches the kernel error.

### 2. The types

- [ ] `WalkErrorKind` and `WalkError` in `crates/giwri-threshold/src/anchored_walk.rs`, per D1 and D3, with one variant per distinct refusal the twelve sites make. Absorb `NodeCreation` per D4.
- [ ] Change the walk's signatures per D2. Every `io::Error::other(…)` and `io::Error::new(…)` site becomes a variant construction carrying its evidence.
- [ ] `impl From<WalkError> for io::Error`, preserving the kind mapping the phase-1 law pins.
- [ ] The process module's type, if and only if phase 1 decided it; otherwise a paragraph in the module doc saying why the kernel's kinds are its refusal vocabulary and what would change that.

### 3. The consumers

- [ ] Migrate each site on the phase-1 inventory from `io::ErrorKind` to a variant match, one site at a time, running that site's test before and after.
- [ ] Migrate `publish.rs`'s `NodeCreation` consumers to the absorbed variants.
- [ ] Confirm every other consumer compiles unchanged through the `From` impl, and that none of them silently *stopped* distinguishing something — a `?` that used to be preceded by a kind check is the shape to look for.

### 4. Say what a refusal is

- [ ] The boundary crate's doc: a refusal from this crate says what it is and keeps what the kernel said; how to read one; why the two modules have two types.
- [ ] `docs/engineering-rules.md`: substring assertions on error text are a signal that an error type is missing, with this plan as the worked case.
- [ ] `DEFERRED.md`: close the entry the relocation plan opens for this work.

### 5. Validation

- [ ] `cargo fmt --all --check`, `scripts/rules-check.sh`.
- [ ] `scripts/check.sh`, which includes the coverage gate at `check.sh:33`; do not run `scripts/coverage.sh` again afterwards. Every new variant's `Display` arm and every `From` arm is reached by the phase-1 pins, which is what keeps the gate at 100% functions.
- [ ] `scripts/portable-check.sh` and `scripts/dylint.sh`, neither of which `check.sh` runs.
- [ ] `grep -rn 'to_string().contains(' crates/giwri-threshold/src` → nothing.
- [ ] `cargo clean` in the worktree before reporting completion.

## Risks

**The kind mapping in `From` is where behavior could change unnoticed.** A consumer that was never migrated and matches `NotFound` must still see `NotFound`. The phase-1 law pins the mapping per variant before any signature changes, and phase 3's last item hunts for the `?` that lost a check.

**Evidence-carrying variants tempt a `PartialEq` derive that cannot hold.** `io::Error` is not `PartialEq`. The workspace's `CacheErrorKind` derives it because its payloads are strings; a variant carrying an `io::Error` cannot, and tests must match on the kind rather than compare whole errors. Say so on the type rather than letting the first `assert_eq!` discover it.

**Coverage is exact and unforgiving here.** Every variant adds a `Display` arm, a `From` arm and a `source` arm. The pins in phase 1 exist to reach them; a variant added without a pin fails the function gate, which is the right outcome.

## Non-goals

No refusal condition changes. No new mechanism. No `thiserror`. No error type for crates that have one. Not before the relocation lands.

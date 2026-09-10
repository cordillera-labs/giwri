# Plan review round 1 — `agent-plans/2026-09-09-threshold-typed-refusals.md`

**Plan:** `agent-plans/2026-09-09-threshold-typed-refusals.md` ("the boundary crate refuses in its own vocabulary")
**Snapshot:** `c463403` on `plans/threshold-typed-refusals`, worktree `/home/sonic/Projects/Alex/giwri-typed` — `main` at `1866f7e` plus the plan commit and its `DEFERRED.md` pointer. The plan's evidence table was measured on `c690984` with the walk still at `crates/giwri-engine/src/anchored_walk.rs`; every claim below is re-derived against `c463403`, where the walk is `crates/giwri-threshold/src/anchored_walk.rs`.
**Round:** 1. No prior rounds for this plan.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2
**Verdict:** `findings` — 13 new findings (1 blocking, 7 major, 5 minor) and 2 questions.

The mechanism the plan proposes is sound and the crate deserves it. What does not survive the snapshot is the evidence the plan is motivated by: the row that says consumers branch on the walk's chosen `ErrorKind` cites four files, and not one of the cited sites reads a walk result. The two decisions built on that row — D5's migration classes and phase 3's inventory — are therefore sized against a set that does not exist, while the class that *does* exist (a downstream consumer that flattens the refusal back to prose at the first hop) is not in the plan at all.

---

## New findings

### P1 — The plan's motivating claim has no supporting evidence: none of the four cited "consumers" reads a walk result — **blocking**

Scope says "every consumer that needs to distinguish 'absent' from 'refused' matches on whichever `io::ErrorKind` the walk happened to choose", and the evidence table cites `slot_observation.rs:409`, `hermetic_store_resolution.rs:475,548`, `publish.rs:3957,3964,4033` and `capture.rs:683,998,1008`. Measured on `c463403`:

- `crates/giwri-engine/src/slot_observation.rs:407-409` — the match is on `std::fs::symlink_metadata(host)`. The file does not import `anchored_walk` at all (`grep -rln anchored_walk crates/*/src` does not list it).
- `crates/giwri-engine/src/hermetic_store_resolution.rs:474-476` — `std::fs::read_to_string(&file)`; `:547-549` — `std::fs::read_dir(&directory)`. The module's one walk import is `:158`, `use giwri_threshold::anchored_walk::{Directory, NodeState};`, and neither match site touches it.
- `crates/giwri-engine/src/publish.rs:3959,3966,4035,4052` (the plan's `:3957,3964,4033`, plus a fourth it missed) are all below `#[cfg(test)]` at `publish.rs:2825`. They are test assertions, and what they assert is the kernel's `EEXIST` surfacing from `mkdirat`/`symlinkat` through `create_directory`/`create_symlink` — not a kind the walk chose.
- `crates/giwri-engine/src/capture.rs:683-687` **mints** its own `io::Error::new(io::ErrorKind::InvalidInput, …)` inside `CaptureAnchor::read`; it is not consuming a walk error. `:998-1009` are below `#[cfg(test)]` at `capture.rs:957` and assert on that self-minted error.

This is not relocation drift. `git show c690984:crates/giwri-engine/src/slot_observation.rs` and `…:crates/giwri-engine/src/hermetic_store_resolution.rs` show the same `std::fs` calls at the same offsets, so the row was already false when it was written.

The genuine production consumer set is different in kind: `publish.rs`'s `Refused` trait and `name_acquisition.rs:229`, both of which flatten the refusal to a string rather than branch on it (P2).

**Recommendation: fix.** The row is load-bearing for D5 ("a consumer that matched on `io::ErrorKind` now matches on the variant"), for phase 1 item 1 ("the three files above are a start, not the set") and for the whole of phase 3. Re-derive the inventory from the snapshot and re-motivate the plan on what is true — the crate's own 35-odd prose-and-kind assertions (P6), the flattening consumers (P2), and the future `bind_scope` — or the plan is justifying itself with a defect nobody has.

### P2 — Both real engine consumers flatten the refusal to prose at the first hop, and phase 3 preserves that — **major**

`crates/giwri-engine/src/publish.rs:383-408` defines `trait Refused<T> { fn refused_at(self, path: &Path) -> Result<T, Refusal>; }` with three impls — `io::Result<T>` (`:387`), `Result<T, NodeCreation>` (`:396`) and `Result<T, CacheError>` (`:405`) — every one of which produces `Refusal { path, message: error.to_string() }`. That is the sole path by which a walk refusal reaches Publish: roughly twenty `refused_at` sites in `publish_mutation.rs` (`:1148, :1351, :1381, :1388, :1515, :1596, :1653, :1917, :1938`, …) and a dozen in `publish.rs` (`:1348, :1501, :2623, :2655, :2770, :2776, :2794`, …). `crates/giwri-engine/src/name_acquisition.rs:229` does the same by hand: `.map_err(|refused| io::Error::other(refused.error().to_string()))`, which drops the errno *and* the `Refused`/`Incomplete` distinction.

Phase 3's third item says "Confirm every other consumer compiles unchanged through the `From` impl". Applied here that confirms the flattening and delivers no consumer any new ability — the claim under test ("a caller of `giwri-threshold` can learn *why* it was refused without reading a string") would hold at the crate boundary and be untrue one function call later.

**Recommendation: fix.** Either name `Refused`/`Refusal` and `name_acquisition.rs:229` as phase-3 migration targets (a `Refusal` that carries a kind alongside its message is the obvious shape, and it is the same `Kind`-plus-located-struct the convention already uses), or state plainly that the benefit accrues to the crate's own tests and to the future `bind_scope` and not to any consumer that exists today.

### P3 — D4 collapses a progress axis into a reason enum — **major**

`NodeCreation` is at `anchored_walk.rs:305` (not `:341`), and its doc line is "How far a creation got before the operating system refused it". `Refused`/`Incomplete` is a *progress* axis, orthogonal to *why*: both variants wrap arbitrary `io::Error`s. `Refused` carries `EEXIST` from `mkdirat` (`:726`), any other `mkdirat` errno (`:729`), and an `observe` failure (`:724`); `Incomplete` carries whatever `settle_fresh_directory` returned — the minted "left exactly as it is" sentence at `:751`, or an `fchmod`/`entry_names` errno — plus `write_all` (`:833`) and `fchmod` (`:836`) failures for files.

D4 turns these into "two `WalkErrorKind` variants (`Refused`, `Incomplete`)". The result is a `WalkErrorKind::Incomplete` that says the destination exists but not why the attempt stopped, and ten reason variants that cannot say whether anything was created — which is precisely the question every consumer asks: `publish.rs:2766` (`.map_or_else(NodeCreation::created, …)`), `publish.rs:2816` (`placed.as_ref().err().is_none_or(NodeCreation::created)`) and `publish_mutation.rs:1371`.

**Recommendation: fix.** Keep progress as a second axis — a `created: bool` (or `Progress`) recorded on `WalkError` at construction, with `created()` reading it — so a refusal can say both what it was and how far it got. Two of eleven kinds is a cross-product collapsed into one dimension.

### P4 — D4 absorbs `NodeCreation` without answering the pending `DEFERRED.md` question that names this plan as the place to answer it — **major**

`DEFERRED.md:694-700`, "Behavioural coverage of the `NodeCreation::Incomplete` directory arm" (Status: Pending), says at `:697`: "Restoring one means either a feature-gated hook in `giwri-threshold` or an injectable seam on the walk itself; **the plan for typed refusals in the boundary crate is the natural place to ask whether the walk should own such a seam**." The plan never asks. It restructures the exact type that entry is about and says nothing about the seam, the hook, or the lost assertion.

Item 4.3 compounds it: "close the entry the relocation plan opens for this work" — but the relocation plan opened *two* entries, `DEFERRED.md:694` and `DEFERRED.md:702` ("Typed refusals for the operating-system boundary crate"). Only the second closes on this plan reaching Complete (`:705`); the first does not, and D4 changes its subject underneath it.

**Recommendation: fix.** Name both entries, close `:702` explicitly, and either answer `:694`'s seam question as a decision or restate the entry against the new type so it is still legible after the absorption.

### P5 — The workspace-convention claim is half true, and the half that fails is universal — **major**

The evidence row says the workspace shape is "`Kind` enum + located struct, hand-written `Display`, no `thiserror`". The struct shape and the `thiserror` half hold (`grep -rn thiserror Cargo.toml crates/*/Cargo.toml lints/*/Cargo.toml` → nothing). Two things do not:

1. **Every one of the six named members derives `Clone` and `PartialEq` on its Kind**: `giwri-store/src/store_error.rs:26`, `giwri-definition/src/error.rs:16`, `giwri-definition/src/graph_error.rs:23`, `giwri-cli/src/cli_error.rs:20`, `giwri-cli/src/exec_error.rs:16`, `giwri-lore/src/lore_error.rs:27`, and `materialization_cache.rs:88` / `:118`. A `WalkErrorKind` carrying an `io::Error` can derive neither. The Risks section notes this as "a temptation" and does not decide it.
2. **The representative solves D3's problem by dropping the errno.** `materialization_cache.rs:96-98`: `UnreadableCache(String)` / `UnwritableCache(String)` — "The operating system refused a read of the cache", stored as a message. The convention the plan says it is adopting is the convention D3 exists to break with.

Separately, D1 is not yet a decision: "`XxxError { kind, kernel: Option<io::Error> }` **or** a per-variant wrapped error" are two different types with different `source()` implementations, and D3 then describes a third arrangement (evidence in the variant). The convention's struct also carries a `location` (`CacheError { location, kind }`, `:117-121`, with a `location()` accessor at `:135`), which every walk refusal has — a name, a component, a path — and which D1 omits.

**Recommendation: fix.** Choose one shape; state the `Clone`/`PartialEq` divergence as a deliberate exception with D3 as its reason, in the type's own doc, rather than as a risk; and say whether the located half of the convention is adopted or deliberately not.

### P6 — The test-migration inventory is eleven where the measured surface is about thirty-five — **major**

D6 and phase 1 item 3 count "the eleven substring assertions". Below the walk's `#[cfg(test)]` at `anchored_walk.rs:1659` there are also **24 lines calling `io::Error`'s own API on a walk result**: 14 `ErrorKind::` sites and eight `raw_os_error()` assertions — `:1907`, `:1919`, `:2166`, `:2184`, `:2590`, `:2604`, and through `NodeCreation::error()` at `:1959`, `:1997`, `:2005`. Every one of them stops compiling the moment a signature becomes `Result<T, WalkError>`, and each has to be re-expressed against whatever accessor reaches the kernel error.

These are also the assertions that carry D3's whole point (`assert_eq!(refused.raw_os_error(), Some(Errno::ELOOP as i32))` at `:2184` is the passthrough law already under test), so they are the ones most worth counting.

**Recommendation: fix.** Phase 1 item 1 should enumerate every `io::Error` API call on a walk result inside the crate's own tests, not only the substring ones; the eleven are a subset, not the surface.

### P7 — The plan says nothing about the roughly fifty bare kernel propagations, which are the majority of what a caller sees — **major**

The twelve minted sites are a minority of the walk's error paths: the production region `anchored_walk.rs:1-1658` has 49 `?` propagation points, and `descend`'s own contract promises them — `:1404-1407`, "Returns … the `NotADirectory` of one that is not a directory, **and the operating system's refusal of the descent**". D3 covers only "every variant that arises from a syscall failure", and phase 2 item 1 asks for "one variant per distinct refusal the twelve sites make".

Unstated, therefore: whether a `From<io::Error> for WalkError` exists at all (every `?` on a `nix`/`std` call in a `Result<T, WalkError>` function needs one), and what a propagated kernel error becomes. If it is one `Kernel(io::Error)` variant, the largest class of refusals is back to "one type, one kind, and a different sentence" — the condition the plan's opening paragraph is written against. If it is per-operation variants, the work is several times "twelve sites".

**Recommendation: fix.** D2/D3 must name the passthrough shape and its `From<io::Error>` direction; the choice sets the size of phase 2 and decides whether the claim under test is actually delivered for most refusals.

### P8 — Phase 5's verification grep does not bite: it finds 7 of the 11 assertions — **major**

`grep -rn 'to_string().contains(' crates/giwri-threshold/src` on `c463403` returns `:1742, :1755, :1777, :1781, :1815, :2566, :2731` — seven. It misses `:2044-2047` and `:2479-2482`, where rustfmt wrapped `.to_string()` and `.contains(` onto separate lines, and `:1966`, which is `assert!(format!("{occupied:?}").contains("Refused"))` — a Debug-text assertion on `NodeCreation`, counted among the eleven but invisible to the check. The check would pass with four prose assertions still standing.

`docs/engineering-rules.md:373` ("Checks need evidence that they bite") requires a representative forbidden fixture for exactly this reason.

**Recommendation: fix.** Make the item a multi-line-aware scan (or an expected-count assertion) and give it the negative fixture the rules document asks for.

### P9 — `Unblocks` claims a dependency the plan it names does not carry — **major**

`Unblocks` says this plan unblocks "the `bind_scope` hardening in `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`, which will read walk refusals from the sandbox helper and should read a variant rather than a sentence". That plan's `Sequenced after (2026-09-09)` line (`:8`) names only `agent-plans/2026-09-09-anchored-walk-to-threshold.md`, and its amended T2 (`:65-84`) is "holding the scope source, taking the directory-or-file decision through the held descriptor rather than through `fs::metadata` on the pathname, and naming `descriptor_path()` as the mount source". Nothing in T2's requirements (`:100-106`) or T3 reads a refusal's class; the operations it names — `Directory::open`, an inspect, `descriptor_path()` — either succeed or are refused, and the helper reports the refusal rather than branching on it. `crates/giwri-sandbox/tests/anchored_walk_reachability.rs` is the witness of what that side actually needs, and it inspects no error at all.

`Unblocks` is read as a sequencing fact by whoever decides what to authorize next.

**Recommendation: fix.** Soften to "would improve", or cite the sentence in the TOCTOU plan that needs a variant. As written it asserts a blocker that plan does not have.

### P10 — The process-module evidence row cites three test lines and two sites that are not process results, and misses the one real consumer — **minor**

The row reads: "Its consumers match real kernel kinds: `supervision.rs:158,168,592,606,706` (`ExecutableFileBusy`, `BrokenPipe`, `NotFound`, `TimedOut`)". On `c463403`: `supervision.rs:592`, `:606` and `:706` are below `#[cfg(test)]` at `supervision.rs:371`; `:158` (`WouldBlock`, not in the plan's kind list) and `:168` (`BrokenPipe`) both inspect `pipe.write(...)`, a plain `std` write on a `ChildStdin`, not a `giwri-threshold::process` result.

The production consumer of a process-module result that does branch on kind is `crates/giwri-sandbox/src/failure.rs:531-540`, `SandboxError::unstartable`, reached from `unsandboxed.rs:141-142` and `linux_namespaces.rs:147-150` with the `io::Error` that `Supervised::start`/`start_telling` returned out of `start_leading_group`. Its own comment at `:528-529` — "The transient case is retried before it ever reaches here — see `crate::supervision` — so arriving with `ETXTBSY` means it persisted" — is the closest thing in the workspace to D2's stated trigger, and phase 1 item 2 should be pointed at it.

**Recommendation: fix** (evidence only). D2's *decision* is bounded and correctly structured — five public entry points (`process.rs:189, 257, 307, 353, 544`) and four external call sites — and item 2.4 specifies both branches, so the "decide by measurement" item is not unbounded. Only the row it rests on is wrong.

### P11 — Item 5.2 names the wrong coverage gate — **minor**

"Every new variant's `Display` arm and every `From` arm is reached by the phase-1 pins, which is what keeps the gate at 100% functions." A `Display`, a `From` and a `source` impl are one function each however many match arms they hold, so the function gate (`scripts/coverage.sh:51`, `--fail-under-functions 100`) is satisfied by a single call. An unreached arm costs *lines* and *regions*, and the line gate is the strict one: `coverage.sh:63-68` fails on any `DA:<line>,0` in the lcov export — exactly zero uncovered lines — while regions sit at 99 (`:52`).

Worth also stating in the plan: `coverage.sh:50` runs `--lib`, so nothing in `crates/giwri-threshold/tests/` or `crates/giwri-sandbox/tests/` contributes coverage, and a variant reachable only from an integration test is an uncovered line.

**Recommendation: fix.** One sentence, but it is the sentence that tells the executor which gate a missing pin trips.

### P12 — Scope's illustrative list names a refusal the walk does not mint, and contradicts the evidence table on `ErrorKind::Other` — **minor**

Scope: "the walk mints twelve refusals of its own — a symbolic link at a component, two resolutions that disagree, an identity that changed under a hold, a remainder that is not ordinary names". Three of the four are real (`:1393`, `:1442`/`:1206`/`:1226`, `:1578`). The first is not: a symbolic link at a component is refused by the kernel's `ELOOP` through `O_NOFOLLOW`, which is why the test asserts it as an errno (`:2184`, `assert_eq!(refused.raw_os_error(), Some(Errno::ELOOP as i32))`). The only minted refusal that mentions a symbolic link is `:1023`, in `read_symlink`, and it refuses an object that is *not* one.

Scope also says the six `other` sites carry "no `ErrorKind` at all"; the evidence table says "six use `other`, which is `ErrorKind::Other`". The second is right.

**Recommendation: fix.** Replace the first item with one of the eight real minted refusals — the fresh directory that was replaced (`:751`) is the most characteristic.

### P13 — The evidence table is stale, and its counts are stated as established rather than as re-derivable — **minor**

The table header says "Measured on `c690984`. The walk is measured in its present home, `crates/giwri-engine/src/anchored_walk.rs`; line numbers move with the relocation and are re-derived at execution." At `c463403` the prerequisite has landed (`agent-plans/2026-09-09-anchored-walk-to-threshold.md` is `Status: Complete`), so the stated home no longer exists, and the caveat covers line numbers but not the counts the table states as facts. Re-derived:

- **Twelve minted sites, six of them `other` — holds.** `:751, :1206, :1226, :1393, :1442, :1656` are `io::Error::other`; `:891, :1023, :1169, :1412, :1415, :1578` are `io::Error::new`. D6's renames in the relocation changed no count and no message.
- **`io::Result` signatures: 44 → 42** on the walk (`grep -c "io::Result" crates/giwri-threshold/src/anchored_walk.rs`; all 42 are on `fn` lines and all are above the `#[cfg(test)]` at `:1659`). `git show c690984:crates/giwri-engine/src/anchored_walk.rs | grep -c "io::Result"` → 44, so the drift is real and the plan's "44 `io::Result` signatures become `Result<T, WalkError>`" in D2 is now two too many.
- **`NodeCreation` is at `:305`, not `:341`.**
- **Process module: 6 lines, unchanged**, and no minted string error in the file.

**Recommendation: fix.** Re-measure the table at the snapshot the plan is executed from and say that the counts, not only the line numbers, are re-derived.

---

## Questions

**Q1 — Is a walk refusal's wording actually free to improve, given that it reaches record bytes?** Scope and D6 argue the point of the type is that "the wording is free to improve". But `publish.rs:353-371` encodes `Refusal` as a record body with a `message` member (`member("message", CanonicalJson::string(&self.message))` at `:360`), and `Refused::refused_at` fills that member from the walk refusal's `to_string()`. Nothing in the workspace pins those exact phrases as a fixture — `grep -rn` for "left exactly as it is", "neither resolution is trusted", "changed identity", "ordinary names", "disappeared before removal" across `crates` and `docs` finds no hit outside the walk itself — and past records are immutable, so no identity is at stake. But the plan should say this, rather than leave a reader to establish that "free to improve" does not mean "free of durable consequence".

**Q2 — Should `From<io::Error> for WalkError` exist at all?** P7 notes that every `?` inside the walk needs one. The cost is that any `io::Error` in scope silently becomes a walk refusal, including one that did not come from the walk — the shape `name_acquisition.rs:229` already demonstrates in the other direction. An explicit constructor per operation avoids it at the price of touching all 49 sites. There is not enough evidence in the snapshot to say which is right; it is a decision the plan should make rather than a defect.

---

## What was verified and held

- **Twelve minted `io::Error` sites, six of them `io::Error::other`** — holds exactly, at the lines listed in P13. D6's renames in PR #104 (`open_beneath`, `create_beneath`, `beneath`) changed no minted message and no count.
- **Eleven `contains(` assertions** — holds, at `:1742, :1755, :1777, :1781, :1815, :1966, :2047, :2482, :2566, :2731, :2825`. Ten read a refusal's `Display`; the eleventh (`:1966`) reads `Debug`. The plan's three exemplars are all present, at their new offsets.
- **The process module mints nothing of its own** — holds. No `io::Error::other` or `io::Error::new` in `crates/giwri-threshold/src/process.rs`; six `io::Result` lines at `:116, :189, :257, :307, :353, :544`, all production.
- **`giwri-threshold` may depend on no GIWRI crate** — holds, and is enforced: `crates/giwri-threshold/Cargo.toml` names only `nix` and `tempfile`, and `docs/engineering-rules.md:263-289` records the rule and that `scripts/rules-check.sh` reads through `package =` renames and `{ workspace = true }` to hold it.
- **No `thiserror` anywhere in the workspace** — holds.
- **No consumer downcasts a walk error.** The workspace's only `downcast_ref` is `name_acquisition.rs:132`, on a `Substituted` test seam, not on an `io::Error` source chain.
- **`check.sh:33` is `./scripts/coverage.sh`** — holds exactly, and `check.sh` does not run `portable-check.sh` or `dylint.sh`, so phase 5's split of the three is right.
- **D2's process-module decision is bounded**, not an open-ended measurement: five public entry points and four external call sites (`hermetic_store_tooling.rs:223`, `git_provenance.rs:716`, `supervision.rs:23`, `giwri-sandbox-helper.rs:270,943`), with both branches of the decision specified in item 2.4. Only its evidence row is wrong (P10).
- **Layout (step 10).** No review residue above the cut: the plan contains no occurrence of "round", "finding", "superseded", "probe" or "review". It has no `## Review history` section yet, which is correct for a plan with no rounds; the first fold must add it as the last top-level section and keep the transitions there.
- **Planning-rule conformance.** Title and the three required metadata lines present; `Consumes` / `Unblocks` / `Does not implement` used and materially clarifying; checklist in five numbered phases, 21 items; phase 1 is tests-first and phase 5 is the validation suite with `cargo fmt`, `rules-check.sh`, `check.sh`, `portable-check.sh`, `dylint.sh` and `cargo clean`. `CLAUDE.md` §Planning is satisfied.
- **The prerequisite is satisfied.** `agent-plans/2026-09-09-anchored-walk-to-threshold.md` is `Status: Complete`, and the walk is in `giwri-threshold` at the reviewed snapshot, so `Consumes`'s "must be Complete first" is met — it is only the measurement that was not refreshed (P13).

---

## Convergence assessment

| signal | reading at round 1 |
| --- | --- |
| Blocking findings per round | 1. No trend yet; the single blocker is an evidence failure, not a design failure, and is cheap to close by re-derivation. |
| New findings per round | 13 (1 blocking, 7 major, 5 minor) plus 2 questions. High for a 21-item plan, but concentrated: eight of the thirteen are one of two things — the evidence table was never re-measured, or a decision was stated in two incompatible forms. |
| Second-order share | 0 of 13. No prior fold exists. |
| Checklist item count | 21, in five phases. Small; well inside the "split the plan" threshold and not a candidate for splitting. |
| Premise failures | Not applicable to the reviewer this round, but three of the plan's own premises fail against the snapshot: the consumer row (P1), the process-consumer row (P10) and the `io::Result` count (P13). Two of the three were already false at `c690984`. |
| Findings per decision | D4 accrues two (P3, P4); D1/D5 accrue two (P2, P5); D2/D3 accrue two (P7, P10). No decision is yet at three, so nothing has crossed into "question the decision" — but D4 is the one to watch. |
| Unmeasured premises carried forward | None. Every finding here is settled by reading the snapshot; no spike is warranted. |

**Recommendation: another round.** The plan is small, its mechanism is right, and the defects are of a kind a single careful fold closes. Two things should govern that fold, both from §2's "Between rounds" requirement:

1. **Re-derive before editing.** P1, P10 and P13 exist because the plan's evidence was carried forward from a snapshot it was measured on and never re-checked. The fold's first act should be to rebuild the evidence table at the snapshot it will execute from, and to enumerate the real consumer set (P1) and the real test surface (P6) before touching any decision that is sized from them.
2. **Re-decide D4 rather than patch it.** P3 and P4 are both consequences of one choice — that a progress axis becomes two reason variants. A fold that adds a `created()` special case to the existing D4 will produce a third finding against the same decision next round, which is the signal the assessment names. Re-open it as a decision with the options enumerated: a second axis on the type, a retained separate `NodeCreation`, or absorption with the progress question answered explicitly — and record why the chosen one is right.

If round 2 arrives with D4 patched rather than re-decided, the next assessment should read as **question the decision**, not another round.

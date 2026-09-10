# Plan: the descriptor-anchored walk moves to the crate that owns the boundary

**Date:** 2026-09-09
**Status:** Complete
**Scope:** `crates/giwri-engine/src/anchored_walk.rs` is the repository's descriptor-anchored filesystem mechanism — per-component `openat(O_NOFOLLOW | O_DIRECTORY)`, creation through the descriptor a descent produced, and no re-resolution of an inspected name. It is the mechanism `giwri-threshold` was created to hold, and it lives in a crate the one site with a live defect of exactly its kind cannot reach: `giwri-engine` depends on `giwri-sandbox`, so the sandbox helper's `bind_scope` cannot use it. This plan moves the mechanism to `giwri-threshold`, leaves the two policy types behind in the engine, and changes no behavior anywhere. It is a relocation rather than a redesign — no call is added, removed, or reordered — but it is **not byte-mechanical**, and an earlier draft of this plan was wrong to claim it was. Four classes of edit are unavoidable inside the moved body, each enumerable and each required to be visible in review: the platform crate is spelled `posix` in the engine and `nix` in the destination; `pub(crate)` items widen as far as the engine consumes them; three intra-doc links break; and exactly three functions are renamed — `open_engine_private_beneath`, `create_engine_private_beneath` and the private `engine_private_beneath`, which are kernel mechanism wearing an engine name and are named nowhere outside the module. Every *type* that carries GIWRI vocabulary stays behind. Nothing else in the moved body changes. Outside it, one Publish test is rewritten to force its outcome from real filesystem state instead of a `#[cfg(test)]` hook that cannot cross a crate boundary — measured, not assumed.
**Consumes:** `crates/giwri-engine/src/anchored_walk.rs` and its sixteen consumer modules; `agent-plans/2026-09-08-os-boundary-crate.md`, whose `Does not implement` names this as the next plan; `DEFERRED.md` entries "Race-resistant descriptor-relative boundary containment" (Completed — the entry that produced the module), "Descriptor-based scope binding (TOCTOU)" and "Descriptor-anchored lookup of an expanded materialization-cache entry" (both Pending), and BCAW-M4 inside the `publish.rs` decomposition entry at `DEFERRED.md:503`, which already records a decision about `EnginePrivateLocation`; `docs/boundary-summon-semantics.md` §5.1, which records the anchor model; `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs` `bind_scope`, as the consumer that motivates the move but is not changed by it.
**Unblocks:** the hardening half of `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`, which becomes *hold, `fstat`, `descriptor_path()`* instead of building a descriptor mechanism inside the sandbox helper; the `DEFERRED.md` materialization-cache anchoring, whose own entry says it waits only for "a slice of its own"; any later filesystem crossing on the sandbox side of the dependency edge; a possible future boundary lint for path re-resolution, on the model of the process rules; and `agent-plans/2026-09-09-threshold-typed-refusals.md`, which gives the boundary crate a refusal type per module and must wait for the walk to be in the boundary crate first — the reason the walk's tests assert on error prose is that every refusal it mints is an `io::Error`, and round 4 of this plan's review is where that was named.
**Does not implement:** the TOCTOU exploit measurement (T0 remains that plan's, and is not this plan's to pre-empt); the `bind_scope` hardening itself, which needs T0's result first; the materialization-cache lookup change; the capture-allowlist plan's reserved-grammar consolidation; a filesystem dylint rule; any new filesystem semantics, any new authored surface, and any behavioral change whatsoever.

## The claim under test

> Moving the mechanism changes nothing about what it does. Every behavior that held in `giwri-engine` holds identically in `giwri-threshold`, and the only observable difference is which crates can reach it.

The edits the move *does* require are listed in Scope and enumerated in phase 2. They are changes of spelling, visibility, linking and naming — none of them changes what a call does. A reviewer's job is to confirm that every hunk in the moved body falls into one of those four classes, and to treat any hunk that does not as a defect.

A relocation that quietly alters behavior is the failure this plan is shaped against. `CLAUDE.md` states the governing rule: when refactoring behavior intended to remain semantically unchanged, preserve the existing behavioral contract with tests *before* replacing the old path.

## What is established, and how

Every claim the plan rests on was measured on `c690984` rather than recalled. Anything not listed here is a question for the work, not a premise of it.

| Claim | Evidence |
|---|---|
| The mechanism exists and is descriptor-anchored | `crates/giwri-engine/src/anchored_walk.rs`, 3,034 lines; module doc states the one-resolution rule and the three properties callers depend on |
| The sandbox cannot reach it | `crates/giwri-engine/Cargo.toml` declares `giwri-sandbox`; the edge runs engine → sandbox, so nothing in the sandbox may name an engine module |
| No new crate edge is needed, but the existing one is **Linux-gated** | `crates/giwri-engine/Cargo.toml:34` opens `[target.'cfg(target_os = "linux")'.dependencies]`; `giwri-threshold` is declared inside it at `:39`. The line alone is misleading: the table it sits in is what drives the re-export question in phase 3 |
| The sandbox already reaches the destination | `crates/giwri-sandbox/Cargo.toml` declares `giwri-threshold` unconditionally, for the portable check's sake |
| One production coupling to GIWRI vocabulary | The only non-test GIWRI import in 3,034 lines is `giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS`, used by `ReservedNamePolicy` and nothing else |
| The policy type does not thread into the mechanism | `ReservedNamePolicy` is a standalone enum with two predicates; no `Directory` method takes one. The module doc at :62 already calls it "the single exception … carried here rather than" belonging here |
| Sixteen consumer modules, all in the engine | `grep anchored_walk::` across `crates/`. A grep of call sites is **not** a sound inventory — it cannot see a `use` continuation line, and misses `AccessState` (`publish_mutation.rs:60`) and `AnchoredDirectory` (`runtime_cache_reclamation.rs:117`). The move list in phase 2 is derived from the module's own declarations instead |
| `mount` can take a held descriptor | `Directory::descriptor_path` exists for "handing to something that takes a pathname and nothing else", and states why `/proc/self/fd/<n>` is not a second resolution |
| `/proc` resolves where `bind_scope` runs | The helper binds scopes at :388, mounts the sandbox's own `/proc` at :406 and pivots at :727; the `/proc/self/uid_map` write at :240 is at the same stage and works, so the host `/proc` is still in the cloned mount table |
| The engine is already Linux-only, undeclared | The **first** cause is not `renameat2`: `mod git_provenance;` (`lib.rs:205`) is ungated and `git_provenance.rs:716` calls `giwri_threshold::process::collect_output` — a Linux-gated dependency — unconditionally, so the engine already cannot resolve off Linux. `nix` 0.31.3 additionally gates `renameat2` on `all(target_os = "linux", target_env = "gnu")`, which `exchange_within` uses under an ungated `mod anchored_walk;` (`lib.rs:198`). Both are pre-existing and neither is created by this move |
| The engine is outside the portable check | `scripts/portable-check.sh` runs one command: `cargo check -p giwri-sandbox --target "${TARGET}"` |

The last two together are why the gating question below is a *declaration* of an existing constraint rather than a new restriction.

## Decision record

Ratified by the owner on 2026-09-09 in conversation, on the recommendations
below. The reasoning is kept because a decision whose reason is lost is a
decision that gets relitigated.

**D1 — the module keeps the name `anchored_walk`.** `giwri_threshold::anchored_walk`
is what every consumer already spells, so the sixteen import rewrites are purely
a crate-path change. `filesystem` would have matched `process` as a subject name
at the cost of renaming something whose current name already states its
responsibility.

**D2 — the module is gated `#[cfg(target_os = "linux")]`, as the crate's other
module is, and the residual is stated rather than solved.** The gate is required:
`scripts/portable-check.sh` reaches `giwri-threshold` through `giwri-sandbox`, and
an ungated module referencing `nix` fails that check. The gate is also *broader*
than the module's true constraint, which is linux-gnu — `nix` gates `renameat2`,
which `exchange_within` uses, on `all(target_os = "linux", target_env = "gnu")`.
Gating that one method more narrowly would make a musl build possible for
everything else, and nothing builds musl today; inventing a configuration nobody
has asked for is the worse trade. The module's documentation states the residual
so the next reader of a musl build failure finds the answer beside the cause.

**D3 — all sixteen consumers are repointed; no re-export shim.** A
`pub use giwri_threshold::anchored_walk::…` in the engine would leave the
consumers untouched and leave the engine looking like the mechanism's owner,
which is the confusion the move exists to end. `crates/giwri-engine/src/lib.rs:332`
re-exports three names — `EnginePrivateLocation`, `NodeState` and
`ReservedNamePolicy`; D8 decides what becomes of that line.

**D4 — this move is sequenced before the TOCTOU plan's T2, and independently of
its T0 and T1.** See "Sibling plans" for what that changes and what it does not.

### Settled by measurement and by the owner on 2026-09-09

**D5 — the cross-module tamper hook is deleted, and the test it served is
rewritten against real filesystem state.** The difficulty is that the
`#[cfg(test)]` seams cannot cross a crate boundary, so after the move
`publish.rs:7957`'s racing test would silently stop racing. A spike settled it,
and the answer was not one of the four options the fold proposed —
`agent-plans/2026-09-09-publish-partial-without-tamper-spike.md` records it in
full.

What the spike established:

- `AFTER_MKDIR` has **exactly one** cross-module user, and the branch it forces
  (`!made_this`) is **already covered** by `anchored_walk.rs`'s own in-module
  test at :2132, which travels with the module and keeps its `#[cfg(test)]`
  reach inside whatever crate it lands in. So **no `testing` feature is needed
  on `giwri-threshold` under any option.** The boundary crate stays
  dependency-free and hook-free.
- The Publish accounting the test actually asserts — `Ok`, `keyword() ==
  "partial"`, `created()` containing `destination/src` — reproduces from
  ordinary filesystem state: pre-occupy the materialization cache's expansion
  directory for the bytes of `src/lib.rs`, so `src` is created fresh and pushed
  to `created` and then that one value cannot be expanded. The replacement
  passes and fails under mutation.
- `BEFORE_DESCENT` and `BETWEEN_RESOLUTIONS` were never a problem: both are
  used only inside the module and move with it.

Two things are lost, and are accepted rather than papered over. The
`"left exactly as it is"` refusal-message assertion cannot be reproduced —
`made_this`'s three questions are kernel guarantees for a real `mkdirat`,
measured across plain ext4, setgid, sticky, default-ACL and tmpfs — but that
string is what the in-module test at :2132 asserts, and asserting a *walk*
refusal from a *Publish* test was a reach across a boundary this move exists to
draw. And the `NodeCreation::Incomplete` accounting arm loses its cross-module
assertion; the only honest route to it, `RLIMIT_NOFILE` exhaustion, works
exactly but is process-wide and broke an unrelated test at default parallelism.
Line and function coverage do not depend on it.

**D6 — `EnginePrivateLocation` stays in the engine.** This reverses the
plan's own previous answer, and the reversal is the more interesting record.
The type was read as mechanism wearing an engine name, on the strength of the
second paragraph of its documentation, which describes resolving a remainder
through a held descriptor rather than re-splitting a joined pathname. The first
paragraph says what the type is *for*:

> The split is the whole content of the type, and it exists because the two
> halves carry different authority. The root is a claim — an operator ran
> `giwri` against this project, or a conformance harness pointed the engine at
> this directory — and a claim is honoured, links and all, because a project
> reached through a symbolic link is still that project. The remainder is
> nobody's claim: it is `.giwri/runtime` and the names beneath it, spelled out
> of this crate's own constants, so the only thing that may stand at any
> component of it is the directory the engine put there.

Put D7's test to that. The type knows what a claim is, knows the remainder is
`.giwri/runtime`, and knows which half is honoured symlinks-and-all against
which half must be the directory the engine itself put there. That is an
authority policy stated in GIWRI's vocabulary, and the descriptor discipline is
how it is enforced rather than what it is. It stays, by the same test that keeps
`ReservedNamePolicy`.

The functions that share its name do **not** stay with it, and an earlier
version of this decision was wrong to say they did. `open_engine_private_beneath`,
`create_engine_private_beneath` and the private `engine_private_beneath`
(`:1336`, `:1353`, `:1357`) are inherent methods of `AnchoredDirectory` — a
type that moves, and Rust admits no inherent `impl` on another crate's type.
`engine_private_beneath` reads `Directory.held`, `Directory::fd`,
`AnchoredDirectory::last`, `FRESH_DIRECTORY_MODE` and `beneath_without_symlinks`,
all private to the moved body, and calls the `#[cfg(test)]` seam
`tamper_between_resolutions` at `:1380`; the nine tests at `:2800-3025` that
exercise the three set `WITHOUT_OPENAT2` and `BETWEEN_RESOLUTIONS`. Keeping them
in the engine would mean five new boundary-crate API items for one caller and
two `#[cfg(test)]` seams consumed across a crate boundary — the F1 defect the
spike closed, back one level down.

Put D7's test to the *functions* and the answer is plain: `engine_private_beneath`
takes a root and a remainder, opens the root the ordinary way, descends the
remainder no-follow, creates with `mkdirat` through the held parent, and
cross-checks the whole path against `openat2`. It knows nothing about GIWRI.
It moves, with its two wrappers and its nine tests, under names that carry no
engine vocabulary: `AnchoredDirectory::open_beneath`,
`AnchoredDirectory::create_beneath`, and the private `beneath`. None of the
three is named outside the module (measured: zero sites), so the rename's whole
cost is inside the moved body. `EnginePrivateLocation::open` and `::create`
(`:1664`, `:1673`) become the engine's two-line composition over them, which is
the shape the split takes wherever policy and mechanism meet.

`DEFERRED.md:503`'s BCAW-M4 reached the same conclusion, and nothing here
overturns it. Note for accuracy that BCAW-M4 is a *carried finding* under a
`Pending` entry rather than a ratified decision, so it is corroboration and not
authority; the argument above stands on the type's own documentation.

**D7 — what moves is decided by subject, and the test is applied to every
item, not only the ones a consumer happens to name.** One question decides each:
*does this know anything about GIWRI, or only about the kernel?*
`ReservedNamePolicy` knows what `.giwri` means to a project, and stays.
`EnginePrivateLocation` knows what a claim is, and stays. A `Directory` knows
only how to hold a descriptor and refuse a symbolic link, and moves. A function
that opens a remainder beneath a root without following a link knows nothing
about what the remainder is *for*, and moves under a name that says so (D6).

The set the test must cover is larger than the twenty-six `pub(crate)` items
this plan first named. Forty-four items are already `pub`, and moving the module
makes every one of them boundary-crate API without anyone having asked whether
it should be; and the genuinely ambiguous items are neither — they are private
constants. `FRESH_DIRECTORY_MODE` (`0o755`) and `OWNER_EXECUTE` (`0o100`) encode
GIWRI's answer to what a created directory and a preserved file may permit, and
one of them cites `docs/portable-tree-and-effect-semantics.md`, which is a
GIWRI semantics document rather than a kernel manual. Whether a mode policy
belongs in the crate that owns *how* to set a mode is exactly the question this
test exists to ask — and for these two the answer is forced rather than chosen.
Every reader of both is mechanism that moves: `FRESH_DIRECTORY_MODE` at `:790`
(`settle_fresh_directory`) and `:1416` (`beneath`), `OWNER_EXECUTE` at `:929`
(`read_file`). A constant read only by moving code cannot stay behind without
the mechanism taking the mode as a parameter, which is a signature change Scope
forbids. They move, and the citation of `docs/portable-tree-and-effect-semantics.md`
beside them moves too, as the record of where the number came from.

**D9, D10, D11 — three questions raised in review, ratified by the owner on
2026-09-09 on the recommendations below.** Named here rather than left implicit
in checklist items that cannot be executed without them.

- **D9 (item 1.6): from what output are the two crates' coverage figures read?**
  `scripts/coverage.sh` prints a per-file table, and the repository gate is a
  workspace total; there is no per-crate figure to record. *Ratified: the
  item says to sum the per-file rows under `crates/giwri-engine/src/` and
  `crates/giwri-threshold/src/` separately, and to record the workspace totals
  beside them, because the workspace total is the number the gate actually
  enforces.*
- **D10 (item 1.5): is the sandbox's reachability witness a `#[cfg(test)]` use
  in the library, or an integration test?** A `#[cfg(test)]` `use` must be a real
  use — an unused import is denied under `-D warnings` — which means constructing
  a `Directory`, which means a temporary directory inside a library test.
  *Ratified: an integration test under `crates/giwri-sandbox/tests/`, which
  is the shape `giwri-threshold/tests/auto_reaped_children.rs` already uses and
  which touches no library code. `scripts/coverage.sh` runs `--lib`, so an
  integration test is invisible to the coverage gate — right for a witness that
  exists to compile, and one more reason to prefer it. Item 1.5 is written to
  it.*
- **D11 (item 1.2): is the no-GIWRI-dependency assertion scoped to
  `giwri-threshold` alone, deliberately?** `giwri-domain` has a comparable
  property. *Ratified: scope it to `giwri-threshold` and say the scope is
  deliberate — it is the crate whose position beneath every consumer invites the
  dependency, where `giwri-domain`'s freedom from I/O is already enforced by
  `scripts/portable-check.sh`. Extending it is a later question, not this
  plan's.*

**D8 — the engine's re-export shrinks rather than gates.** Measured: outside
`giwri-engine`, only `EnginePrivateLocation` is named at all — `giwri-cli`'s
`reclaim_command.rs:30,172` and one doc link. `NodeState` and
`ReservedNamePolicy` are public surface no external consumer uses. And nothing
prevents `giwri-cli` from naming `giwri-threshold`: it already depends on
`giwri-sandbox`, which depends on it, so the missing edge is a manifest line
nobody has needed. So there is no gating decision to take. The two unused
re-exports are deleted as dead surface, and the line keeps only
`EnginePrivateLocation`, which stays in the engine (D6) and is the engine's own
vocabulary. `giwri-cli` is untouched.

## Sibling plans

**`agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md` (Not Started).** Its T0 is a real-kernel exploitability measurement against the *unmodified* helper; it touches no source and is blocked by nothing here, so it may run before, during, or after this plan. Its hardening half is what this plan changes: with the mechanism reachable, descriptor-anchored binding becomes holding the scope source, taking the dir-vs-file decision through the held descriptor, and passing `descriptor_path()` as the mount source — rather than building a descriptor mechanism inside the helper that would later be relocated. That plan's round-2 review already flagged the sequencing question ("if the TOCTOU hardening lands descriptor-anchored mount attachment inside `bind_scope` first, the filesystem slice inherits a mechanism it must then move"). This plan answers it: the move goes first, and T0 is independent of both. *That plan is updated by this one, not superseded — its measurement discipline is untouched.*

**`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` (Not Started).** It creates `crates/giwri-definition/src/reserved.rs` and moves `ENGINE_RESERVED_CAPTURE_SEGMENTS` there, noting today's fragmentation and that `anchored_walk.rs` is one of the importers. That import is exactly the one production coupling this plan leaves behind in the engine with `ReservedNamePolicy`. The two are compatible in either order, and each makes the other slightly smaller: after this plan, the moved mechanism imports nothing from `giwri-definition` at all, and `ReservedNamePolicy` is the only anchored-walk-descended thing their consolidation has to reach. *No change of substance is needed in that plan; a pointer is added so neither is executed in ignorance of the other.*

**`agent-plans/2026-09-08-os-boundary-crate.md` (Complete).** Its `Does not implement` says "which filesystem invariants follow, and in what order, is the next plan." This is that plan. A completed plan is a dated record of work done and is **not** edited: the forward pointer belongs here, in `Consumes`, rather than in a rewrite of history.

## The structural invariant this plan must not break

> `giwri-threshold` depends on no other GIWRI crate — in `dependencies` or in `dev-dependencies`.

The crate's own documentation states its position: "Beside `giwri-domain`, not beneath it… Neither depends on the other." That is what lets `scripts/portable-check.sh` reach it cheaply and what keeps it from becoming the dumping ground its position invites. The split of `anchored_walk` is therefore not a matter of taste: anything that needs GIWRI vocabulary **stays in the engine**, and that includes the tests. If a moved test needs `giwri_definition` or `giwri_domain`, the split is in the wrong place and the test stays behind with the type it exercises.

## Implementation checklist

### 1. Pin the contract, and make the new invariants fail first

The moved behavior is guarded by tests that already exist and must not change. What does not yet exist is a guard on the *structure*, and those are written red.

- [x] Record the full inventory of `anchored_walk`'s current tests (names, count) from a clean `cargo test -p giwri-engine` run, as the list that must survive the move intact.
- [x] Add a `scripts/rules-check.sh` assertion that `crates/giwri-threshold/Cargo.toml` names no `giwri-` crate in any dependency table, with a `rules-check.test.sh` fixture. Scoped to `giwri-threshold` alone, deliberately (D11); the assertion's comment says why and that widening it is a later question. **Red first:** confirm it fails against a manifest that names one, before the move gives it something to protect.
- [x] Land the replacement for `publish.rs`'s `a_directory_that_could_not_be_finished_is_still_a_path_this_attempt_established` **before the move**, from the spike's measured shape, and confirm it fails under the spike's mutation (forcing `established = false` must drop `out/src` from `created`). It is a better test in the engine's own crate whether or not the move follows, and landing it first means the move does not have to carry a test rewrite in the same diff. Comment loudly that it couples to the `expanded/<physical identity>` cache layout.
- [x] Record the `NodeCreation::Incomplete` accounting arm as a deliberate gap, with the spike's reasoning: the honest route is `RLIMIT_NOFILE` exhaustion, which works exactly but is process-wide and broke an unrelated test at default parallelism. A `DEFERRED.md` entry, not a silent omission.
- [x] Add a compile-level witness that the sandbox can reach the mechanism — an integration test under `crates/giwri-sandbox/tests/` that opens a `giwri_threshold::anchored_walk::Directory` on a temporary directory (D10). **Red first:** it does not compile today, and that failure *is* the defect this plan closes.
- [x] Run `scripts/coverage.sh` (no arguments) before any move and record both crates' figures (D9): sum the per-file rows under `crates/giwri-engine/src/` and `crates/giwri-threshold/src/` separately, and record the workspace totals beside them, so the after-figures are compared against measurement rather than memory.

### 2. Split policy from mechanism

- [x] Create `crates/giwri-threshold/src/anchored_walk.rs` (D1). The move list is derived from the module's declarations rather than from a grep of its call sites, because the latter misses `use` continuation lines: `Directory` (:491), `HeldNode` (:502), `AnchoredDirectory` (:528), `NodeState` (:154), `NodeIdentity` (:208), `AccessState` (:324), `ACCESS_BITS` (:314), `NodeCreation` (:341), `Created` (:379), `Exchanged` (:476), `WITHOUT_OPENAT2`, the free functions, the three `AnchoredDirectory` methods D6 renames (:1336, :1353, :1357) with their nine tests (:2800-3025), and the module documentation that argues for them. Re-derive the list against the tree at execution time and reconcile any difference before moving anything — it moved once already.
- [x] Leave `ReservedNamePolicy` and its `giwri_definition` import in `giwri-engine`, in a module of its own, with the **two** tests that exercise it against the authored Capture vocabulary (counted, not recalled).
- [x] Apply D7's one test to every remaining item — does it know anything about GIWRI, or only about the kernel? — and record the answer for each of the twenty-six `pub(crate)` items rather than deciding them one at a time during the move.
- [x] Gate the new module `#[cfg(target_os = "linux")]` (D2) and state the linux-gnu residual — `renameat2` behind `exchange_within` — in its documentation.
- [x] Declare the module in `crates/giwri-threshold/src/lib.rs` beside `process`, and extend the crate doc: the crate's subject was always "touching the operating system correctly", and a filesystem name resolved twice is the same class of defect as a process identifier reaped before it is signalled. Say that in one paragraph rather than leaving the second module unexplained.
- [x] Move the tests that belong to the moved types, and confirm against the invariant above that none of them needs a GIWRI crate. `tempfile` is already in `giwri-threshold`'s dev-dependencies.
- [x] Carry the four test seams across as ordinary `#[cfg(test)]` items — `AFTER_MKDIR`, `BEFORE_DESCENT`, `BETWEEN_RESOLUTIONS`, and `WITHOUT_OPENAT2`, whose injection point is a `#[cfg(test)]` block inside a production function body at `:1735` rather than a call to a tamper helper, and their thread-locals. All four are used only from inside the module once `publish.rs` stops reaching for one **and the three `beneath` functions move with their tests (D6)** — `tamper_between_resolutions` is called from `engine_private_beneath` at `:1380`, and the tests at `:2980` and `:3021` flip `WITHOUT_OPENAT2` and `BETWEEN_RESOLUTIONS`, so leaving those functions behind would consume two seams cross-crate. With them moved, `#[cfg(test)]` continues to reach every seam in the new crate. No feature is added to `giwri-threshold`, and its dependency-free surface is unchanged.
- [x] Leave `EnginePrivateLocation` in the engine (D6). Its `open` and `create` (:1664, :1673) become the engine's composition over the moved `AnchoredDirectory::open_beneath` / `create_beneath`. It is exercised by no test inside the module (measured: zero `EnginePrivateLocation::` sites in `anchored_walk.rs`; its 47 uses are other engine modules and `giwri-cli`), so no test moves on its account. `DEFERRED.md:503` needs no amendment.
- [x] Rename `open_engine_private_beneath` → `open_beneath`, `create_engine_private_beneath` → `create_beneath`, `engine_private_beneath` → `beneath` in the moved body (D6). Every site is inside the module: three declarations, the two `EnginePrivateLocation` callers, the doc references at :1275, :1351, :1573, :1663, :1672, and the nine tests. Rewrite the doc comments so they stop saying "engine-private" and say what the mechanism guarantees: the root is the caller's claim, every component of the remainder is descended no-follow. The rename class reaches three more places, each named so an executor does not have to choose between engine vocabulary in the boundary crate and a failing item 5.7: **(a)** the seven tests at :2800, :2832, :2858, :2877, :2893, :2919, :2939 whose names begin `an_engine_private_` / `the_engine_private_` are renamed `a_beneath_` / `the_beneath_` with the rest of the name kept, and the test inventory from item 1.1 records the old→new mapping so item 5.7 is checked against it; **(b)** the two production error strings at :1423 ("the engine-private path resolved to one directory…") and :1696 ("an engine-private path is a sequence of ordinary names") are reworded to drop "engine-private" — the assertions that read them, at :2928 and :3027, match the substrings "ordinary names" and "neither resolution is trusted", which survive — and this is the *only* string hunk the four-class rule admits; **(c)** the further doc reference at :2712 (`open_engine_private`, another name that does not exist) and the bare prose path `crate::runtime_cache_reclamation` at :1192, which is not a link but becomes false once the module leaves the engine, are rewritten.

### 3. Repoint the consumers

- [x] Rewrite the imports in all sixteen consumer modules, adding no re-export shim (D3).
- [x] Shrink `giwri-engine`'s public re-export at `lib.rs:332` per D8: delete `NodeState` and `ReservedNamePolicy`, which no crate outside the engine names, and rewrite the comment above it at `lib.rs:328` — "mechanism no signature exposes, so it stays inside the crate" stops being true the moment the mechanism is another crate's.
- [x] Leave `giwri-cli` untouched. With `EnginePrivateLocation` staying, the one type the CLI names from this re-export stays too, so no manifest edit and no call-site change is needed — the collapse of the re-export is a deletion of two unused names, not a redirection.
- [x] Widen the `pub(crate)` items the engine still consumes, per D7. Nothing is renamed in this item; the only renames are D6's three functions.
- [x] Repair the three broken intra-doc links in the moved body: the two `crate::`-relative links at :58, which resolve to the engine today and will not in their new home, and `[`Self::open_engine_private`]` at :1275, which is broken already (no such method; nothing runs `cargo doc`) and is rewritten by D6's rename anyway.
- [x] Delete `crates/giwri-engine/src/anchored_walk.rs`'s moved half; the file either becomes the policy module or is removed in favor of one.
- [x] Respell the platform crate in the moved body: the engine binds it as `posix` under its vocabulary rule, `giwri-threshold` names it `nix`, at twenty-eight measured sites. This is one of the four edit classes; every hunk it produces is a rename and nothing else. Moving the module out of the engine is what makes the alias unnecessary, which is the vocabulary rule being honored rather than worked around.
- [x] Confirm the engine's `posix` alias is still needed by what remains, and rewrite the feature justification at `crates/giwri-engine/Cargo.toml:47`, which explains `fs` and `dir` by naming `anchored_walk` — a module this crate will no longer have. Drop any feature only the moved code required.
- [x] Add `dir` to `giwri-threshold`'s `nix` features. The two sets differ by one: the threshold crate's is *wider* in seven features and missing exactly `dir`.

### 4. Say where the mechanism now lives

Two documentation edits were made when this plan was written rather than left for
its execution, because a plan that changes a sibling's shape must not leave the
sibling silent while it waits for authorization: the pointers into the two live
sibling plans, and the three `DEFERRED.md` entries that name the module by path.
They are not checklist items because they are already true.


- [x] `docs/boundary-summon-semantics.md` §5.1 records the anchor model but names **no** module and no path — `grep -rn anchored_walk docs/` is empty, so there is no path to update. Decide instead whether §5.1 should now name the mechanism's crate, given that the model it describes is about to be reachable from the sandbox as well as the engine. Naming it is the recommendation; a reader of §5.1 currently cannot find the code it describes.
- [x] `docs/engineering-rules.md` describes the boundary crate's subject; add the filesystem half.
- [x] `DEFERRED.md`: an entry for typed refusals in `giwri-threshold`, stating the diagnosis (twelve string-minted `io::Error`s in the walk, six with no kind; eleven substring assertions in its tests; consumers matching on whichever `io::ErrorKind` the walk chose) and naming `agent-plans/2026-09-09-threshold-typed-refusals.md` as the plan that closes it.

### 5. Validation

- [x] `cargo fmt --all --check`.
- [x] `scripts/rules-check.sh`, including the new assertion.
- [x] `scripts/check.sh` — architecture checks, pedantic Clippy with warnings denied, the full workspace suite, **and the coverage gate**: `check.sh:33` runs `./scripts/coverage.sh`, which takes no arguments. Running coverage separately after this pays for a second instrumented build of the whole workspace for nothing.
- [x] `scripts/portable-check.sh` — the gate that proves the new module's platform gating is right, and the one `scripts/check.sh` does not run.
- [x] `scripts/dylint.sh` over the whole workspace.
- [x] Compare the coverage figures `check.sh` produced against those recorded in step 1 — no second run. The moved tests move with their code, so both crates should hold; a drop means the split left a test behind or took one it should not have.
- [x] Confirm the recorded test inventory from step 1 survives, by name and count, across the two crates.
- [x] Run `cargo clean` in the worktree before reporting completion.

## Risks

**The coverage gate is the sharpest.** `giwri-threshold` currently holds 100% lines and functions over one module; it gains roughly 1,716 production lines and their tests at once. The tests move with the code, so the arithmetic should hold, but "should" is why step 1 records the before-figures and step 5 compares against them.

**A test that needs GIWRI vocabulary is a signal, not an obstacle.** If one is found mid-move, the answer is to leave it and its type in the engine, not to add a dev-dependency. The invariant is the point of the exercise.

**The diff is large and mechanical, which is the dangerous combination.** 3,034 lines moving between crates with sixteen import sites is exactly the shape in which a behavioral change hides unnoticed. The mitigation is that every edit to the moved body falls into one of the four classes named in Scope — the `posix`-to-`nix` respelling, the visibility widenings, three intra-doc links, and D6's three function renames. No signature, no order and no condition changes. A hunk that is none of those four is a defect.

An earlier draft claimed the diff would show only a module path, a gate and a removed type. It would not, and a plan that promises a cleaner diff than it can deliver trains its reviewer to wave through the hunks that do not match.

## Execution record

_Measured during execution on 2026-09-09, in the worktree at
`plans/anchored-walk-to-threshold`. Kept here so items 5.6 and 5.7 are checked
against measurement rather than memory._

### Test inventory before the move (item 1.1)

`cargo test -p giwri-engine --lib -- --list`: **871** tests, of which **39** are
`anchored_walk::tests::`. `cargo test -p giwri-threshold --lib -- --list`: **16**
tests.

The thirty-nine, as they stood:

- `a_created_file_carries_its_mode_and_bytes_from_the_descriptor`
- `a_created_symlink_holds_the_recorded_bytes_verbatim`
- `a_directory_emptied_beneath_the_walk_is_still_confirmed_and_removed`
- `a_directory_replaced_between_its_creation_and_its_proof_is_not_given_a_mode`
- `a_directory_swapped_in_before_the_descent_is_refused_with_its_contents_intact`
- `a_fresh_directory_lands_at_its_stated_mode_whatever_the_umask_is`
- `a_kernel_without_the_whole_path_resolver_still_refuses_every_link`
- `a_reader_classifies_and_consumes_through_one_descriptor`
- `a_recreated_leaf_is_refused_though_its_kind_device_and_inode_all_match`
- `an_advisory_lock_answers_with_the_hold_or_with_the_refusal`
- `an_anchored_descent_refuses_a_non_directory_component`
- `an_anchored_directory_refuses_a_parent_that_changed_identity`
- `an_engine_private_anchor_creates_the_remainder_it_is_asked_for`
- `an_engine_private_anchor_descends_the_whole_remainder`
- `an_engine_private_anchor_refuses_a_remainder_that_is_not_ordinary_names`
- `an_engine_private_anchor_refuses_a_symlinked_final_component`
- `an_engine_private_anchor_refuses_a_symlinked_intermediate_component`
- `an_engine_private_creation_refuses_a_link_at_a_component`
- `an_exchange_swaps_two_names_atomically_or_reports_that_it_cannot`
- `an_unsearchable_directory_refuses_every_question_asked_of_it`
- `descending_a_symlink_is_refused_rather_than_followed`
- `descent_classifies_every_node_kind_the_path_walk_can_meet`
- `directory_creation_coexists_with_a_directory_and_refuses_everything_else`
- `entry_names_omit_the_two_self_referential_entries`
- `identity_answers_absence_and_carries_refusals`
- `inspection_answers_the_kind_alone_and_refuses_absence`
- `one_held_directory_lists_the_same_entries_every_time`
- `reading_a_node_swapped_to_a_fifo_is_a_refusal_rather_than_a_hang`
- `reading_an_absent_symlink_is_the_kernels_own_refusal`
- `reading_through_the_descriptor_never_follows_a_link`
- `removing_an_absent_tree_names_the_disappearance`
- `resolutions_that_disagree_are_refused_rather_than_chosen_between`
- `the_byte_slice_reserved_name_check_agrees_with_the_str_one_and_never_panics`
- `the_component_walk_agrees_with_the_kernels_own_beneath_resolver`
- `the_engine_private_anchor_agrees_with_the_whole_path_resolver`
- `the_removal_recheck_refuses_a_different_object`
- `the_reserved_name_policy_agrees_with_the_authored_capture_vocabulary`
- `the_working_directory_and_the_filesystem_root_are_both_anchors`
- `unix_millis_carries_an_instant_and_refuses_the_unnameable`

Two stay in `giwri-engine` with `ReservedNamePolicy`:
`the_reserved_name_policy_agrees_with_the_authored_capture_vocabulary` and
`the_byte_slice_reserved_name_check_agrees_with_the_str_one_and_never_panics`.
The other thirty-seven move.

### Coverage after the move (items 5.3 and 5.6)

The same `scripts/coverage.sh`, run by `scripts/check.sh`:

| | files | regions | missed | region cover | functions | missed | lines | missed (summary) |
|---|---|---|---|---|---|---|---|---|
| `crates/giwri-engine/src/` | 56 | 70,345 | 607 | 99.14% | 3,628 | 0 | 42,102 | 7 |
| `crates/giwri-threshold/src/` | 2 | 3,160 | 51 | 98.39% | 178 | 0 | 1,527 | 1 |
| workspace `TOTAL` | | 147,999 | 1,135 | 99.23% | 7,821 | 0 | 90,616 | 13 |

The arithmetic holds, and holds exactly where it should. Regions: the engine
loses 2,558 and `giwri-threshold` gains 2,558; the old `anchored_walk.rs` had
2,681, and 2,558 + 81 (`reserved_name_policy.rs`) + 42
(`engine_private_location.rs`) is 2,681. Functions: 143 before, 130 + 5 + 8
after, and both crates stay at 100%. Workspace functions are 7,821 before and
after.

Two differences, both accounted for. One more region is missed workspace-wide
(1,134 → 1,135), inside the moved module, and the region gate is 99% against a
measured 99.23%. Twenty fewer lines are counted (90,636 → 90,616), which is the
rustfmt reflow the shorter names produce: `AnchoredDirectory::open_beneath(…)`
fits on lines that `open_engine_private_beneath(…)` had to be broken across.
Line and function gates are unchanged at 100%, and the lcov export reports zero
uncovered lines.

### D7 applied to every item (item 2.3)

The question is one: *does this know anything about GIWRI, or only about the
kernel?* Answered for every item of the module, not only the twenty-six
`pub(crate)` ones the plan first named.

**Stays in `giwri-engine`.** `ReservedNamePolicy` and its two predicates know
what `.giwri` means to a project, and consume `ENGINE_RESERVED_CAPTURE_SEGMENTS`
— now `crates/giwri-engine/src/reserved_name_policy.rs`, with the two tests that
exercise it against the authored Capture vocabulary. `EnginePrivateLocation` and
its nine methods know what a claim is and that the remainder is `.giwri/runtime`
spelled from the engine's own constants — now
`crates/giwri-engine/src/engine_private_location.rs`; its `open` and `create`
became two-line compositions over the moved `AnchoredDirectory::open_beneath`
and `create_beneath`, and `pub(crate)` on both is unchanged because the engine is
still their only caller.

**Moves.** Everything else, because everything else knows only the kernel:

- `Directory` and its twenty-four inherent methods, `HeldNode`, `NodeState`,
  `NodeIdentity`, `AccessState`, `NodeCreation`, `Created`, `Exchanged`,
  `AnchoredDirectory`, `DESCEND`, `ACCESS_BITS`, `absent_operation`,
  `ordinary_names`, `beneath_without_symlinks`, `taken`, `unix_millis`.
- `FRESH_DIRECTORY_MODE` (`0o755`) and `OWNER_EXECUTE` (`0o100`), the two
  genuinely ambiguous items, and the two the plan required to be asked
  explicitly. Both encode a GIWRI answer, and one cites
  `docs/portable-tree-and-effect-semantics.md`. The answer is forced rather than
  chosen: every reader of both is moving mechanism —
  `FRESH_DIRECTORY_MODE` in `settle_fresh_directory` and `beneath`,
  `OWNER_EXECUTE` in `read_file` — so leaving either behind would mean taking
  the mode as a parameter, which is a signature change Scope forbids. They move,
  and the citation moves with them as the record of where the number came from.
- The four test seams — `AFTER_MKDIR`, `BEFORE_DESCENT`, `BETWEEN_RESOLUTIONS`,
  `WITHOUT_OPENAT2` — and the `Tamper` alias, as ordinary `#[cfg(test)]` items.
  All five stay `pub(crate)`: with `publish.rs` no longer reaching for one and
  the three `beneath` functions moved with their tests, nothing outside the
  module names any of them, so the widening does not reach them.

**Visibility.** Nineteen widenings, `pub(crate)` → `pub`: `NodeIdentity` with its
four predicates, `Directory::entry_identity`, `AnchoredDirectory` with its
thirteen methods. Pedantic Clippy then required `#[must_use]` on the four
predicates and `# Errors` sections on nine methods that had none — the ordinary
consequence of an item becoming public API, and documentation rather than
behavior.

### Coverage before the move (item 1.6, D9)

`scripts/coverage.sh` on the pre-move tree, per-file rows summed by crate:

| | files | regions | missed | region cover | functions | missed | lines | missed (summary) |
|---|---|---|---|---|---|---|---|---|
| `crates/giwri-engine/src/` | 55 | 72,903 | 657 | 99.10% | 3,758 | 0 | 43,330 | 8 |
| `crates/giwri-threshold/src/` | 1 | 602 | 0 | 100.00% | 48 | 0 | 319 | 0 |
| workspace `TOTAL` | | 147,999 | 1,134 | 99.23% | 7,821 | 0 | 90,636 | 13 |

`anchored_walk.rs` alone: 2,681 regions, 50 missed (98.14%); 143 functions, none
missed; 1,306 lines. The summary's missed-line counts are the merge artifact
`scripts/coverage.sh` documents — the lcov export reports zero uncovered lines,
and the line gate passed on that.

### The seven renamed tests (item 2.9, D6, round 4's Q1)

| Before | After |
|---|---|
| `an_engine_private_anchor_refuses_a_symlinked_final_component` | `a_beneath_anchor_refuses_a_symlinked_final_component` |
| `an_engine_private_anchor_refuses_a_symlinked_intermediate_component` | `a_beneath_anchor_refuses_a_symlinked_intermediate_component` |
| `an_engine_private_anchor_descends_the_whole_remainder` | `a_beneath_anchor_descends_the_whole_remainder` |
| `an_engine_private_anchor_creates_the_remainder_it_is_asked_for` | `a_beneath_anchor_creates_the_remainder_it_is_asked_for` |
| `an_engine_private_creation_refuses_a_link_at_a_component` | `a_beneath_creation_refuses_a_link_at_a_component` |
| `an_engine_private_anchor_refuses_a_remainder_that_is_not_ordinary_names` | `a_beneath_anchor_refuses_a_remainder_that_is_not_ordinary_names` |
| `the_engine_private_anchor_agrees_with_the_whole_path_resolver` | `the_beneath_anchor_agrees_with_the_whole_path_resolver` |

The two remaining tests of the nine —
`a_kernel_without_the_whole_path_resolver_still_refuses_every_link` and
`resolutions_that_disagree_are_refused_rather_than_chosen_between` — carry no
engine vocabulary in their names and move unrenamed.

---

## Review history

_Everything below this line is the record of how the plan got its present shape. It is strippable: nothing above depends on it._

### Round 1 — `agent-plans/2026-09-09-anchored-walk-to-threshold-review-round-1.md`

Independent adversarial round against the plan at `527f327`, tree at `c690984`. Fourteen findings (4 blocking, 4 major, 6 minor) and four questions. Fourteen of the plan's claims were verified and held — including the structural invariant the whole split rests on, which round 1 checked exhaustively rather than taking on trust.

The round's own assessment names the pattern: eleven of the fourteen trace to one claim, that the move is byte-mechanical. It is not, and the plan now says so in its Scope rather than in a risk note nobody reads before writing code.

| Finding | Severity | Disposition |
|---|---|---|
| F1 `AFTER_MKDIR` and its sibling seams are `#[cfg(test)]` and cannot cross a crate boundary; `publish.rs:7957` consumes one cross-module | blocking | **fixed** — settled by spike rather than by the `testing` feature the first fold proposed. The seams stay `#[cfg(test)]` and move as ordinary items; the one cross-module use is deleted and its test rewritten against real filesystem state |
| F2 the "names in use" list is incomplete; `grep` cannot see `use` continuation lines | blocking | **fixed** — the move list is now derived from the module's declarations with line numbers, and phase 2 requires re-deriving it against the tree before anything moves |
| F3 the platform crate is `posix` in the engine and `nix` in the destination; 28 sites, no checklist item | blocking | **fixed** — named as one of the four edit classes, with its own item. The alias becoming unnecessary is the engine's vocabulary rule being honored, not worked around |
| F4 item 4.1 is not executable: `grep -rn anchored_walk docs/` is empty | blocking | **fixed** — §5.1 names no module, so there is no path to update. The item becomes a decision about whether §5.1 should now name one, with naming recommended |
| F5 26 `pub(crate)` items must widen; two carry engine vocabulary; `lib.rs:328`'s comment becomes false | major | **fixed** — D7, and an item that rewrites the comment. Engine-vocabulary items stay behind by the same test that keeps `ReservedNamePolicy` |
| F6 `EnginePrivateLocation` left undecided | major | **fixed**, after being wrongly closed twice — first by citing BCAW-M4 without reading the type, then by overturning BCAW-M4 on half the type's documentation. D6 now decides it from the first paragraph of that documentation, and BCAW-M4 is corroboration rather than authority |
| F7 D3's "keep their spelling" cannot hold: `lib.rs:332` is ungated and `giwri-threshold` is a Linux-gated dependency | major | **fixed** — D8. The evidence table's `Cargo.toml:39` row is corrected: the line was right, the table it sits in was missed |
| F8 `Status: Not Started` while items 4.3/4.4 are already applied on the branch | major | **fixed** — both ticked and marked _(done at authoring)_, with the reason: a plan that changes a sibling's shape must not leave the sibling silent while it waits for authorization |
| F9 "~1,250 production lines" is really ~1,585–1,716 | minor | **fixed** in Risks |
| F10 "three tests" is two | minor | **fixed** in phase 2 |
| F11 `coverage.sh` takes no arguments, and `check.sh:33` already runs it | minor | **fixed** — phase 5 no longer pays for two instrumented builds. This corrected a standing habit of the plan's author, not just the plan |
| F12 the threshold `nix` feature set is wider in seven features and missing only `dir` | minor | **fixed** — a one-word item replaces a reconciliation |
| F13 two `crate::` intra-doc links break on the move | minor | **fixed** — an item in phase 3, and one of the four named edit classes |
| F14 the engine is already unresolvable off-Linux via `git_provenance.rs:716`, a stronger cause than `renameat2` | minor | **fixed** — the evidence table now leads with the simpler cause and keeps `renameat2` as the second |

**Questions carried to the owner:** all four were settled on 2026-09-09, D5 by measurement (`agent-plans/2026-09-09-publish-partial-without-tamper-spike.md`) and the rest by ratification. The owner's direction changed two of the fold's own recommendations, and both changes were improvements:

- The fold recommended keeping `EnginePrivateLocation` in the engine on BCAW-M4's authority. The owner asked whether centralizing the boundary should reopen it, and it should: BCAW-M4 decided separability *within the engine*, which is not the question this plan asks.
- The fold's D7 option B — leave engine-named items behind as thin compositions — is retention rather than centralization, and was incoherent beside D6 the moment D6 moved. It is replaced by one test applied to every item: does this know anything about GIWRI, or only about the kernel?

D8 required no decision at all once measured: two of its three re-exported names have no consumer outside the engine, and the third is reachable directly by a manifest line nobody had needed.

### Spike — `agent-plans/2026-09-09-publish-partial-without-tamper-spike.md`

Dispatched to settle D5. Verdict `viable with caveats`, and it settled the question by dissolving it: the boundary crate needs no test feature under any option, because the branch the cross-module hook forces is already covered in-module by a test that travels with the code. Both losses are recorded above and neither is silent.

### Round 2 — `agent-plans/2026-09-09-anchored-walk-to-threshold-review-round-2.md`

Audited round 1's fourteen dispositions and attacked the material the first fold
added. **Nine of fourteen genuinely resolved**, five partly, none unresolved and
none reopened — each re-measured against the tree rather than read from this
plan's claims. Thirteen new findings (2 blocking, 6 major, 5 minor) and two
questions.

The cluster is the diagnostic. **D6 alone produced five of the thirteen** — N1,
N4, N5, N6 and N11 — and D6 is the one decision that was folded in between rounds
and therefore never reviewed before it was ratified. The process document's own
recommendation, that a fold is itself reviewable material, is what this round
demonstrates.

| Finding | Severity | Disposition |
|---|---|---|
| N1 the `EnginePrivateLocation` rename touches 85 occurrences across 13 files, against a Scope sentence claiming one Publish test changes outside the moved body, and no checklist item performs it | blocking | **dissolved** — D6 reversed. The rename does not happen, and the plan's largest single cost goes with it |
| N2 "all four" of round 1's questions claimed settled; Q2, Q3 and Q4 were not, leaving items 1.2, 1.5 and 1.6 unexecutable | blocking | **fixed** — the three are now D9, D10 and D11, each with a recommendation |
| N3 Scope's edit classes and Risks' edit classes are different lists; Risks still names the feature gate D5 deleted | major | **fixed** — one list of three, stated in Scope and referenced from Risks. The rename class is gone with D6 |
| N4 the rename class under-counts `create_engine_private_beneath`, `engine_private_beneath` and four doc references | major | **dissolved** — D6 reversed; all three stay in the engine as compositions |
| N5 BCAW-M4 is a carried finding under a `Pending` entry, not a decision | major | **fixed** — D6 says so explicitly and rests its argument on the type's documentation instead |
| N6 D6 quotes only the second paragraph of the type's doc; the first says the remainder is `.giwri/runtime` spelled from the engine's own constants, so D7's test says it stays | major | **fixed** — this is the reversal. The first paragraph is quoted in full and the test applied to it |
| N7 D7 was applied to the wrong set: 44 already-`pub` items become boundary API unexamined, and the ambiguous items are private consts the test never reaches | major | **fixed** — D7 now covers every item, and names `FRESH_DIRECTORY_MODE` and `OWNER_EXECUTE` as the two that must be asked explicitly |
| N8 thirteen references to the review history above the strip line, including a heading and four checklist items | major | **fixed** — the body states its facts on its own authority; the history is strippable as the process requires |
| N9 the F1 and F6 disposition rows describe the superseded fold | minor | **fixed** above |
| N10 `WITHOUT_OPENAT2` is a fourth seam, with a `#[cfg(test)]` block inside a production function body at `:1735` | minor | **fixed** — item 2.7 names four and notes the different shape |
| N11 the line figure is still a range | minor | **fixed** — ~1,716 |
| N12 `crates/giwri-engine/Cargo.toml:47` justifies `fs`/`dir` by naming a module the crate will no longer have | minor | **fixed** — an item rewrites it |
| N13 `Status: Not Started` with two `- [x]` items | minor | **fixed** — the two authoring edits are stated as prose above phase 4, not as ticked checklist items |

**Verified and held in round 2:** D8's exhaustive claim that `NodeState` and
`ReservedNamePolicy` have no consumer outside `giwri-engine`, including doc
links, macros and other crates' `tests/`; that the in-module test at
`anchored_walk.rs:2132` does assert `"left exactly as it is"`, at `:2163`; that
every declaration the move list cites exists at the line it cites; that the
replacement test's prerequisites all exist; and that the dylint boundary rules
are undisturbed by the move.

**Convergence:** blocking 4 → 2, findings 14 → 13, second-order share 10 of 13 —
above the threshold §2 names, meaning most of what round 2 found was created by
the fold rather than surviving the original plan. Round 2 recommends one narrow
round. The reversal deletes rather than adds, so what remains for a third round
is the bookkeeping this fold performed and the three new decisions D9–D11.

### Round 3 — `agent-plans/2026-09-09-anchored-walk-to-threshold-review-round-3.md`

Reviewed directly by the session that wrote the fold, at the owner's request.
Six findings (1 blocking, 3 major, 2 minor), all created by the round-2 fold:
a reversal is a fold too.

| Finding | Severity | Disposition |
|---|---|---|
| P1 D6 keeps three functions that are inherent methods on a departing type, read its private fields, and call a `#[cfg(test)]` seam — F1 one level down | blocking | **fixed** — D6 now applies D7's test to the functions: they are kernel mechanism under an engine name, and move with their nine tests as `open_beneath` / `create_beneath` / `beneath`. `EnginePrivateLocation::open`/`create` are the composition. A rename class of three names, all in-module, is restored to Scope |
| P2 D3, D8, items 3.3/3.4 still describe the fold that moved the type | major | **fixed** — D3 states the three re-exported names and defers to D8; D8 no longer has the CLI naming a relocated type; item 3.4 renames nothing |
| P3 "four classes" in one place, three in two others | major | **fixed** — four everywhere, and honestly: the fourth is P1's rename |
| P4 D7 leaves the mode constants as an open question whose answer is forced | major | **fixed** — every reader of both is moving mechanism; they move, with their citation |
| P5 item 1.5 prescribes a `cfg(test)` witness against D10's recommendation | minor | **fixed** — item 1.5 follows D10, with the `--lib` note |
| P6 a third intra-doc link at :1275 is already broken | minor | **fixed** — item 3.5 counts three |

**Convergence:** blocking 2 → 1 → 0 after this fold, second-order share 6 of 6
in round 3. Round 3 recommends one narrow round because P1 changes what moves.

### Round 4 — `agent-plans/2026-09-09-anchored-walk-to-threshold-review-round-4.md`

Independent round against `2f79b88`. All six round-3 dispositions confirmed
resolved against the tree; every count re-measured and held except one. Five
findings (0 blocking, 2 major, 3 minor).

| Finding | Severity | Disposition |
|---|---|---|
| Q1 seven moving tests are named `*engine_private*`; renaming the functions but not the tests forces a choice between engine vocabulary in the boundary crate and a failing item 5.7 | major | **fixed** — the rename item covers the seven test names with the old→new mapping recorded in the item 1.1 inventory |
| Q2 two production error strings at :1423 and :1696 say "engine-private"; the four-class rule would label the rewording a defect | major | **fixed** — admitted as the only string hunk of the rename class, with the surviving substrings named. The deeper cause — the walk refuses in `io::Error` prose — is now a plan of its own, `2026-09-09-threshold-typed-refusals.md`, pointed to from Unblocks and a `DEFERRED.md` item |
| Q3 "eleven tests" is nine | minor | **fixed** in five places; the author counted call sites, not tests |
| Q4 the doc-site list misses :2712, and :1192's prose path becomes false | minor | **fixed** — both in the rename item |
| Q5 D10's heading cites item 1.3 | minor | **fixed** — 1.5 |

**Convergence:** blocking 4 → 2 → 1 → 0 → 0; second-order share 5 of 5. Round 4
recommends freeze and execute; no fifth round.


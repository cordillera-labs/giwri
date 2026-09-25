# Plan review round 1 — `agent-plans/2026-09-17-capture-boundary-relation.md`

**Plan:** `agent-plans/2026-09-17-capture-boundary-relation.md` ("one Capture boundary relation, one reserved grammar")
**Snapshot:** `eff677d` ("docs(plan): split the capture-allowlist plan into three slices"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. `eff677d` is `main` at `1866f7e` plus plan documents only, so every code citation below is a citation of `main`.
**Round:** 1. This is a new review line, opened by the split the parent plan's round 6 recommended and the owner approved (`agent-plans/2026-08-29-plan-review-process-plan.md` §2, "Split branch"). There are no prior rounds for this line and therefore no lifecycle transitions; the parent's `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths-review-round-6.md` and the two sibling slices are read as context, not as outstanding state.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "Plan layout", "Convergence assessment", "Split branch")
**Verdict:** `findings` — 12 new findings (3 blocking, 3 major, 6 minor) and 2 questions.

The slice's central claim is **behaviour preservation**, and on the relation half it survives. I constructed the grant × selection table by hand against `crates/giwri-engine/src/capture_walk.rs:269-291` and `:335-340` and could not find a combination where the plan's `Disposition` mapping and its re-derived `conjoin` answer differently from today's `Participation` — `include` absent, `include = []`, excludes without includes, an exclude nested inside an include, an ancestor of an include, and every pairing through `RefinedBoundary` all reproduce. The `Unmapped`/`Excluded` split is genuinely invisible to this slice's walk, and collapsing `Unmapped` in `conjoin` is consistent with what slice 3 asks for rather than a loss it will have to undo.

What does not survive is the **reserved-grammar half**, and it does not survive by a wide margin. The slice's Scope sentence — "no production code outside it spells `.giwri` or `.git`" — is false on the snapshot in four places, one of which (`crates/giwri-domain/src/authority.rs:95`) sits in a crate `giwri-definition` depends on and therefore *cannot* import the moved constant at all; and the `rules-check.sh` rule the plan proposes to extend is a bare substring match that hits `self.git` and `registry.giwri`. The plan hands the executor one named site (`publish.rs:2240`) and tells them to derive the rest from the scan; the scan actually reports seventeen, of which three are genuine, one is impossible, and thirteen are noise. That half is what the three blocking findings are about.

---

## New findings

### P1 — "no production code outside it spells `.giwri` or `.git`" is false on the snapshot, and one of the sites cannot be fixed by the move the plan proposes — **blocking**

The Scope line (line 5) claims the move to `grammar/reserved.rs` makes it so "that no production code outside it spells `.giwri` or `.git`", and the `Consumes` line (line 6) and phase-2 item (line 52) name exactly one migration target: `crates/giwri-engine/src/publish.rs:2240`. Measured on `eff677d`, `.giwri` has **four** independent definitions in production code, not two:

| site | what it is | can it import `grammar::reserved`? |
| --- | --- | --- |
| `crates/giwri-definition/src/scope.rs:32` | `ENGINE_RESERVED_CAPTURE_SEGMENTS` — the constant being moved | n/a |
| `crates/giwri-engine/src/publish.rs:2240` | `const ENGINE_ROOT: &str = ".giwri";` | yes (the plan's one named target) |
| `crates/giwri-lore/src/lore_store.rs:72` | `pub const ENGINE_STATE_DIRECTORY: &str = ".giwri";` | yes — `crates/giwri-lore/Cargo.toml` depends on `giwri-definition` |
| `crates/giwri-domain/src/authority.rs:95` | `Self(LogicalPath::from_canonical_static(".giwri"))` inside `EnginePrivateRoot::giwri_state` | **no** |

The last row is the blocking half. `crates/giwri-domain/Cargo.toml` declares no path dependencies at all (`blake3`, `serde`, `uuid`), and `crates/giwri-definition/Cargo.toml` declares `giwri-domain = { path = "../giwri-domain" }` — `scope.rs:27` is `use giwri_domain::{LogicalPath, LogicalPathError};`. The dependency runs domain → definition, so a constant homed in `giwri-definition::grammar::reserved` is unreachable from `giwri-domain`. There is no edit that satisfies the Scope sentence as written.

`.git` has a third production spelling the plan does not name either: `crates/giwri-engine/src/git_provenance.rs:554`, `root.observe(OsStr::new(".git"))`, which is the probe for whether the root is a Git working tree. And `crates/giwri-cli/src/init_command.rs:67-68` and `:95` spell both names inside the `giwri.toml` template string the command writes — production code by every mechanical definition, and prose a reader is meant to see.

**Recommendation: fix**, and the fix is a decision the plan has to make rather than an edit the executor can pick. Three options: (a) home the reserved segments in `giwri-domain` — where `EnginePrivateRoot` already spells `.giwri` — and have `grammar/reserved.rs` re-export them, which makes the constant importable from every crate in the workspace and makes the Scope sentence achievable; (b) keep the `giwri-definition` home and narrow the claim and the rule to the crates that can import it, naming `giwri-domain` in the exclusion list with the layering reason; (c) drop the "no production code spells it" claim and keep only the move. (a) is the one this repository's own rule favours — `CLAUDE.md` asks for one canonical implementation used by all callers rather than equivalent duplicates, and (b) institutionalizes the duplicate the work exists to remove — but it is a layering decision, and the plan is the place it gets made. `defer` is not available: the claim is in the Scope line, and phase 2's migration item and phase 4's check both rest on it.

### P2 — the `rules-check.sh` rule cannot be extended "one rule, one exclusion list": it is a substring match, and `.git` is a substring of ordinary Rust — **blocking**

Line 21 and phase-2 line 53 propose extending "the `rules-check.sh` rule that already refuses the manifest name as a literal in production code … to `.giwri` and `.git` — one rule, one exclusion list, the same production-region mechanism". The rule is `code_outside_comments_naming` at `scripts/rules-check.sh:320-327`:

```sh
code_outside_comments_naming() {
    awk -v name="giwri.toml" "${mask_awk_fn}"'
        {
            separator = index($0, ":")
            if (index(mask(substr($0, separator + 1)), name) > 0) { print $0 }
        }
    '
}
```

It takes **one** `name`, and it tests `index(... ) > 0` — an unanchored substring of the comment-masked line, not a quoted string literal. `giwri.toml` is a safe substring; `.giwri` and `.git` are not. I re-ran the rule's own mechanism (`production_region` at `:189-191`, the `grammar/` exemption at `:216`, `is_production_file` at `:181-187`, the `crates/*/src/**` file set at `:226`) with the two new names substituted. It reports **17 production hits**:

`.giwri` (12): `init_command.rs:67`, `:95` (template prose); `scope.rs:32`; `authority.rs:95`; `publish.rs:2240`; `publish_mutation.rs:86` (`".giwri-publish."`); `runtime_cache_reclamation.rs:951` (`".giwri-reclamation.lock"`); `lore_store.rs:72`; `lore_store.rs:1062`, `durable_content_index.rs:25`, `durable_registry.rs:120`, `:136` (all four are `registry.giwri`, the registry *file name*, which merely ends in the same four letters).

`.git` (5): `init_command.rs:68`; `scope.rs:32`; `git_provenance.rs:554`; and `crates/giwri-engine/src/capture.rs:339` and `:361` — **`self.git.as_ref()` and `if let Some(git) = &self.git`**, the `CaptureOutcome` field accessor. A field named `git` on any struct in the workspace trips this rule.

So of seventeen hits, one is the plan's named target, two more are genuine duplicates (`lore_store.rs:72`, and `authority.rs:95` which P1 shows is unfixable), one is a semantically different fact (P2/Q2: Git's own administrative directory), two are template prose, and eleven are pure false positives from substring matching. The plan says "the executor enumerates them from the scan's own output rather than from this plan" — but the scan's output is not an enumeration of anything the executor should act on, and the only way to make it green with the rule's present shape is to grow an exclusion list long enough to be a second rule.

**Recommendation: fix.** The rule needs a different matcher before it can carry these names: match the quoted literal (`"\.giwri"`, `"\.git"`) rather than a bare substring, and take a name list rather than a single `-v name=`. That is a change to the rule's *shape*, which is exactly what "one rule, one exclusion list, the same production-region mechanism" says will not happen, so the Design bullet and the phase-2 item both need rewriting — and the phase-1 fixture item (line 42) needs the negative cases the new matcher requires (`self.git`, `registry.giwri`, `.giwri-publish.`) or it will not catch the regression it exists to catch. `reject` is defensible only if the rule is dropped from this slice entirely, which is worth considering (see the convergence assessment): the relation half needs nothing from it.

### P3 — `grant_reaches ≡ disposition ∈ {Included, Traverse}` is false as stated, and the phase-1 agreement test as written cannot pass — **blocking**

Line 18 states the two equivalences unconditionally, and phase-1 line 36 makes them a test: "agreement test: **for every case in the shared list**, `grant_reaches` ≡ `disposition ∈ {Included, Traverse}` and `grant_authorizes` ≡ `disposition == Included`". The shared list is specified one item earlier (line 33) and explicitly opens with "exclude precedence".

`grant_reaches` does not read `grant.exclude` at all (`crates/giwri-definition/src/capture_refinement.rs:166-173`):

```rust
fn grant_reaches(grant: &Capture, source: &CapturePattern) -> bool {
    grant.include.as_ref().is_none_or(|include| {
        include.iter().any(|scope| capture_containment(scope, source).is_some())
    })
}
```

`grant_authorizes` (`:193-199`) likewise reads `grant.include` alone. The relation, by line 15 and by `CaptureBoundary::participation` (`capture_walk.rs:276-278`), consults excludes and answers `Excluded`. So for grant `include = ["src/"]`, `exclude = ["src/generated/"]` and node `src/generated/`: `grant_reaches` is `true`, `disposition` is `Excluded` — the equivalence fails, and it fails on precisely the first case class the shared list names.

The equivalence is true on a restricted domain, and that domain is what `validate_refinement` establishes for itself: the `SourceExcluded` pre-check at `:214-220` uses the same `covers` predicate the relation's exclude rule uses, so no exclude covers `source` by the time `grant_reaches` is called at `:221`; the `IncludeExcluded` pre-check at `:233-239` does the same for each `include` entry before `grant_authorizes` at `:239`. I checked the re-expression itself and it *is* behaviour-preserving — implementing both predicates as `matches!(disposition(...), …)` returns the same boolean at both call sites — so this is a defect in the plan's statement and its test, not in its design. But it is the load-bearing sentence of the whole re-expression, and an executor who writes the test the plan specifies gets a red that no correct implementation turns green.

**Recommendation: fix.** Qualify both equivalences with "for a node no grant exclude covers — which is what `validate_refinement`'s `SourceExcluded`/`IncludeExcluded` pre-checks guarantee at the two call sites (`capture_refinement.rs:214-220`, `:233-239`)", and scope the agreement test to that subset of the shared list, with the exclude-covered cases asserted as pre-check refusals instead. The alternative — folding excludes into the two predicates so the unconditional equivalence becomes true — is also behaviour-preserving (the pre-checks fire first either way) and would be a defensible option, but it makes each predicate re-do a scan the caller just did, and it would leave `grant_reaches`'s doc comment (`:155-165`, which argues the traversal/authorization distinction) describing something else.

### P4 — the `Excluded { by }` → `include_entirely_excluded` map is partial, and its tie-break is unstated and untested — **major**

Line 19 says `useless_narrowing` "reads each include's disposition and maps `Excluded { by }` to `include_entirely_excluded { include, exclude: by }`, byte-identical message". Two gaps:

1. **Which exclude.** Today's `swallowing_exclude` (`crates/giwri-definition/src/project.rs:165-176`) is `exclude.iter().find(...)` — the **first** covering exclude in authored order. Line 15 says only that excludes "win outright with their authored index"; `CaptureBoundary::participation` uses `.any()` (`capture_walk.rs:276`), so the walk has never had to decide first-versus-last and the choice is genuinely open to the executor. The existing suite does not pin it: of the five `useless_narrowing` specimens at `project.rs:862-968`, none has two excludes both covering one include (`:898` has one, `:918` one, `:929` one covering of two excludes, `:954` one). A `.rposition()` implementation passes the whole suite and changes the message the plan promises is byte-identical.
2. **The sentinel.** `ExcludeIndex::EmptyGrant` (line 54) is not an index into `capture.exclude`, so `exclude: by` has no pattern to name. It happens to be unreachable here — `include = []` means the `for (index, entry) in include.iter()` loop at `project.rs:125` has nothing to iterate — but the plan states the map as total and says nothing about the arm, so the executor writes it and has to guess (panic, skip, or a third warning).

**Recommendation: fix.** State "the first exclude in authored order, matching `swallowing_exclude`'s `.find`"; add a specimen with two covering excludes (`include = ["src/lib.rs"]`, `exclude = ["src/", "src/lib.rs"]`) to the phase-1 `useless_narrowing` item so the tie-break is pinned before the implementation moves; and say explicitly that the sentinel is unreachable from `useless_narrowing` and how the arm is written (see P12 for why that matters to the coverage gate).

### P5 — the walk-parity test describes a test that cannot exist after phase 2 — **major**

Phase-1 line 45: "walk parity: for every case in the shared list, `CaptureBoundary::participation`'s answer maps `Take ↔ Included`, `Traverse ↔ Traverse`, `Skip ↔ {Excluded, Unmapped}`". Phase-2 line 57 retires `Participation` and changes `participation`'s return type to `Disposition`. After phase 2 there is no `Participation::Take` to name and no second answer to map to, so this test is either deleted at the moment it would first be useful, or it is written against the pre-change code and cannot be kept — which makes it a transitional check rather than a test, and the phase-1 heading calls the phase "Tests first (red)".

This is not a quibble about wording: `CLAUDE.md` requires that behaviour intended to remain unchanged be "preserve[d] … with tests before replacing the old path", and a parity assertion between two coexisting implementations is the one shape that cannot do that here, because the two never coexist.

**Recommendation: fix** — respell it as a golden table: enumerate the shared list's grant × selection × node cases, record today's `Participation` answers as literal expected values in the test file, and assert the new `Disposition` reproduces them under the documented mapping. That table survives phase 2, is readable as a contract afterwards, and is what makes the "no captured tree changes" claim checkable at the unit level rather than only through the tree-digest item beside it.

### P6 — the relation's rule precedence is stated two different ways, and the order matters to both sibling slices — **major**

Line 15 gives the rules in this sequence: "`None` (the whole-root default) answers `Included` for every node no exclude covers; `Some([])` answers `Excluded { by: ExcludeIndex::EmptyGrant }` **for every node**; otherwise excludes win outright with their authored index, then an include …". Read literally, the `include`-shape arms come first and excludes come third — but the `None` arm carries its own "no exclude covers" qualifier, which only makes sense if excludes come first, and the `Some([])` arm carries no qualifier at all, which says the sentinel beats a covering exclude. The parent plan states it the other way (`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md:98`: "Then excludes win outright … `include = []` → `Excluded` for every non-reserved node"), and `CaptureBoundary::participation` reads excludes first, unconditionally (`capture_walk.rs:276-278`).

Nothing observable differs in this slice — both orders answer "no capture, no descent", and `useless_narrowing`'s exclude warnings come from `inert_exclude` (`project.rs:145-162`), which the slice does not touch. It matters to the two slices that consume it. Slice 2 inserts a rule *ahead of the excludes* ("Project-reserved paths are consulted first … before any exclude", `2026-09-17-capture-allowlist-flip.md`), and under a relation that answered `EmptyGrant` first, `include = []` would stop reserving `giwri.toml` — which is slice 2's whole point. Slice 3 prints excluded and unmapped as separate classes and prints a distinct empty-grant sentence, so which answer `include = []` produces is load-bearing there too.

**Recommendation: fix** — replace the prose with one ordered list of rules, in the order the implementation will test them, and say where slice 2's reserved rule inserts. The phase-1 item already asks for a table-driven test over a shared case list; the Design should give that table its row order.

### P7 — `Participation` is public API of `giwri-engine`, and no checklist item retires the export or adds the new one — **minor**

`crates/giwri-engine/src/lib.rs:351` re-exports it: `Boundary, CaptureBoundary, CaptureError, Participation, RefinedBoundary, preserve_anchored, …`. Retiring the enum is a breaking change to the crate's public surface and requires editing that line; phase 2's item (line 57) says only "retire `Participation`". Symmetrically, `capture_disposition.rs` is a new module in `giwri-definition` whose types `giwri-engine` must import, so `crates/giwri-definition/src/lib.rs` needs a `pub mod` and a `pub use` beside `capture_refinement`'s at `:56` — no item says so either.

**Recommendation: fix**, by naming both lines in the phase-2 items. Cheap, and the sort of omission that turns into an unreviewed edit at execution time.

### P8 — "`covers` and `reachable_from` stay as helpers the relation itself uses" is not possible as written, and only one of them is used — **minor**

Both are private to `capture_refinement.rs` (`:141` and `:149`, no `pub`), so a relation living in `capture_disposition.rs` cannot call them without a visibility or location change; line 18 and phase-2 line 55 name no such change. And the relation uses only `covers` — `reachable_from` is the `source`-containment check `validate_refinement` performs at `:228`, which the relation has no equivalent of.

Note also that `CaptureBoundary::participation` carries its own inline copy of `covers` as a closure (`capture_walk.rs:270-275`); deleting it is a real duplication win this slice should claim, and the duplication ratchet in `scripts/check.sh` will see it either way.

**Recommendation: fix** — say where the shared `covers` lives (`pub(crate)` in `capture_refinement`, or moved beside `capture_containment` in `path_overlap`, which is where a pattern-vs-pattern predicate with no `Capture` argument arguably belongs), and drop `reachable_from` from the sentence.

### P9 — the `DEFERRED.md` phase-0 items use a status the file does not define, and strike a true clause early — **minor**

Phase-0 line 28 flips the entry to "In Progress". `DEFERRED.md:10` defines the vocabulary as `Pending | Completed | Cancelled`, and the file's 85 entries use `Pending`, `Completed`, `Resolved`, and one `Cancelled`-shaped supersession; no entry is "In Progress". Phase 3 (line 61) then flips it to "Completed", which is in the vocabulary.

Separately, the same item strikes the "Until then" clause "the refinement validator names the walk predicate as canonical in its own prose" (`DEFERRED.md:496`) at **phase 0**, while the prose it describes is only made false at phase 2 (line 55). "Until then" clauses state what holds in the meantime, so between phase 0 and phase 2 the entry would be understating the invariants that are actually in force. The other two clauses of `:496` — the shared `capture_containment` primitive and the two regression specimens — are correctly left standing, and the prerequisite at `:495` ("a decision … recorded in `docs/boundary-summon-semantics.md` before either implementation moves") is genuinely discharged by phase 0's first item, which is the one thing in this area the plan gets exactly right.

**Recommendation: fix** — use `Pending` until phase 3 (or add a status to the file's format comment as a deliberate change rather than as a side effect), and move the "Until then" strike into phase 2 beside the edit that falsifies it.

### P10 — phase 1 is labelled "(red)" but most of its items are green on arrival, and one cannot fail — **minor**

For a behaviour-preserving slice this is structural rather than accidental, but it should be said rather than discovered: of the fourteen phase-1 items, the genuinely red set is the new `capture_disposition` module's own tests, the `grammar/reserved.rs` reachability item, and the `rules-check.test.sh` fixture. "every existing `capture_walk.rs` and `capture.rs` test passes unchanged" (line 45), "`exclude_refines_no_include` and `exclude_refines_empty_capture` unchanged" (line 38), and "the ancestor-widening and sibling-widening regression specimens … both hold" (line 35) all pass today and are regression guards, not red tests.

Line 47's first half is the sharper case: "every existing `CaptureRecord` fixture decodes to the same bytes" **cannot fail**, because this slice edits no encoder, no decoder and no record shape — `SourceRootEvidence` and `CaptureRecord::to_canonical_bytes` are untouched by every phase-2 item. Round 6 raised the same shape against the parent (its P2, "a validation item that passes vacuously is worse than a missing one"). The second half of that item — "every existing capture test's tree digest is unchanged" — is the pin that carries the claim, and it is real.

**Recommendation: fix**, lightly: mark the regression guards as guards rather than red tests so the executor knows which failures mean "not yet implemented" and which mean "you broke something", and drop or rewrite the record-bytes half of line 47 (it becomes meaningful again in slice 2, where the encoder does change).

### P11 — step 10: residue above the `## Review history` cut — **minor**

The plan does have `## Review history` as its last top-level section (line 77), which is the rule's main requirement and which the parent only acquired at the split. Five smaller items sit above the cut:

- Line 21 cites another plan by **execution status**: "the production-region scan mechanism in `scripts/rules-check.sh` that `agent-plans/2026-09-05-authored-grammar-centralization.md` (Complete) established". The design fact is the mechanism at `scripts/rules-check.sh:172-191`; which plan landed it and whether that plan is finished is history. This is the shape round 6's P5 found in the parent.
- Line 33, a checklist item, ends "(the whole-root default, pinned so slice 2's removal is a red test **there**)" — a pointer into another plan's future execution state, inside a checklist item the rule requires to be reference-free.
- Line 35 asks the executor to pin "the ancestor-widening and sibling-widening regression specimens **the deferred entry names**". `DEFERRED.md:496` names the cases in prose but names no test, so the item is a lookup into another document rather than an instruction; naming the two specimens in the item would make it executable.
- Line 37 opens "decision 8 (no behaviour change)" — the parent's decision numbering, inside a checklist item.
- Line 57 instructs the executor to leave "a one-line comment naming slice 3 as the place that changes" **in production code**. A comment in `capture_walk.rs` pointing at an unexecuted plan slice outlives the plan and is the plan-residue rule applied to the wrong artifact; "`Unmapped` is handled as `Excluded` here because nothing reports it yet" says the same thing and stays true.

**Recommendation: fix** — all five are one editing pass, and none changes a decision.

### P12 — coverage: the disposition match in `useless_narrowing` has arms unreachable by construction — **minor**

The repository gate is 100% line and function coverage with a ≥99% region threshold (`scripts/coverage.sh`), so an enumerated-but-unreachable arm is a gate failure rather than a style question. Two candidates in this slice:

- A node that **is** an authored include entry can only dispose `Included` or `Excluded`: `covers(entry, entry)` is `Equal`, so the `include` arm always fires unless an exclude fired first. `Traverse` and `Unmapped` are unreachable in `useless_narrowing`'s loop, and so is `ExcludeIndex::EmptyGrant` (P4). Written as four match arms, two or three are dead; written as `if let Disposition::Excluded { by } = …`, none is.
- `ExcludeIndex`'s `Display` ("displayed as `include = []`", line 54) is a hand-written impl with no production caller in this slice — nothing formats a `by` except through `IncludeEntirelyExcluded`, which formats the *pattern*. A hand-written impl is counted where an unused derive is elided, so it needs a test that calls it, or it should wait for the slice that displays it.

**Recommendation: fix** — one sentence in the phase-2 `useless_narrowing` item saying the read is an `if let` on `Excluded`, and either a phase-1 test for the `Display` or its removal from this slice.

---

## Questions

**Q1 — Should the engine-reserved segments live in `giwri-domain` rather than `giwri-definition::grammar::reserved`?** P1 makes the layering argument mechanically: `crates/giwri-domain/src/authority.rs:95` already spells `.giwri` as `EnginePrivateRoot::giwri_state`, `giwri-domain` depends on nothing in the workspace, and every other crate depends on it — so a `giwri-domain` home is the only one from which "no production code outside it spells the name" is achievable, and `grammar/reserved.rs` could re-export it so the authored-grammar story is unchanged for every authored-surface reader. Against it: `EnginePrivateRoot` is about where engine state *lives*, and `ENGINE_RESERVED_CAPTURE_SEGMENTS` is about what configuration may *name* — the same string, two facts, and `giwri-domain`'s doc discipline is about identity primitives rather than authored vocabulary. I do not have a basis to call either wrong, and slice 2 puts `ReservedPaths` in `grammar/reserved.rs` on an argument (it is built from `ProjectConfig`) that does not extend to a bare constant. Worth settling in the fold rather than at execution time, because the answer decides P1's option.

**Q2 — Is `git_provenance.rs:554`'s `.git` the same fact as the reserved segment?** The site asks whether the root is a Git working tree (`root.observe(OsStr::new(".git"))`, and the comment above it reads "exactly as one without a `.git` has none"). That name is Git's, fixed by Git, and would stay `.git` even if GIWRI stopped reserving it; importing `ENGINE_RESERVED_CAPTURE_SEGMENTS[1]` there would couple provenance detection to the capture grammar and would read as a claim that the two move together. If the extended rule is kept, this site probably wants an exemption with that reason recorded, or `grammar::reserved` wants two separately named constants. Not a finding, because the plan does not name the site at all — but P2's fix has to decide it.

---

## What was verified and held

All on `eff677d`:

- **The relation reproduces today's answers.** `CaptureBoundary::participation` (`capture_walk.rs:269-292`) is: excludes covering the node → `Skip`; `include` `None` → `Take`; an include covering → `Take`; the node contained by an include → `Traverse`; else `Skip`. `capture_containment` has exactly three `Some` variants (`path_overlap.rs:22-29`: `Equal`, `Contains`, `ContainedBy`), so the plan's four-state `Disposition` is total over the containment vocabulary and there is no fourth relation the relation cannot express. Every case I constructed — `include` absent with and without a covering exclude; `include = []` with and without excludes; excludes with no includes at all (`include` absent, so `Take` minus the excludes); an exclude strictly inside an include (`include = ["src/"]`, `exclude = ["src/generated/"]`, node `src/` → `Take`, node `src/generated/` → `Skip`); a node that is a proper ancestor of an include → `Traverse`; a node related to nothing → `Skip` — maps to the plan's answer under Take↔Included, Traverse↔Traverse, Skip↔{Excluded, Unmapped}.
- **The re-derived `conjoin` is exact.** Today's (`:335-340`) is `(Skip, _) | (_, Skip) → Skip`; `(Take, Take) → Take`; `_ → Traverse`. The plan's four-state table (either side `Excluded`/`Unmapped` → `Excluded`; both `Included` → `Included`; else `Traverse`) is that function composed with the mapping, over all sixteen pairs. It never returns `Unmapped`, so "a `RefinedBoundary` never answers `Unmapped`" is genuinely a property of the type.
- **Collapsing `Unmapped` in `conjoin` does not cost slice 3 anything.** `2026-09-17-capture-unmapped-reporting.md` asserts the opposite of a loss: "an explicit Capture Summon narrowing the grant yields **no** unmapped warnings and cannot be refused by any `UnmappedPolicy`", and its `classify_root` runs over a grant-side boundary where `Unmapped` survives. The parent states the same rule as decision 4.
- **Every `Participation::Skip` comparison site behaves identically under the mapping.** There are three: `capture_walk.rs:639` (`continue` before `observe`), `:710` (the `Traverse`-and-unpopulated prune, which tests `Traverse` not `Skip`), and `:787` (`leaf`, where `Traverse | Skip → Ok(None)`). Plus the one `Take` site at `:784`. None distinguishes `Excluded` from `Unmapped`, and none inspects the payload, so `Excluded { by }` carrying data breaks no comparison — the `==` at `:639` becomes a `matches!`, which is the only mechanical consequence.
- **The two `participation` callers are the walk and the file-valued source.** `:638` inside `preserve_directory` and `:570` inside `preserve_subtree_at`, where a file-valued Capture source hands its own participation to `observe`. Both are covered by the mapping; the second is the one place a `Skip` reaches `leaf` at the top level, and `leaf`'s doc (`:771-778`) already says why `Traverse` and `Skip` are answered identically.
- **"Three places restate it" is exactly right.** I looked for a fourth. `capture_within_at` (`capture.rs:866-877`) substitutes the selection source for an empty authored `include` and constructs a `Capture`, but states no algebra; `capture_warning_report` and `error_code::warning_code` classify warnings without containment; `inert_exclude` (`project.rs:145-162`) uses `capture_containment` directly but answers a different question (does this exclude relate to *any* include) that the relation does not subsume. The plan is right not to touch it.
- **The `ExcludeIndex` invariant.** `read_optional_patterns` (`project.rs:248-260`) pushes in authored array order with no sort and no dedupe, and `useless_narrowing` (`:118-124`) enumerates `self.exclude` with `enumerate()` to build the `capture.exclude[{index}]` location string — so "the same order the existing `capture.exclude[i]` warning locations index" is literally the same `Vec` and the same index. `CaptureWarning::location` is a free-form `String` (`:216`, accessor at `:232`), so nothing else constrains it.
- **`validate_refinement`'s pre-check order.** `SourceExcluded` at `:214-220` and `IncludeExcluded` at `:233-239` both precede the predicate they protect, both use the same `covers` (`:141`) the relation's exclude rule uses, and `ExcludeOutsideSource` (`:245-252`) reads no grant at all. Decision 8's guarantees survive the re-expression untouched, as the plan claims — that is what makes P3 a statement defect rather than a behaviour defect.
- **`useless_narrowing`'s three warning kinds and their messages.** `ExcludeRefinesEmptyCapture`, `ExcludeRefinesNoInclude`, `IncludeEntirelyExcluded` at `project.rs:179-191`, with the `Display` bodies at `:193-210` and the `"{location}: {kind}"` composition at `:242-246` and the free-form `location` at `:215-219`. Mapping `Excluded { by }` to `IncludeEntirelyExcluded { include, exclude: by }` reproduces the message byte for byte **provided** `by` resolves to the same pattern `swallowing_exclude` finds — which is P4.
- **The two warnings the slice keeps are untouched by the relation.** `exclude_refines_no_include` and `exclude_refines_empty_capture` both come from `inert_exclude`, which the slice does not rewrite, so "keep firing exactly as today" is true by construction and their retirement genuinely belongs to slice 2, which states it.
- **No overlap or contradiction with the sibling slices.** Slice 2 consumes `grammar/reserved.rs` for `ReservedPaths` (slice 1 creates the file and says so at line 51), widens `disposition` with `&ReservedPaths`, and removes the whole-root arm — which slice 1's phase-1 line 33 does pin, so slice 2's "the `None` arm slice 1 pinned becomes the red test" has the pin it names. Slice 2 owns `useless_narrowing`'s move to `ProjectConfig`, the `exclude_refines_*` retirements, `WholeRoot`, the `0.5.0` row and the `Default` derive removal; slice 1 explicitly disclaims all of them and keeps `useless_narrowing` on `Capture` with the bindings reason. Slice 3 owns descent, `HostWarning`, `classify_root` and `giwri status`. I found no item in slice 1 that belongs to 2 or 3, and no thing 2 or 3 names that slice 1 was supposed to leave behind.
- **The deferred entry's prerequisite.** `DEFERRED.md:490-497` is open (`Status: Pending`), its prerequisite at `:495` is a recorded decision in `docs/boundary-summon-semantics.md` "before either implementation moves", and phase 0's first item writes exactly that before any phase-2 edit. It closes by the entry's **first** named option ("lift a pure relation into `giwri-definition` and have the walk compose it with its descent policy", `:494`), which is what the Scope line claims.
- **`scripts/rules-check.sh`'s production-region mechanism works as the plan describes it**, even though the rule it proposes to extend does not: `production_region` (`:189-191`) is `awk 'index($0, "#[cfg(test)]") == 1 { exit }'`, so it stops at the first **column-1** `#[cfg(test)]`; `is_production_file` (`:181-187`) exempts `tests.rs` and `*/tests/*`; `scan_production_region` (`:210-227`) exempts `crates/giwri-definition/src/grammar/*` and reads `crates/*/src/**`; `mask` (`:295-316`) removes `//`-at-line-start-or-after-whitespace and `/* */` spans, so `///` and `//!` prose is masked and a literal inside a URL is not. The `grammar/` exemption means the moved constant itself is exempt, as the plan assumes.
- **Item count and layout.** 28 unticked checklist items, inside the process's ~30-item slice guidance; `## Review history` is last; `## Non-goals` restates the header's boundaries above it, which is design, not history.

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 3, at round 1. No trend yet. All three are in the reserved-grammar half; the relation half produced none. |
| **New findings per round, all severities** | 12 at round 1 over a 28-item plan. High per item, but seven of the twelve are single-sentence precision defects in a document that was cut from a 93-item parent two days ago and has never been read as a standalone plan. |
| **Second-order share** | Not applicable at round 1 — there is no previous fold. For the next round the number to watch is how many findings cite text the P1/P2 fold introduces, because that fold has to make a layering decision rather than an edit. |
| **Checklist item count** | 28, against the parent's 93 at round 6. The split did what the recommendation said it would; nothing here suggests the slice is growing. |
| **Premise failures** | None to record. Every claim I called false I checked in its surrounding code, and the two I expected to fail and did not — the `conjoin` re-derivation and the `Unmapped`/slice-3 interaction — are in "verified and held". |
| **Findings per decision** | Four (P1, P2, P11's line-21 item, Q1/Q2) anchor on one decision: "move the reserved names and extend the literal rule". That is at the "question the decision" threshold of three. The boundary-relation decision draws P3–P6 and P8, but those are its *statement*, not its rule, and the rule verified clean. |
| **Unmeasured premises** | None. Everything in this slice is decidable by reading the tree, and the one thing that looked like a measurement — how many sites the extended scan hits — I ran, so no spike is warranted. |

**Recommendation: another round.**

The relation half is close to executable: P3–P6 and P8 are precision fixes to sentences whose underlying design I checked and could not break, and P7 and P9–P12 are bookkeeping. On the owner's stated bar — no blocking findings before execution — the slice does not clear it, but it is one fold away from a line whose remaining findings are minor.

The reserved-grammar half is the reason it is a round and not a freeze, and it is worth flagging as a **seam** for the maintainer rather than a finding. Those four findings turn on a layering decision (Q1) and a rule-shape decision (P2) that share nothing with the boundary relation — not a type, not a test, not a file — and they are the only part of this slice whose fix is a decision rather than an edit. If the fold on P1 and P2 turns out to be contentious, cutting "the reserved grammar, engine half" into its own line would leave a ~20-item behaviour-preserving relation slice that can be folded and executed while that decision is taken. I am not recommending the split — the slice is well inside the size guidance and the next round is cheap — only recording that the seam exists and where it runs.

Failing a fold, the minimum before execution is P1, P2 and P3: the first two are false claims that an executor would discover only after editing, and the third specifies a test that no correct implementation makes green.

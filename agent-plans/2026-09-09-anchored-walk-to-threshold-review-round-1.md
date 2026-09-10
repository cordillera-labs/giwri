# Plan review round 1 — `agent-plans/2026-09-09-anchored-walk-to-threshold.md`

**Plan:** `agent-plans/2026-09-09-anchored-walk-to-threshold.md` ("the descriptor-anchored walk moves to the crate that owns the boundary")
**Snapshot:** `c690984` (`main`) for the tree; plan read at `527f327` on `plans/anchored-walk-to-threshold`, worktree `/home/sonic/Projects/Alex/giwri-fsplan`
**Round:** 1 (no prior rounds for this plan)
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (prose; `workflows/plan-review/PROCESS.md` does not exist)
**Verdict:** `findings` — 14 findings (4 blocking, 4 major, 6 minor), 4 questions.

The plan's thesis is sound and most of its evidence table survives measurement — the split line it proposes (`ReservedNamePolicy` stays; no `Directory` method takes one; the GIWRI-vocabulary tests are confined to that type) is **correct**, and its four helper-source citations are exact to the line. What does not survive is the plan's central *behavioral* claim. "Nothing in the moved body is edited: no signature, no order, no condition. A review should be able to diff the moved file against its original and find only the module path, the gate, and the removed policy type" is false three separate ways, and one of those three (`AFTER_MKDIR`) is a `#[cfg(test)]` cross-module hook that cannot cross a crate boundary at all without a design decision the plan has not made.

---

## Findings

### F1 — `AFTER_MKDIR` is a `#[cfg(test)]` hook consumed from another engine module; it cannot move as a relocation

**Severity:** blocking

**Defect.** Step 2 lists `AFTER_MKDIR` among the items that move to `giwri-threshold`, and the evidence table lists it among the names sixteen consumer modules already spell. Both are true, and together they are the defect: `AFTER_MKDIR` is `#[cfg(test)] pub(crate)`, its *injection point* inside `Directory` is also `#[cfg(test)]`, and its one cross-module consumer is a test in `publish.rs`. `#[cfg(test)]` items are compiled only when the crate is built as its own test target. The moment `Directory` lives in `giwri-threshold`, `cargo test -p giwri-engine` compiles `giwri-threshold` as an ordinary dependency — without `cfg(test)` — so `AFTER_MKDIR` does not exist and, more importantly, `settle_fresh_directory` no longer contains the call that would consult it. The engine test does not compile, and the mechanism it tests has silently lost its only injection seam.

**Evidence.** The hook and its gate:

```
crates/giwri-engine/src/anchored_walk.rs:394:#[cfg(test)]
crates/giwri-engine/src/anchored_walk.rs:395:pub(crate) type Tamper = std::cell::RefCell<Option<Box<dyn Fn(&Directory, &OsStr)>>>;
crates/giwri-engine/src/anchored_walk.rs:397:#[cfg(test)]
crates/giwri-engine/src/anchored_walk.rs:398:thread_local! {
crates/giwri-engine/src/anchored_walk.rs:399:    pub(crate) static AFTER_MKDIR: Tamper = const { std::cell::RefCell::new(None) };
```

The injection point, inside production `Directory` code:

```
crates/giwri-engine/src/anchored_walk.rs:779:    fn settle_fresh_directory(&self, name: &OsStr) -> io::Result<()> {
crates/giwri-engine/src/anchored_walk.rs:780:        #[cfg(test)]
crates/giwri-engine/src/anchored_walk.rs:781:        tamper_after_mkdir(self, name);
```

The cross-module consumer, measured exhaustively:

```
$ grep -rn "AFTER_MKDIR\|BEFORE_DESCENT\|BETWEEN_RESOLUTIONS\|WITHOUT_OPENAT2" crates/ | grep -v "src/anchored_walk.rs:"
crates/giwri-engine/src/publish.rs:7957:        crate::anchored_walk::AFTER_MKDIR.with(|slot| {
crates/giwri-engine/src/publish.rs:7980:        crate::anchored_walk::AFTER_MKDIR.with(|slot| *slot.borrow_mut() = None);
```

It is used by `a_directory_that_could_not_be_finished_is_still_a_path_this_attempt_established` (`crates/giwri-engine/src/publish.rs:7943`), whose whole subject is the mkdir/lookup window this hook opens.

`AFTER_MKDIR` is the only one of the four hooks that crosses a module boundary; `BEFORE_DESCENT`, `BETWEEN_RESOLUTIONS` and `WITHOUT_OPENAT2` are used only from `anchored_walk`'s own tests and move cleanly with them.

**Recommendation:** `fix`. The plan must decide and record *how* a test-only injection seam survives a crate boundary, before step 2 can be executed. The options are materially different and none of them is a relocation:

1. a `testing` cargo feature on `giwri-threshold` (`#[cfg(any(test, feature = "testing"))]` on the hook, the tamper fn and the call site), with `giwri-engine` naming it in `[dev-dependencies]` — note that Cargo unifies features within one resolution, so a workspace build would then compile the hooks into the ordinary library too (see Q1);
2. keeping the seam engine-side by leaving `settle_fresh_directory`'s "did I make this?" step behind — which is a real re-split, not a move;
3. converting the seam into an injected value on `Directory` (a constructor argument, an `Option<&dyn Fn>`), which is an API change the plan explicitly forbids;
4. deleting the `publish.rs` test, which loses a recorded regression.

Whichever is chosen, the "no behavioural change, no signature change" claim in *Risks* must be amended, because every one of these options changes something the claim says is untouched.

---

### F2 — The evidence table's list of names in use is incomplete: `AccessState` and `AnchoredDirectory` are also consumed cross-module

**Severity:** blocking

**Defect.** The table row "Sixteen consumer modules, all in the engine" cites `grep anchored_walk::` and enumerates the names in use as `AFTER_MKDIR, Created, Directory, EnginePrivateLocation, Exchanged, NodeCreation, NodeIdentity, NodeState, ReservedNamePolicy`. Two more names are consumed across module boundaries and appear in neither that list nor step 2's move list. The cited grep misses them because both are imported on the *continuation line* of a multi-line `use crate::anchored_walk::{ … }` block, which `grep anchored_walk::` cannot see. This is not cosmetic: `AnchoredDirectory` is `pub(crate)` and is the type `EnginePrivateLocation` returns (F6), so its omission is what lets step 2 read as if the split line were clean.

**Evidence.**

```
crates/giwri-engine/src/publish_mutation.rs:59:use crate::anchored_walk::{
crates/giwri-engine/src/publish_mutation.rs:60:    AccessState, Directory, NodeCreation, NodeIdentity, NodeState, ReservedNamePolicy,
crates/giwri-engine/src/publish_mutation.rs:61:};
crates/giwri-engine/src/runtime_cache_reclamation.rs:116:use crate::anchored_walk::{
crates/giwri-engine/src/runtime_cache_reclamation.rs:117:    AnchoredDirectory, Directory, EnginePrivateLocation, NodeIdentity, NodeState,
crates/giwri-engine/src/runtime_cache_reclamation.rs:118:};
```

`AnchoredDirectory` appears in five further signatures in that module:

```
crates/giwri-engine/src/runtime_cache_reclamation.rs:1014:    directory: Arc<AnchoredDirectory>,
crates/giwri-engine/src/runtime_cache_reclamation.rs:1025:    fn observed(directory: &Arc<AnchoredDirectory>, name: OsString) -> Self {
crates/giwri-engine/src/runtime_cache_reclamation.rs:1484:    directory: &Arc<AnchoredDirectory>,
crates/giwri-engine/src/runtime_cache_reclamation.rs:1562:    directory: &Arc<AnchoredDirectory>,
crates/giwri-engine/src/runtime_cache_reclamation.rs:1721:    directory: &Arc<AnchoredDirectory>,
```

Step 2's move list is also incomplete against the module's own contents. Measured against the production half (`crates/giwri-engine/src/anchored_walk.rs:1`–`1774`), the items the plan does not name are `AnchoredDirectory` (:528), `ACCESS_BITS` (:314), `Tamper` (:395), `BEFORE_DESCENT` (:406), `BETWEEN_RESOLUTIONS` (:426), `tamper_between_resolutions` (:432), `tamper_after_mkdir` (:442), `tamper_before_descent` (:452), `absent_operation` (:467), `DESCEND` (:84), `OWNER_EXECUTE` (:303), `FRESH_DIRECTORY_MODE` (:308), `ordinary_names` (:1687), `beneath_without_symlinks` (:1725), `taken` (:1762), `unix_millis` (:1770). The last four are named directly by the moving test module (`crates/giwri-engine/src/anchored_walk.rs:1778-1780` imports `ACCESS_BITS, AFTER_MKDIR, AnchoredDirectory, BEFORE_DESCENT, BETWEEN_RESOLUTIONS, … beneath_without_symlinks, taken`; `:1853` calls `super::unix_millis`).

**Recommendation:** `fix`. Replace the enumeration with a measured one produced by a grep that survives multi-line imports, e.g. `rg -U 'anchored_walk::\{[^}]*\}'`. State the move list as "everything in `:1`–`:1774` except the two named exceptions", which is both shorter and true, rather than as a partial enumeration a reader will take as exhaustive.

---

### F3 — The moved body must be edited at 28 sites: `giwri-engine` names the platform crate `posix`, `giwri-threshold` names it `nix`

**Severity:** blocking

**Defect.** The *Risks* section's mitigation is "nothing in the moved body is edited … a review should be able to diff the moved file against its original and find only the module path, the gate, and the removed policy type." That is false. `giwri-engine` binds the platform crate under the alias `posix`; `giwri-threshold` binds it as `nix`. The moved body spells `posix::` twenty-eight times, and none of those spellings compiles in `giwri-threshold` as its manifest stands. Step 3 asks the executor to "confirm the engine's `posix` alias is still needed by what remains" and to check the feature list, but no checklist item performs or authorizes the rename, and the plan never poses the alias question at all.

**Evidence.** The two manifests:

```
crates/giwri-engine/Cargo.toml:69:posix = { workspace = true, features = ["fs", "dir", "user"] }
crates/giwri-threshold/Cargo.toml: [target.'cfg(target_os = "linux")'.dependencies]
                                   nix = { workspace = true }
```

The workspace pair, and the repository rule that keeps the alias to one crate:

```
Cargo.toml:105:posix = { package = "nix", version = "0.31" }
scripts/rules-check.sh:281:# platform crate's name collides with, so that one crate names it `posix`.
```

The count and a sample of the affected sites:

```
$ grep -c "posix::" crates/giwri-engine/src/anchored_walk.rs
28
crates/giwri-engine/src/anchored_walk.rs:69:use posix::dir::Dir;
crates/giwri-engine/src/anchored_walk.rs:70:use posix::fcntl::{AT_FDCWD, Flock, FlockArg, OFlag, RenameFlags, openat, readlinkat, renameat2};
crates/giwri-engine/src/anchored_walk.rs:71:use posix::sys::stat::{FileStat, Mode, SFlag, fchmod, fstat, fstatat, mkdirat};
crates/giwri-engine/src/anchored_walk.rs:72:use posix::unistd::{Gid, UnlinkatFlags, fchownat, symlinkat, unlinkat};
crates/giwri-engine/src/anchored_walk.rs:1782:    use posix::errno::Errno;
crates/giwri-engine/src/anchored_walk.rs:2498:        use posix::fcntl::{OFlag, OpenHow, ResolveFlag, openat2};
```

The alias exists for a stated vocabulary reason that does not apply to `giwri-threshold` (`scripts/alias-check.py:5-8`: "`giwri-engine` is the generic executor and its vocabulary rule keeps its sources clear of every provider ecosystem's physical model"), so importing the alias into `giwri-threshold` would be a second decision, not a default.

**Recommendation:** `fix`. Add a decision (D5) that the moved body is respelled `nix::`, with the reason (`giwri-threshold`'s existing module already spells `nix::` — `crates/giwri-threshold/src/process.rs:55-58` — and the alias's rationale is the engine's vocabulary rule, which does not reach this crate), add an explicit checklist item performing the rename, and amend the *Risks* mitigation so it promises what a reviewer will actually see: the module path, the gate, the removed policy type, **and one mechanical `posix::` → `nix::` respelling with no other token changed**.

---

### F4 — Checklist item 4.1 cannot be executed: no document in `docs/` names the module

**Severity:** blocking

**Defect.** Item 4.1 reads "`docs/boundary-summon-semantics.md` §5.1 records the anchor model and names the module; update the path." §5.1 records the anchor model — that half is true — but it names no module and no path, and the string `anchored_walk` does not occur anywhere under `docs/`. There is no path to update. The same reasoning weakens item 4.2, which asks to "add the filesystem half" to `docs/engineering-rules.md`: that document's boundary-crate section (`:129`, `:211`–`:234`) describes what `giwri-threshold` owns, so the addition is real, but the plan gives no evidence it read it.

**Evidence.**

```
$ grep -rn "anchored_walk" docs/
$ echo $?
1
```

§5.1 in full begins `docs/boundary-summon-semantics.md:172:### 5.1 The descriptor-anchored walk, and what it settles` and describes the mechanism entirely in prose — "an **anchor**, which is a directory the engine holds open, and a descent that resolves exactly one component at a time against the descriptor it is holding" — with no source path or module name in the section.

By contrast, `DEFERRED.md` *does* name the path, three times, and the plan's item 4.3 correctly targets it:

```
DEFERRED.md:332: The primitive is `crates/giwri-engine/src/anchored_walk.rs` …
DEFERRED.md:503: … a `destination_approach.rs` beside `anchored_walk.rs` …
DEFERRED.md:511: The `O_NOFOLLOW` descriptor discipline `anchored_walk.rs` already holds …
```

**Recommendation:** `fix`. Rewrite 4.1 as what it actually is: §5.1 describes the mechanism without naming where it lives, and the move is the moment to say — in one sentence — that the walk is `giwri-threshold`'s, since the doc's readers now need to know the mechanism is reachable from the sandbox side. If the owner prefers `docs/` to stay free of crate paths, delete 4.1 and let 4.2 carry the whole documentation duty; either is defensible, but the item as written names a correction that has no subject.

---

### F5 — Twenty-six `pub(crate)` items must become `pub`, enlarging `giwri-threshold`'s public API; the plan says no signature is edited

**Severity:** major

**Defect.** `pub(crate)` means "visible in `giwri-engine`". After the move it means "visible in `giwri-threshold`", which is the wrong crate for every one of the sixteen consumers. Each item an engine module touches must be widened to `pub`, which is a signature edit at every site and a permanent enlargement of the boundary crate's published surface — the exact thing the crate's own documentation says it must resist ("what keeps the crate from becoming the dumping ground its position invites", `crates/giwri-threshold/src/lib.rs`). The plan mentions visibility nowhere.

**Evidence.** Twenty-six `pub(crate)` markers in the production half:

```
$ awk 'NR<1775' crates/giwri-engine/src/anchored_walk.rs | grep -c "pub(crate)"
26
```

Those that engine modules or the moving tests actually reach, and so must be widened:

```
crates/giwri-engine/src/anchored_walk.rs:208:pub(crate) struct NodeIdentity {
crates/giwri-engine/src/anchored_walk.rs:528:pub(crate) struct AnchoredDirectory {
crates/giwri-engine/src/anchored_walk.rs:1276:    pub(crate) fn open(path: &Path) -> io::Result<Self> {
crates/giwri-engine/src/anchored_walk.rs:1336:    pub(crate) fn open_engine_private_beneath(root: &Path, relative: &Path) -> io::Result<Self> {
crates/giwri-engine/src/anchored_walk.rs:1353:    pub(crate) fn create_engine_private_beneath(root: &Path, relative: &Path) -> io::Result<Self> {
crates/giwri-engine/src/anchored_walk.rs:1431:    pub(crate) fn descend(&self, name: &OsStr) -> io::Result<Self> {
crates/giwri-engine/src/anchored_walk.rs:1473:    pub(crate) fn entry_names(&self) -> io::Result<Vec<OsString>> {
crates/giwri-engine/src/anchored_walk.rs:1478:    pub(crate) fn inspect(&self, name: &OsStr) -> io::Result<NodeState> {
crates/giwri-engine/src/anchored_walk.rs:1489:    pub(crate) fn entry_identity(&self, name: &OsStr) -> io::Result<Option<NodeIdentity>> {
crates/giwri-engine/src/anchored_walk.rs:1494:    pub(crate) fn read_symlink(&self, name: &OsStr) -> io::Result<OsString> {
crates/giwri-engine/src/anchored_walk.rs:1499:    pub(crate) fn modified_unix_millis(&self, name: &OsStr) -> io::Result<i64> {
crates/giwri-engine/src/anchored_walk.rs:1517:    pub(crate) fn proven(&self) -> io::Result<&Directory> {
crates/giwri-engine/src/anchored_walk.rs:1538:    pub(crate) fn lock(&self, name: &OsStr, exclusive: bool) -> io::Result<Flock<File>> {
crates/giwri-engine/src/anchored_walk.rs:1554:    pub(crate) fn remove_tree(&self, name: &OsStr) -> io::Result<()> {
```

Two of those names carry engine vocabulary into the mechanism crate: `open_engine_private_beneath` and `create_engine_private_beneath`. The plan's own structural invariant is that "anything that needs GIWRI vocabulary **stays in the engine**"; "engine-private" is GIWRI vocabulary in a method name, and the invariant as stated only tests for `giwri_definition`/`giwri_domain` *imports*, which these do not have.

Note also `crates/giwri-engine/src/lib.rs:328-331`, whose comment states the current contract explicitly: "The rest of the descriptor walk — the held anchor, its inspection result, and the two creation outcomes — is mechanism no signature exposes, so it stays inside the crate where it can be reshaped without breaking anybody." The move ends that property, and that comment then becomes false.

**Recommendation:** `fix`. Add a checklist item that enumerates the `pub(crate)` → `pub` widenings and states the consequence; decide whether `open_engine_private_beneath` keeps its name in the mechanism crate or is renamed for what it does (an anchor whose remainder is engine-composed and must contain no link at any component — the mechanism has a name that does not mention GIWRI); and update the `lib.rs:328` comment, which the plan currently leaves stating the opposite of what will be true.

---

### F6 — `EnginePrivateLocation` is left undecided, but its two methods return `AnchoredDirectory`, so the decision is forced

**Severity:** major

**Defect.** Item 2.3 defers: "Decide `EnginePrivateLocation`'s home by the same rule — its name is engine vocabulary and its subject is `.giwri`, so it stays unless the split proves it is pure mechanism." That is a decision, not an action, and it is stated against a rule the plan does not use elsewhere. The plan's *stated* invariant is import-based ("if a moved test needs `giwri_definition` or `giwri_domain`"), and by that rule `EnginePrivateLocation` moves: it imports nothing from any GIWRI crate and its fields are two plain `PathBuf`s supplied by callers. Whichever way it goes, `AnchoredDirectory` must be public in `giwri-threshold`, because `EnginePrivateLocation::open`/`create` return it and delegate straight into it. The plan also does not mention that `DEFERRED.md` already records a decision about exactly this type.

**Evidence.** The coupling:

```
crates/giwri-engine/src/anchored_walk.rs:1664:    pub(crate) fn open(&self) -> io::Result<AnchoredDirectory> {
crates/giwri-engine/src/anchored_walk.rs:1665:        AnchoredDirectory::open_engine_private_beneath(&self.root, &self.relative)
crates/giwri-engine/src/anchored_walk.rs:1673:    pub(crate) fn create(&self) -> io::Result<AnchoredDirectory> {
crates/giwri-engine/src/anchored_walk.rs:1674:        AnchoredDirectory::create_engine_private_beneath(&self.root, &self.relative)
```

The type's body is pure path composition — `root: PathBuf`, `relative: PathBuf` (`:1579-1581`), with `beneath`, `named`, `rooted_absolutely`, `enclosing`, `path`, `join` — and no GIWRI import; `.giwri` appears only in its doc prose, never in its code.

The already-recorded decision the `Consumes` line omits:

```
DEFERRED.md:503: … BCAW-M4: `anchored_walk.rs` carries the `Directory` descriptor primitive,
the `AnchoredDirectory` verified chain, `ReservedNamePolicy` and the free functions in
one module … but `EnginePrivateLocation` is a root-and-remainder path composition that
needs none of the descriptor discipline around it, and is the separable piece if that
file grows again.
```

That entry (under "Decomposition of the publish module (2026-09-04)", **Status: Pending**) is a recorded finding about the exact file this plan splits, and it points the opposite way from item 2.3's default.

**Recommendation:** `fix`. Settle it in the Decision record as D5/D6 rather than leaving it in the checklist, name `DEFERRED.md` BCAW-M4 in `Consumes`, and say what happens to that deferred entry — the move either discharges it, narrows it, or leaves it untouched, and a reviewer should not have to guess which. Note that "it stays" costs an extra public type and two public constructors in the mechanism crate; that cost should be stated beside the choice.

---

### F7 — D3's "those keep their spelling" cannot hold: `lib.rs:332` is an ungated `pub use` of what becomes a Linux-gated dependency

**Severity:** major

**Defect.** D3 says the engine's own public re-exports at `lib.rs:332` "keep their spelling, because they are the engine's vocabulary rather than a redirect to somebody else's module." Two of the three names on that line move. `NodeState` comes from `giwri-threshold` afterwards, and `EnginePrivateLocation` may too (F6). `giwri-engine` declares `giwri-threshold` only under `cfg(target_os = "linux")`, and `lib.rs` is not gated, so the line must split into at least two `pub use`s and the `giwri_threshold`-sourced half must carry a `cfg`. That changes the engine's public surface conditionally, which is precisely the kind of thing a plan claiming "no behavioral change whatsoever" should name.

**Evidence.**

```
crates/giwri-engine/src/lib.rs:332:pub use anchored_walk::{EnginePrivateLocation, NodeState, ReservedNamePolicy};
crates/giwri-engine/src/lib.rs:198:mod anchored_walk;          # ungated
crates/giwri-engine/Cargo.toml:34:[target.'cfg(target_os = "linux")'.dependencies]
crates/giwri-engine/Cargo.toml:39:giwri-threshold = { path = "../giwri-threshold" }
```

The evidence-table row "No new crate edge is needed — `crates/giwri-engine/Cargo.toml:39` already declares `giwri-threshold`" cites the right line but omits the gate five lines above it, which is the part that matters for this consequence.

**Recommendation:** `fix`. Amend D3 to state the actual outcome: the re-export splits, the mechanism half is `cfg`-gated to match the dependency, and the engine's public `NodeState` therefore exists only on Linux. Add the gate to the evidence-table row so the next reader is not surprised by it.

---

### F8 — The plan is `Status: Not Started`, but its branch has already executed items 4.3 and 4.4, unticked

**Severity:** major

**Defect.** `CLAUDE.md` requires that a plan not be executed before explicit authorization, and that checklist items be ticked immediately on completion. The branch carrying this plan has already applied part of item 4.3 (the `DEFERRED.md` corrections) and all of item 4.4 (the sibling-plan pointers), while `**Status:** Not Started` and both items read `- [ ]`. An executor working the checklist top to bottom will attempt work already done and find the diff empty, or will duplicate the prose.

**Evidence.**

```
$ git diff --stat c690984 HEAD
 DEFERRED.md                                        |   5 +-
 ...dbox-scope-toctou-exploit-and-hardening-plan.md |  28 +++
 ...6-09-05-capture-allowlist-and-unmapped-paths.md |   1 +
 .../2026-09-09-anchored-walk-to-threshold.md       | 135 +++++++++++++++++++++
```

The applied edits:

```
DEFERRED.md:332:+ … `crates/giwri-engine/src/anchored_walk.rs` (relocating to `giwri-threshold`
  under `agent-plans/2026-09-09-anchored-walk-to-threshold.md`, which changes where it
  lives and nothing about what it does) …
DEFERRED.md:360:+ - **Mechanism relocation (2026-09-09):** …
DEFERRED.md:513:+ … (2026-09-09: those primitives are moving crates …)
agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md:8:+ **Interacts with (2026-09-09):** …
```

against a plan that still reads:

```
agent-plans/2026-09-09-anchored-walk-to-threshold.md:4:**Status:** Not Started
agent-plans/2026-09-09-anchored-walk-to-threshold.md:115:- [ ] `DEFERRED.md`: the Completed …
agent-plans/2026-09-09-anchored-walk-to-threshold.md:116:- [ ] Add the pointer to …
```

**Recommendation:** `fix`. Either tick the two items with a completion note and set the status honestly, or state in the plan that the sibling-plan and `DEFERRED.md` pointers were written with the plan (a defensible choice — they are pointers to a proposal, not execution of it) and remove them from the checklist so the checklist stays a list of work not yet done. The current shape is neither.

---

### F9 — "roughly 1,250 production lines" understates the move by about a third

**Severity:** minor

**Defect.** The *Risks* section sizes the coverage risk at "roughly 1,250 production lines". Measured, the production half is 1,774 lines, and the two candidate exceptions account for at most 189 of them.

**Evidence.**

```
$ awk 'NR<1775' crates/giwri-engine/src/anchored_walk.rs | wc -l
1774
$ sed -n 96,153p  crates/giwri-engine/src/anchored_walk.rs | wc -l    # ReservedNamePolicy + doc
58
$ sed -n 1556,1686p crates/giwri-engine/src/anchored_walk.rs | wc -l  # EnginePrivateLocation + doc
131
```

So the moved production body is ~1,585 lines if `EnginePrivateLocation` stays and ~1,716 if it moves — 27% to 37% more than stated.

**Recommendation:** `fix`. Restate the figure from measurement. The number matters only because it sizes the coverage risk, and the risk is proportionally larger than the plan says.

---

### F10 — `ReservedNamePolicy` has two tests in this module, not three

**Severity:** minor

**Defect.** Item 2.2 says to leave `ReservedNamePolicy` behind "with the three tests that exercise it against the authored Capture vocabulary". There are two.

**Evidence.** The only two tests in `mod tests` that name the type:

```
crates/giwri-engine/src/anchored_walk.rs:2359:    fn the_reserved_name_policy_agrees_with_the_authored_capture_vocabulary() {
crates/giwri-engine/src/anchored_walk.rs:2398:    fn the_byte_slice_reserved_name_check_agrees_with_the_str_one_and_never_panics() {
```

They are also, confirmed exhaustively, the only two tests in the module that touch a GIWRI crate — see the Verified table below.

**Recommendation:** `fix`. Say two, or say "its tests" and let step 1's recorded inventory carry the count.

---

### F11 — `scripts/coverage.sh` takes no arguments; `--lib` is already inside it and is silently ignored

**Severity:** minor

**Defect.** Items 1.4 and 5.6 both instruct `scripts/coverage.sh --lib`. The script accepts no arguments and never references `"$@"`; `--lib` is already a fixed flag in its one `cargo llvm-cov` invocation. The instruction is inert, and it signals the script was not read — which matters because the same items make claims about what the script measures.

**Evidence.**

```
scripts/coverage.sh:48:cargo llvm-cov \
scripts/coverage.sh:49:  --workspace \
scripts/coverage.sh:50:  --all-features \
scripts/coverage.sh:51:  --lib \
scripts/coverage.sh:52:  --fail-under-functions 100 \
scripts/coverage.sh:53:  --fail-under-regions 99 \
scripts/coverage.sh:54:  --show-missing-lines
```

Relatedly, item 5.3 runs `scripts/check.sh` and item 5.6 runs `scripts/coverage.sh` separately, but `check.sh` already ends with it:

```
scripts/check.sh:36:cargo test --workspace --all-features
scripts/check.sh:37:./scripts/coverage.sh
```

so step 5 as written pays for two instrumented builds — roughly a second full `target/` tree, which `CLAUDE.md`'s worktree-hygiene section identifies as the dominant disk cost and a mid-gate failure source.

**Recommendation:** `fix`. Drop `--lib` from both items, and either drop 5.6 (noting that 5.3 runs the gate) or reorder so the recorded comparison uses `check.sh`'s run.

---

### F12 — `giwri-threshold`'s `nix` feature set is not "narrower"; it is different, and lacks exactly one feature

**Severity:** minor

**Defect.** Item 3.4 says "the engine enabled `fs`, `dir`, `user`; the threshold crate's set is narrower today." The threshold crate inherits the workspace `nix` entry, which has nine features including `fs` and `user`. It is *wider* in seven and missing exactly one: `dir`. Stating it as "narrower" leaves the executor looking for a general widening when the answer is one feature.

**Evidence.**

```
Cargo.toml:85:nix = { version = "0.31", features = [
Cargo.toml:86:    "sched",
Cargo.toml:87:    "mount",
Cargo.toml:88:    "process",
Cargo.toml:89:    "resource",
Cargo.toml:90:    "signal",
Cargo.toml:91:    "user",
Cargo.toml:92:    "hostname",
Cargo.toml:93:    "fs",
Cargo.toml:94:    "poll",
Cargo.toml:95:]}
crates/giwri-threshold/Cargo.toml: nix = { workspace = true }
```

`dir` is the one the moved code needs, for `posix::dir::Dir` at `crates/giwri-engine/src/anchored_walk.rs:69`, and it is a real feature in this version:

```
~/.cargo/registry/src/.../nix-0.31.3/Cargo.toml:61:dir = ["fs"]
```

**Recommendation:** `fix`. Restate the item as "add `dir` to `giwri-threshold`'s `nix` features; `fs` and `user` are already inherited from the workspace entry."

---

### F13 — The moved module doc carries two `crate::` intra-doc links that will not resolve in the new crate

**Severity:** minor

**Defect.** The module documentation the plan explicitly says moves with the mechanism ("and the module documentation that argues for them") links to two engine modules by `crate::` path. In `giwri-threshold` those resolve to nothing. This is a third counterexample to "the diff contains only the module path, the gate, and the removed policy type."

**Evidence.**

```
crates/giwri-engine/src/anchored_walk.rs:58://! policy question belongs to [`crate::publish`] and [`crate::capture_walk`],
crates/giwri-engine/src/anchored_walk.rs:1192:    /// `crate::runtime_cache_reclamation`, which removes a cache tree the
```

`:1192` is already prose-quoted rather than a link, so only `:58` breaks a link; both are wrong as statements about the new crate, which cannot name either module. Note this is not caught by the gates: no rustdoc lint is denied in `[workspace.lints.rust]` (only `unsafe_code` and `unexpected_cfgs`), and no gate script runs `cargo doc`.

**Recommendation:** `fix`. Add a checklist item to rewrite the moved doc's cross-crate references as prose naming `giwri-engine`'s modules, since a mechanism crate cannot link into its consumer.

---

### F14 — The "already linux-gnu-only, undeclared" row cites the weaker of two causes

**Severity:** minor

**Defect.** The row attributes the engine's undeclared Linux-only-ness to `nix`'s `renameat2` gate. That gate is real and correctly quoted, but it is not the binding constraint: `giwri-engine` already cannot *resolve its dependencies* off Linux, because an ungated module names `giwri_threshold` in production code while that dependency is declared under a Linux `cfg`. The correction strengthens D2 rather than weakening it, and it means the gate's residual argument ("a musl build would become possible for everything else") is about a build that is further away than the plan implies.

**Evidence.** The gate the plan cites, confirmed:

```
~/.cargo/registry/src/.../nix-0.31.3/src/fcntl.rs:474:#[cfg(all(target_os = "linux", target_env = "gnu"))]
~/.cargo/registry/src/.../nix-0.31.3/src/fcntl.rs:475:pub fn renameat2<…>(
```

and `crates/giwri-engine/src/lib.rs:198:mod anchored_walk;` is ungated, as claimed. The stronger cause:

```
crates/giwri-engine/src/lib.rs:205:mod git_provenance;                # ungated
crates/giwri-engine/src/git_provenance.rs:716:    let output = giwri_threshold::process::collect_output(
```

with `giwri-threshold` declared only under `[target.'cfg(target_os = "linux")'.dependencies]` (`crates/giwri-engine/Cargo.toml:34,39`). `:716` is production code, not a test (`git_provenance.rs`'s `#[cfg(test)]` module begins at `:752`).

**Recommendation:** `fix`. Correct the row. It costs one sentence and it removes the impression that the move introduces the engine's Linux-only-ness rather than inheriting it.

---

## What was verified and held

| Plan claim | Verdict | Measurement |
|---|---|---|
| `anchored_walk.rs` is 3,034 lines | **holds** | `wc -l` → `3034` |
| The sandbox cannot reach the engine (edge runs engine → sandbox) | **holds** | `crates/giwri-engine/Cargo.toml:22:giwri-sandbox = { path = "../giwri-sandbox" }` |
| `giwri-engine` already declares `giwri-threshold` at `:39` | **holds, with a gate the row omits** (F7) | `Cargo.toml:34` is the `cfg(target_os = "linux")` table header |
| The engine reaches `giwri_threshold::process` from `git_provenance.rs` and `hermetic_store_tooling.rs` | **holds** | `git_provenance.rs:716`; `hermetic_store_tooling.rs:223,1012` |
| `giwri-sandbox` declares `giwri-threshold` unconditionally, for the portable check | **holds** | `crates/giwri-sandbox/Cargo.toml` `[dependencies]`, with that exact rationale in its comment |
| **One production coupling to GIWRI vocabulary** | **holds** | the only non-test `giwri_` import in the file is `crates/giwri-engine/src/anchored_walk.rs:68:use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;` |
| **No `Directory` method takes a `ReservedNamePolicy`** | **holds** | exhaustive grep: within the module the type appears only at `:62` (doc), `:106`/`:113` (its own definition and impl), and inside `mod tests`; every other occurrence in the workspace is in `capture.rs`, `capture_walk.rs`, `publish.rs`, `publish_mutation.rs`, `lib.rs` — never in an `anchored_walk` signature |
| **The tests needing a GIWRI crate are confined to `ReservedNamePolicy`'s own tests** | **holds** | the only `giwri_` references below `:1775` are at `:2361, 2363, 2379, 2382, 2385, 2399`, all inside the two tests named in F10. The plan's central structural invariant survives measurement. |
| The module doc at `:62` already calls the policy "the single exception … carried here rather than" | **holds** | exact quote at `:62-63` |
| Sixteen consumer modules, all in the engine | **holds** (the name list does not — F2) | 16 `.rs` files reference `anchored_walk`, all under `crates/giwri-engine/src/`, one of which is `lib.rs` |
| `Directory::descriptor_path` exists and states why `/proc/self/fd/<n>` is not a second resolution | **holds** | `:622-624`, with the argument at `:608-620` ("the kernel handing back the object the descriptor already holds … there is no directory entry in it to rename") |
| `/proc` resolves where `bind_scope` runs — helper `:388`, `:406`, `:727`, `:240` | **holds, all four exact** | `giwri-sandbox-helper.rs:388:bind_scope(root, scope)?;` · `:407` `SetupStep::MountProc` `create_dir_all` with the `mount` at `:409` · `:727:pivot_root(root, &parked)` · `:240:fs::write("/proc/self/uid_map", …)`. The reasoning also holds: `build` only makes `/` `MS_REC\|MS_PRIVATE` (`:351-359`) and mounts a tmpfs at the sandbox root before the bind loop, so the host `/proc` is still in the cloned table at `:388` |
| `nix` gates `renameat2` on `all(target_os = "linux", target_env = "gnu")` | **holds** | quoted in F14 |
| `mod anchored_walk;` at `lib.rs:198` carries no `cfg` | **holds** | `crates/giwri-engine/src/lib.rs:198` |
| `scripts/portable-check.sh` runs one command, scoped to `giwri-sandbox` | **holds** | `cargo check -p giwri-sandbox --target "${TARGET}"`, and CI runs it at `.github/workflows/ci.yml:224`; no gate cross-compiles `giwri-engine` |
| `scripts/check.sh` does not run `portable-check.sh` | **holds** | `check.sh` runs pre-commit, its tests, `ci-classify.test.sh`, clippy, git floor, `cargo test`, `coverage.sh` — and nothing else |
| `tempfile` is already in `giwri-threshold`'s dev-dependencies | **holds** | `crates/giwri-threshold/Cargo.toml` `[dev-dependencies] tempfile = { workspace = true }`; `nix` is also present as a Linux-gated dev-dependency, which the moved tests need (`:1782-1784`) |
| No rules-check assertion yet forbids a `giwri-` dependency in `giwri-threshold` | **holds** — item 1.2 is genuinely new | `scripts/rules-check.sh` mentions the crate only at `:27-49`, and only to reserve the `giwri_threshold` lib name |
| The moved body contains no `unsafe`, no `allow`/`expect`, no dylint exemption | **holds** | grep for `unsafe`, `cfg_attr`, `#[allow`, `#[expect` over the file → no matches |

---

## Questions

**Q1 — If `AFTER_MKDIR` becomes a `testing` feature on `giwri-threshold`, are the hooks acceptable in the ordinary library build?** Cargo unifies features across a single resolution, so `giwri-engine`'s dev-dependency on `giwri-threshold/testing` enables the feature for the normal dependency edge in the same `cargo test --workspace` invocation, and `scripts/check.sh` runs clippy and `coverage.sh` with `--all-features` regardless. The consequence is that a test-injection seam becomes compiled-in code in the crate whose entire purpose is that touching the OS has one correct path. Is that acceptable, or should F1's option 2 (re-split so the seam stays engine-side) be preferred on exactly that ground? This is a decision for the owner, not a defect I can settle from the tree.

**Q2 — What is `giwri-threshold`'s current coverage, actually?** The *Risks* section asserts "`giwri-threshold` currently holds 100% lines and functions over one module." That is plausible (the repository gate is 100%/100%/99% workspace-wide, so no crate can be below it) but it is a whole-workspace gate, not a per-crate figure, and `scripts/coverage.sh` prints a per-file table rather than per-crate totals. Step 1.4 asks the executor to "record both crates' figures" — from what output? If the answer is "sum the per-file rows", the item should say so.

**Q3 — Does `giwri-threshold` want a `#[cfg(test)]` witness inside `giwri-sandbox` (item 1.3), or an integration test?** A `#[cfg(test)]` `use` in the sandbox's library is compiled by `cargo test` and by `coverage.sh --lib`, but an unused import is denied under `clippy::all` at `-D warnings`, so the witness must be a real use of the type — which means constructing a `Directory`, which means a temp directory, in a crate whose lib tests may not have one. `crates/giwri-sandbox/tests/` already exists (`network_conformance.rs`, and `giwri-threshold` uses the same shape at `tests/auto_reaped_children.rs`) and would carry the witness without touching the library. Which does the owner want?

**Q4 — Should the new rules-check assertion (item 1.2) be crate-specific or general?** As written it names `crates/giwri-threshold/Cargo.toml` alone. The invariant it protects — a mechanism crate beside `giwri-domain` rather than beneath it — is one the repository may want stated for `giwri-domain` too, which has the same "no I/O, no cross toolchain" property. Scoping it to one crate is defensible (it is the crate whose *position* invites the dependency), but the plan should say the scope is deliberate.

---

## Convergence assessment

First round, so the trend signals are baselines rather than readings: 14 findings (4 blocking, 4 major, 6 minor), 4 questions, 0 premise failures against a plan of 26 checklist items across 5 phases. Item count is well inside the range the process treats as reviewable rather than splittable.

The findings cluster on one decision rather than scattering, which is the useful shape: **eleven of the fourteen** are consequences of the plan's single load-bearing claim that the move is byte-mechanical (F1, F2, F3, F5, F7, F9, F13 directly; F4, F10, F11, F12, F14 are measurement slips of the same origin — evidence recalled rather than re-measured against `c690984`). The structural thesis itself — that `ReservedNamePolicy` is the only GIWRI coupling, that no `Directory` method takes one, and that the GIWRI-vocabulary tests are confined to that type — was the thing most worth attacking and it **held under exhaustive measurement**. That is a strong plan with a weak claim attached to it.

The recommendation is **another round**, not a split and not a spike: nothing here needs measurement the tree cannot answer, and the fold is bounded — settle F1 (a real design choice), settle F6 (`EnginePrivateLocation`), and rewrite the *Risks* mitigation and the evidence table from measurement. The one thing to watch in round 2 is whether the fold for F1 grows the plan a phase at a time; if a third round produces new findings against the `testing`-feature machinery, the decision under review is F1's option 1 and the question to ask is whether the `publish.rs` seam should have crossed the boundary at all.

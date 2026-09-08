# Plan review round 1 — `agent-plans/2026-09-08-os-boundary-crate.md`

**Plan:** `agent-plans/2026-09-08-os-boundary-crate.md` ("a crate that owns the operating-system boundary")
**Snapshot:** `aa0ffd05f221c9a6bb76b550946fbe720ca185d4` (`main`), read at `/home/sonic/Projects/Alex/giwri/giwri-triage`
**Round:** 1 (no prior rounds; supersedes the one-round review of `agent-plans/2026-09-07-command-primitives-in-core.md` on `plans/command-primitives`)
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (prose; `workflows/plan-review/PROCESS.md` does not exist)
**Verdict:** `findings` — 13 findings (3 blocking, 6 major, 4 minor), 4 questions.

The plan's architectural thesis — one crate owning OS mechanism, Linux-gated, with a type-anchored dylint guard — is sound and is well supported by the snapshot. Almost every defect below is either (a) a present-tense claim that three landings on `main` in the two days since the plan was written have falsified, or (b) an evidence claim that does not survive being measured. Two of the three blocking findings are pure staleness; the third is a real gap the plan's own purpose demands it close.

---

## Findings

### F1 — "the two busy budgets differ five-fold today" is false; both are 500 ms

**Severity:** blocking

**Defect.** Phase 2 instructs the executor to pick between two budgets on the ground that "they differ five-fold today, and the wider one is the one the rationale supports." At this snapshot they are equal, so the instruction names a discriminator that does not exist and the item cannot be executed as written.

**Evidence.**

```
crates/giwri-sandbox/src/supervision.rs:52:const BUSY_ATTEMPTS: u32 = 125;
crates/giwri-sandbox/src/supervision.rs:53:const BUSY_INTERVAL: Duration = Duration::from_millis(4);
crates/giwri-engine/src/hermetic_store_tooling.rs:653:const BUSY_GRACE: Duration = Duration::from_millis(500);
```

125 × 4 ms = 500 ms, exactly `BUSY_GRACE`. The five-fold gap was closed by #92:

```
$ git show 270040d -- crates/giwri-sandbox/src/supervision.rs
-const BUSY_ATTEMPTS: u32 = 25;
+const BUSY_ATTEMPTS: u32 = 125;
```

The superseded draft stated this correctly in the past tense — `plans/command-primitives:agent-plans/2026-09-07-command-primitives-in-core.md`: "The two implementations agreed on half a second only by coincidence, and only after the sandbox side was widened; before that they disagreed by a factor of five." The fold converted a correct past-tense observation into a false present-tense one.

**Recommendation:** `fix`. Rewrite the item as: the two budgets already agree at 500 ms by two different encodings (an attempt count × interval, and a deadline); the crate records one budget with the *rationale* (a holder that may be a sandbox stage mid-setup), and states that the encodings differed until #92 so the equality is not to be treated as load-bearing. The remaining real design question — attempt-count loop vs. deadline loop — is not currently posed by the plan at all and should be.

---

### F2 — Phase 3's `StreamDrain::settle` fix has already landed; the item and its test are done

**Severity:** blocking

**Defect.** Phase 3 says: "`StreamDrain::settle` signals a group derived from an identifier its caller reaped with `try_wait`. Fix it as part of moving it, and keep a test that fails against the old ordering." That defect was fixed on `main` by #95 — which *is* the review snapshot's HEAD commit. The item is not executable: there is no old ordering left to fix, and the test it asks for already exists.

**Evidence.** The snapshot commit itself:

```
commit aa0ffd05f221c9a6bb76b550946fbe720ca185d4
    fix(sandbox): settle signals the group while the child still owns its identifier (#95)
```

`crates/giwri-sandbox/src/supervision.rs:249-262` now asks without reaping and reaps only after `settle`:

```
250:            if exited(&self.child) {
...
256:                // `exited` asked without reaping, so the child is still a
257:                // zombie here and still owns the process identifier `settle`
...
263:                    drain.settle(&self.child);
264:                }
265:                let status = self.child.wait()?;
```

and the regression test named in #95's message, `a_child_is_still_a_zombie_when_settle_is_asked_to_signal_its_group`, is in the same file.

**Recommendation:** `fix`. Delete the item and replace it with the invariant it now protects: `settle` must keep receiving an unreaped `&Child`, and phase 2's "group end carries its precondition structurally" is what should make that unloseable rather than restated in prose. Note the consequence for the argument: the plan's phase-2 bullet on structural preconditions is now *strengthened*, because the defect was fixed by adding a second copy of the fix (see F3), not by removing the possibility.

---

### F3 — The plan does not account for `exited()`, the third parallel copy, which #95 created two days ago

**Severity:** blocking

**Defect.** #95 fixed the pid-reuse defect in `giwri-sandbox` by copying `giwri-engine`'s solution: an `exited()` helper using `waitid(WEXITED|WNOWAIT|WNOHANG)`. There are now two semantically identical `exited()` implementations in two crates, at the exact boundary this crate is proposed to own. The plan's `Consumes` line does not name it; phase 3's two delete-lists (`spawn_past_transient_busy`/`BUSY_ATTEMPTS`/`BUSY_INTERVAL`; `spawn_through_busy`/`BUSY_GRACE`/`terminate_group`) omit it; and phase 4's lint legs (a start method on a `Command` receiver, `process_group` on a `Command`) would not catch a future third copy, because `waitid` on a raw `Pid` has no `Command` receiver. A plan whose thesis is "these mechanisms have one home" that leaves the freshest instance of the duplication out of scope has a hole in its own argument.

**Evidence.**

```
crates/giwri-sandbox/src/supervision.rs:346:fn exited(child: &Child) -> bool {
crates/giwri-engine/src/hermetic_store_tooling.rs:1055:fn exited(child: &Child) -> bool {
```

Both bodies compute `Pid::from_raw(i32::try_from(child.id()).unwrap_or(i32::MAX))`, build `WEXITED | WNOWAIT | WNOHANG`, and negate `matches!(waitid(..), Ok(StillAlive) | Err(_))`. They differ only in that the engine copy path-qualifies through `posix::sys::wait::` while the sandbox copy uses imported names — which is precisely the textual-difference/semantic-identity shape the plan already argues a clone detector cannot see.

The duplication gate did not flag it, as the prompt claims. Corroboration: #95 touched exactly one file and added no marker —

```
$ git show --stat aa0ffd0
 crates/giwri-sandbox/src/supervision.rs | 138 +++++++++++++++++++++++++++++++-
 1 file changed, 137 insertions(+), 1 deletion(-)

$ grep -n "clone-accepted" crates/giwri-sandbox/src/supervision.rs crates/giwri-engine/src/hermetic_store_tooling.rs
(no output)
```

`scripts/duplication.sh:6-7` requires "a production clone occurrence with no `clone-accepted:` marker beside it (UNTRIAGED)" to turn the check red; the baseline `scripts/duplication-baseline.json` is `"recorded": "2026-09-07"`, before #95, and was not re-recorded. The change merged.

**Recommendation:** `fix`, and treat it as the plan's strongest new evidence rather than only as a gap. Three consequences:
1. Add `exited` to `Consumes` and to both phase-3 delete lists; the crate owns "has this child ended, asked without reaping" as the counterpart to the group end.
2. Phase 2's structural-precondition item should be built around this pair specifically: the non-reaping question and the group end are one mechanism, and the token that proves the child is unreaped is what makes them safe to expose separately.
3. Phase 5's "why a lint rather than a ratchet" paragraph should cite this instance by date. It is a stronger argument than the two the plan currently makes, because the duplication was introduced *by a fix for the exact defect class*, two days after the plan was written, and the ratchet was silent.

---

### F4 — "Five, each found separately and fixed where it was found" is false: the bind-mount TOCTOU is unfixed and has its own live plan

**Severity:** major

**Defect.** The "Why" section lists five defects and asserts each was "fixed where it was found". The fifth — "a bind-mount whose source could be replaced between the check and the mount" — is not fixed. It is a Pending entry in `DEFERRED.md` with its own unexecuted plan, which the plan under review never mentions. That matters twice: the factual claim is wrong, and the plan's `Does not implement` line says "the filesystem slice … is the next plan" while an already-written, already-reviewed filesystem-boundary plan exists and is not reconciled against it.

**Evidence.**

```
DEFERRED.md:351:## Descriptor-based scope binding (TOCTOU) (2026-08-30; reprioritized 2026-09-03)
DEFERRED.md:353:- **What:** `bind_scope` resolves a scope source with `fs::metadata` (following symlinks) and later passes the original path to `mount`; between inspection and use, a writer able to alter the path or one of its symlink components may be able to redirect the bind …
DEFERRED.md:359:- **Plan:** `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`.
DEFERRED.md:360:- **Status:** Pending
```

The other four check out (see Confirmed-correct).

**Recommendation:** `fix`. Two edits: change the sentence to "four found and fixed where they were found, and one still open"; and add the TOCTOU plan to `Does not implement` by name, stating whether the eventual filesystem slice consumes it, supersedes it, or is orthogonal. An open defect is *better* evidence for the thesis than a fixed one — it is the boundary defect nobody has a home for — so the correction costs the argument nothing.

---

### F5 — "`giwri-domain` … has no dependencies" is false, and the `portable-check.sh` mechanism is misstated

**Severity:** major

**Defect.** The "Why" section's closing paragraph says: "It cannot be `giwri-domain`. That crate's worth is that it has no dependencies and no I/O, which is what lets `scripts/portable-check.sh` cross-compile the chain that reaches it". `giwri-domain` has three dependencies, and what lets `portable-check.sh` work is not the absence of dependencies but a specific, documented feature choice in one of them. This is the same class of unverified premise about a crate's dependency shape that refuted the predecessor draft's central claim.

**Evidence.**

```
crates/giwri-domain/Cargo.toml:11:[dependencies]
crates/giwri-domain/Cargo.toml:12:blake3.workspace = true
crates/giwri-domain/Cargo.toml:13:serde.workspace = true
crates/giwri-domain/Cargo.toml:14:uuid.workspace = true
```

and the actual reason the cross-check works, from the same file:

```
crates/giwri-domain/Cargo.toml:22:[target.'cfg(not(target_os = "linux"))'.dependencies]
crates/giwri-domain/Cargo.toml:23:blake3 = { workspace = true, features = ["pure"] }
```

restated by the script itself:

```
scripts/portable-check.sh:6:# so the Linux-only helper binary and library stay behind their `cfg` gates and
scripts/portable-check.sh:8:# blake3 uses its pure-Rust backend off Linux (crates/giwri-domain/Cargo.toml), so
scripts/portable-check.sh:9:# this needs no cross C toolchain or cross linker — only the target's std.
```

The "no I/O" half is true and is the load-bearing half — `grep -rn "std::fs\|std::io\|std::process\|std::net" crates/giwri-domain/src/` returns nothing.

**Recommendation:** `fix`. Replace with the accurate version: `giwri-domain` is reached by the cross-compiled chain (`giwri-sandbox` → `giwri-definition` → `giwri-domain`, per `crates/giwri-sandbox/Cargo.toml:16` and `crates/giwri-definition/Cargo.toml`), it carries no I/O and only dependencies that build for a foreign target without a cross C toolchain, and adding `nix` and `std::process` would end that. The conclusion ("it cannot be `giwri-domain`") is correct; only the premise needs replacing.

---

### F6 — The filesystem call-density figures are not reproducible and the conclusion inverts under normalization

**Severity:** major

**Defect.** The "Why" section opens with: "Filesystem call density runs opposite to the crate names: roughly 924 calls in the engine, 248 in the CLI, 132 in the sandbox, and 40 in `giwri-store`". Three problems: (a) the word "density" is applied to raw counts across crates that differ by an order of magnitude in size; (b) I could not reproduce the figures under any single obvious definition; (c) under a per-production-line normalization the ordering does not run "opposite to the crate names" — `giwri-sandbox`, the crate whose name *does* say OS, is by a wide margin the densest, and `giwri-store` and `giwri-engine` are within 50% of each other.

**Evidence.** Counting `std::fs::`/`fs::` calls plus `File::open|create`/`OpenOptions`, over `crates/<c>/src/**.rs` truncated at the first `mod tests {` (including `pub(crate) mod tests`):

| crate | prod fs calls | prod lines | per kloc |
| --- | --- | --- | --- |
| giwri-engine | 130 | 45000 | 2.9 |
| giwri-cli | 5 | 10119 | 0.5 |
| giwri-sandbox | 48 | 6882 | 7.0 |
| giwri-store | 14 | 7178 | 2.0 |

Whole-crate counts including test code and `tests/` directories give 768 / 226 / 218 / 39 — `giwri-store`'s 40 and the CLI's 248 are close to the plan's numbers, the engine's is 17% low, and the sandbox's 132 is nowhere near either 218 (whole crate) or 104 (`src/` only). Whatever definition produced 132 is not stated and I could not recover it.

The store doc quote is exact and does hold: `crates/giwri-store/src/lib.rs:1: //! The durable substrate everything else in GIWRI eventually rests on.`

**Recommendation:** `fix`, by weakening rather than by re-measuring. The density argument is not what carries this plan — the five defects and the two (now three) parallel implementations are. Either state the measurement method and the normalized figures and let the reader see that the sandbox is the dense crate, or drop the paragraph. Presenting unnormalized counts across crates of 7k and 45k production lines as "density", with numbers a reader cannot reproduce, is the weakest paragraph in an otherwise well-evidenced document and is the first thing an execution agent will cite.

---

### F7 — The `Supersedes:` paragraph is review residue above the strip line

**Severity:** major (process step 10)

**Defect.** Stripping `## Review history` and reading what remains, line 7 still carries: a round count ("One round of adversarial review refuted its central premise"), a finding count ("along with twelve other findings"), a fold claim ("every finding it drew is folded in here"), and a pointer to where the review lives ("the branch `plans/command-primitives` holds it and its review for provenance"). The process definition names exactly this material as belonging below the cut.

**Evidence.** Plan line 7, and the rule at `agent-plans/2026-08-29-plan-review-process-plan.md`, "Plan layout: the review history is one strippable section":

> "Everything a reviewer or fold needs to say about *how the plan got here* lives there: round entries, folds, finding transitions, a provenance map from finding to design sentence, **the narrative of superseded routes**, the location of probes, spike reports, and pre-fold snapshots."
> "Above that section … No finding id, round number, probe label, record path, or 'see Review history' appears there."

**Recommendation:** `fix`. Keep one reference-free sentence above the cut if a superseded-route note is wanted at all — "an earlier draft placed these mechanisms in the base types crate; it does not depend on that crate, and that crate's freedom from I/O is what the portable check rests on" is design, not history. Move the round count, the finding count, the fold claim and the branch name into `## Review history`, which is currently empty and is where the fold for this round will go anyway.

---

### F8 — Phase 4 adds a `Deny` blocking rule without the evidence package `docs/engineering-rules.md` requires

**Severity:** major

**Defect.** The repository has a normative procedure for proposing a blocking rule. Phase 4 produces the lint, its message, its fixtures and a docs entry, but the plan never names the procedure and does not commit to producing four of its eight required items: known false-positive boundaries, current repository hits, whether a ratchet is required rather than an unconditional ban, and expected maintenance and execution cost. The plan is not authoritative over `docs/`.

**Evidence.**

```
docs/engineering-rules.md:310:Rule creation therefore needs the same skepticism as production code. An agent may propose a rule and produce its evidence package; permanent blocking authority should require deliberate review.
docs/engineering-rules.md:312:At minimum, a proposed blocking rule should make clear:
docs/engineering-rules.md:314:- the failure class it is intended to prevent;
docs/engineering-rules.md:315:- representative real examples or a convincing reason the risk is structural;
docs/engineering-rules.md:316:- why the condition can be recognized mechanically with acceptably low ambiguity;
docs/engineering-rules.md:317:- valid and forbidden fixtures;
docs/engineering-rules.md:318:- known false-positive boundaries;
docs/engineering-rules.md:319:- current repository hits;
docs/engineering-rules.md:320:- whether existing violations require a ratchet rather than an unconditional ban;
docs/engineering-rules.md:321:- expected maintenance and execution cost.
```

The ratchet item is not academic here — the same document states the default preference:

```
docs/engineering-rules.md:17:If a useful blocking rule arrives after legacy violations already exist, prefer a ratchet: freeze new violations, burn the baseline down, then remove the baseline.
```

and there are ~22 pre-existing violating call sites (see Confirmed-correct, "roughly twenty"). Phase 4 offers two dispositions (exempt test targets, or annotate each site) without weighing the ratchet the document prefers, and phase 5 defends "lint rather than ratchet" only as prose to be written, not as a decision the plan makes.

**Recommendation:** `fix`. Add a phase-4 item that produces the eight-point package as the lint's own documentation, and make the test-target disposition an explicit third-way comparison including the ratchet. Note that "prefer a ratchet" is arguably *satisfied* by the test-target exemption — the plan should say so rather than leave it unaddressed.

---

### F9 — "The crate is Linux-gated, so nothing it needs reaches the portable types" states a mechanism that does not hold

**Severity:** major

**Defect.** The Scope's causal claim is wrong. `portable-check.sh` cross-compiles `giwri-sandbox`'s lib and bins for a non-Linux target, and `giwri-sandbox` will depend on the new crate (phase 3 moves four of its call sites there). The new crate is therefore *inside* the cross-compiled graph regardless of any `cfg` on its own body. "Linux-gated" does not exempt it; it only describes the discipline it must satisfy — and the plan never says which of the two available shapes it uses.

**Evidence.**

```
scripts/portable-check.sh:24:cargo check -p giwri-sandbox --target "${TARGET}"
```

`giwri-sandbox` satisfies the constraint two ways at once, and the plan must pick:

```
crates/giwri-sandbox/Cargo.toml:27:[target.'cfg(target_os = "linux")'.dependencies]
crates/giwri-sandbox/Cargo.toml:28:landlock = { workspace = true }
crates/giwri-sandbox/Cargo.toml:29:nix = { workspace = true }
```
plus per-item gating in the lib (`crates/giwri-sandbox/src/lib.rs:89,91,93,95,97,118,…: #[cfg(target_os = "linux")]`) and a non-Linux stub `main` in the helper binary.

**Recommendation:** `fix`. Replace the Scope sentence with the truthful one — the crate is compiled for the portable target as a `giwri-sandbox` dependency, so it carries `nix` under `[target.'cfg(target_os = "linux")'.dependencies]` and gates its own body, exactly as `giwri-sandbox` does — and add a phase-2 checklist item naming that gating shape. Phase 6 already runs the right gate; what is missing is the instruction that makes it pass. Also add the new crate to `Cargo.toml`'s `members` list in the same item; the plan never mentions it.

---

### F10 — The `Depends on:` line is stale: the crate renames have landed

**Severity:** minor

**Defect.** Line 8 states a dependency on unlanded work. The renames are on `main` at `ad978ea` (#94), two commits before the review snapshot.

**Evidence.**

```
$ git log --oneline -3
aa0ffd0 fix(sandbox): settle signals the group while the child still owns its identifier (#95)
e5c76b4 docs(plan): a crate that owns the operating-system boundary (#93)
ad978ea refactor: rename giwri-core to giwri-domain, giwri-exec to giwri-engine (#94)
```

`crates/giwri-domain/Cargo.toml:2: name = "giwri-domain"` and `Cargo.toml:3: "crates/giwri-domain",` / `Cargo.toml:7: "crates/giwri-engine",`.

**Recommendation:** `fix` — delete the line, or restate it as a landed fact ("the crate renames landed in #94; this plan uses the new names"). No other text in the plan treats the renames as future: every path in `Consumes` already uses `giwri-domain`/`giwri-engine` and all resolve.

---

### F11 — Phase 3's helper payload-launch item describes a bare spawn that no longer exists

**Severity:** minor

**Defect.** Phase 3 says "`giwri-sandbox/src/bin/giwri-sandbox-helper.rs`: the payload launch calls the crate, without asking for group leadership". The payload launch already goes through the shared primitive; #92 changed it. Only the *stage-1 to stage-2 re-exec* is still a bare spawn. The item as written implies a defect it will fix; it is in fact a one-line import relocation, and the plan's estimate of phase-3 work is correspondingly off.

**Evidence.**

```
crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs:916:        // Through the shared primitive, not a bare spawn. This is the exec of a
crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs:922:        let payload = giwri_sandbox::supervision::spawn_past_transient_busy(&mut launching);
```
versus the still-bare re-exec:
```
crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs:253:            Command::new(executable)
crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs:259:                .spawn(),
```

**Recommendation:** `fix` — reword to "re-point at the crate" and keep the re-exec item as the one that is a behaviour change. Worth noting that this also removes the last reason `spawn_past_transient_busy` is `pub` (`crates/giwri-sandbox/src/supervision.rs:115`), which the plan should record as a visibility narrowing rather than a silent deletion.

---

### F12 — Phase 1's "count nothing under a `tests/` directory" over-reads into an instruction that forbids a legitimate tier

**Severity:** minor

**Defect.** The premise is right about the coverage gate but the instruction it draws — "Place every one of these as a `#[cfg(test)]` unit test inside the crate's own source" — is stated as if a `tests/` directory were valueless. The repository runs integration tests as a deliberate, separate tier, and `giwri-sandbox` uses it for exactly the kind of kernel-mechanism evidence this crate will also want.

**Evidence.**

```
scripts/coverage.sh:52:  --lib \
scripts/coverage.sh:15:# --lib: measure instrumented coverage from library targets only.
scripts/coverage.sh:20:# Cargo integration tests and doctests are deliberately outside
scripts/coverage.sh:21:# this measurement contract. They are executed independently by
scripts/coverage.sh:22:# `cargo test --workspace --all-features` in scripts/check.sh
```
and `scripts/check.sh:23: cargo test --workspace --all-features` does run `crates/giwri-sandbox/tests/kernel_isolation.rs`.

**Recommendation:** `fix`, minimally. Keep the instruction — every listed phase-1 test must be an in-lib unit test, for the stated coverage reason — and add one clause: an integration target may be added *in addition*, never instead, when a property needs a separate process. Otherwise an executor reading this item will treat `tests/` as prohibited in a crate that may later want a real-kernel specimen.

---

### F13 — The crate is never named, and two production `Command` constructors are missing from `Consumes`

**Severity:** minor

**Defect.** (a) The plan says "the crate" throughout and never proposes a name. A workspace member needs one in `Cargo.toml`'s `members`, in every `[dependencies]` entry, in the lint's crate-name-based location exemption, and in the docs entries — and the plan's own "The name it replaced — `core` — is what made that mistake attractive in the first place" shows the repository treats crate names as load-bearing. (b) `Consumes` omits two production files that build `Command`s whose start path moves.

**Evidence.**

```
crates/giwri-sandbox/src/unsandboxed.rs:121:        let mut command = Command::new(program);
crates/giwri-sandbox/src/unsandboxed.rs:141:        let supervised = Supervised::start(&mut command, spec.timeout())
crates/giwri-sandbox/src/linux_namespaces.rs:121:        let mut command = Command::new(&self.helper);
```

Neither appears in the `Consumes` line (plan line 6). Both are indirect — they reach the primitive through `Supervised::start` — but the lint of phase 4 will see them, and an executor auditing "no production execution of a `Command` … remains outside the crate" (phase 3) needs to have been told they are expected.

**Recommendation:** `fix`. Name the crate in the title and Scope. Add both files to `Consumes` with a note that they construct but do not start, so the phase-3 audit expects them.

---

## Questions

**Q1 — Can the in-crate location exemption be exercised in a `dylint_testing` ui test at all?**
Phase 4 already asks the executor to "State the mechanism the in-crate fixture uses to exercise the location exemption, since every existing lint's exemption case is the attribute form rather than a location rule" — and that observation is correct (`lints/giwri_lints/ui/effect_result_swallowed.rs:26` and `lints/giwri_lints/ui/discarded_storage_result.rs:26` are the only two `cfg_attr` exemption fixtures, and there is no crate-name-based exemption anywhere in `lints/giwri_lints/src/lib.rs`; `is_item` at line 234 matches *definition* crates, not the local crate). Whether `dylint_testing::ui_test` lets a fixture crate be *named* so that a `cx.tcx.crate_name(LOCAL_CRATE)` exemption fires is a property of a tool I cannot exercise read-only. This is the plan's one genuinely unmeasured premise, and if it turns out the exemption cannot be covered, the 100%-function coverage gate and the "test the lints as the library's existing ones are tested" item collide. Candidate for the process's spike branch rather than another review round.

**Q2 — Does the group-end token design survive the 100% function-coverage gate?**
Phase 2 asks for "a token minted at spawn that borrows the unreaped child". A newtype with derived traits, `Debug`, or a `Drop` impl can add functions the workspace never calls, and `scripts/coverage.sh:53: --fail-under-functions 100` admits none. I have no evidence this bites — the existing types in `supervision.rs` manage it — but the plan's own warning ("Add no entry point that has no caller") suggests the executor should extend that caution to the token's trait surface.

**Q3 — Does `cargo dylint --all -- --workspace --all-targets` reach the `lints/giwri_lints` workspace's own exclusion correctly for a *new* member?**
`Cargo.toml:14: exclude = ["lints/giwri_lints"]`. Adding a member is routine, but the plan's phase-6 dylint item asks for the lint to be observed failing on each migrated call site, several of which are in `tests/` integration targets. That should work under `--all-targets`; I could not confirm it without running the gate.

**Q4 — Is `giwri-sandbox`'s `giwri-definition` dependency the right place for the new crate to sit in the graph?**
`crates/giwri-sandbox/Cargo.toml:16` shows `giwri-sandbox` depends only on `giwri-definition` among GIWRI crates. Phase 2 says the new crate depends "on nothing above it", which is presumably nothing at all. If so it sits beside `giwri-domain` rather than beneath it, and the workspace acquires a second root. That may be exactly right — mechanism and vocabulary are different subjects — but the plan does not say it, and a reader will reasonably assume the new crate depends on `giwri-domain`.

---

## Confirmed-correct

Checked against the snapshot and held up; these need not be re-verified:

- **Every path and symbol in `Consumes` exists under the given name.** `crates/giwri-sandbox/src/supervision.rs` — `spawn_past_transient_busy` (:115, `pub`), `BUSY_ATTEMPTS` (:52), `BUSY_INTERVAL` (:53), `Supervised::terminate_group` (:300, a method on `Supervised` using `self.pid`), `StreamDrain::settle` (:437). `crates/giwri-engine/src/hermetic_store_tooling.rs` — `spawn_through_busy` (:805), `BUSY_GRACE` (:653), `terminate_group` (:1082, a free function taking `&Child` — correctly distinguished from the sandbox method). `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs`, `crates/giwri-engine/src/git_provenance.rs`, `lints/giwri_lints/src/lib.rs`, `scripts/dylint.sh`, `scripts/portable-check.sh`, `docs/engineering-rules.md`, `docs/execution-sandbox-isolation.md` all exist. (See F3/F13 for what is *missing* from the line; nothing on it is wrong.)
- **Four of the five "Why" defects are real and were fixed where found.** FIFO close-on-exec: `c3c6f94 fix(sandbox): the engine's capture read end no longer crosses an exec`, with `1728a81 test(sandbox): the exec witness names the FIFO it must not find`. Helper `ETXTBSY`: `270040d`/`8e79df3` (#92). Reaped-identifier `SIGKILL`: `aa0ffd0` (#95). Inherited `GIT_INDEX_FILE`: `0d97c98 fix(hooks): the hook drops git's environment before running its witnesses`. The fifth is F4.
- **Phase 4's "roughly twenty test call sites start a `Command`" is accurate.** 22 by my count: `giwri-cli/src/why_execution_command.rs:5887`; `giwri-cli/tests/boundary_summon_execution.rs:94`; `giwri-engine/src/capture.rs:1183,1416,1811`; `giwri-engine/src/git_provenance.rs:778,1379`; `giwri-engine/src/publish.rs:6443`; `giwri-sandbox/src/capture.rs:879,1462`; `giwri-sandbox/tests/kernel_isolation.rs:524,877`; `giwri-sandbox/tests/least_authority_conformance.rs:232`; `giwri-sandbox/tests/resource_ceiling_mechanisms.rs:143,830,1034,1179,1283,1300,1345`; `giwri-sandbox/tests/support/store_realization.rs:54`; `giwri-store/tests/process_death.rs:206`. The remaining eleven `.status()` hits in `hermetic_store_tooling.rs` are on `NixStatus`, a domain type — which is exactly the false positive the plan's type-anchoring requirement exists to avoid, and a good fixture case.
- **`crates/giwri-sandbox/tests/resource_ceiling_mechanisms.rs:1300: let started = Command::new("/bin/true").status();`** — the capability probe the plan names as a site that must *not* route through the crate. It exists verbatim.
- **The repository does keep a type-aware lint tier, and the existing lints are tested as the plan says.** `lints/giwri_lints/src/lib.rs:378: impl<'tcx> LateLintPass<'tcx> for GiwriLints` with `check_item`/`check_local`/`check_expr`/`check_stmt`, resolving types through `LateContext` (`ty_adt_def` at :239, `def_path_str` at :244/:255/:314/:326/:354). Five lints, all `Deny` (`declare_lint_pass!` at :212). Tested by `lints/giwri_lints/src/lib.rs:548-550: #[test] … dylint_testing::ui_test(env!("CARGO_PKG_NAME"), "ui")` over `ui/*.rs` + `.stderr` pairs with an `auxiliary/giwri_store.rs` stand-in crate — so the "domain type whose method shares a name with an execution verb" fixture has a working precedent (`ui/auxiliary/giwri_store.rs` recognizes types "by crate name and item name"). `scripts/dylint.sh:41: cargo dylint --all -- --workspace --all-targets`, with warnings denied via the workspace lint config, and it is not in `scripts/check.sh` (`check.sh:18-24`).
- **The coverage-gate premise in phase 1.** `scripts/coverage.sh:52: --lib`, `--fail-under-functions 100`, `--fail-under-regions 99`, plus a separate zero-uncovered-lines lcov gate. A `tests/` directory genuinely contributes nothing to the measured numbers. (F12 concerns only the instruction drawn from this, not the premise.)
- **The `Non-goals` claim that five production sites call `std::process::id`, all minting staging/incoming names.** Exactly five: `giwri-engine/src/hermetic_blob_cache.rs:433`, `giwri-engine/src/materialization_cache.rs:341`, `giwri-engine/src/publish_mutation.rs:103`, `giwri-engine/src/runtime_cache_reclamation.rs:989`, `giwri-store/src/local_objects.rs:196`. The sixth apparent hit, `giwri-sandbox/src/linux_namespaces.rs:220`, is inside `pub(crate) mod tests` (:145) and correctly excluded.
- **The `Non-goals` routing-to-`Stdio` duplication claim.** `giwri-sandbox/src/unsandboxed.rs:60 fn routed(routing: &OutputRouting) -> Result<Stdio, …>` / `:81 fn sourced(routing: &InputRouting)` against `giwri-sandbox/src/bin/giwri-sandbox-helper.rs:292 fn open(routing: &OutputRouting) -> Staged<Stdio>` / `:315 fn source(routing: &InputRouting)`. Real duplication, both in `giwri-sandbox`, correctly excluded.
- **The `docs/execution-sandbox-isolation.md` premise behind the "not universal group leadership" non-goal.** `docs/execution-sandbox-isolation.md:86` records the two end mechanisms as a table row keyed on backend — "`kill(-1)` from the namespace's PID 1 (sandboxed) or `kill(-pgid)` (unsandboxed)" — and `:186` restates the namespace half. The plan's reading is faithful, including that the group half is an *unenforced* dimension on the unsandboxed backend.
- **The `giwri-store` doc quote.** `crates/giwri-store/src/lib.rs:1` verbatim.
- **Every production `Command` start site is one of the four the plan enumerates.** `supervision.rs:117,124` (inside `spawn_past_transient_busy`), `hermetic_store_tooling.rs:808` (inside `spawn_through_busy`), `giwri-sandbox-helper.rs:259` (the re-exec), `git_provenance.rs:717` (`.output()`). Nothing else in production starts a `Command`. Production `process_group` calls are exactly two — `supervision.rs:165`, `hermetic_store_tooling.rs:844` — both of which phase 3 moves.
- **`Status: Not Started`, correct.** No implementation work exists on `main` and the plan has not been authorized.

---

## Layout check (process step 10)

**Fails.** Stripping `## Review history` (currently a single placeholder sentence, correctly formed) leaves one block of review residue: the `Supersedes:` metadata line, which carries a round count, a finding count, a fold claim and a pointer to the branch holding the review. Recorded as F7.

Everything else above the cut is clean. The checklist items are reference-free — no finding ids, no round numbers, no history pointers — and phase 2's "the defect that the two existing copies disagree about" and phase 4's "since every existing lint's exemption case is the attribute form" read as design rationale rather than as review archaeology. The `## Review history` placeholder text ("Rounds are recorded here, and only here, so that this section can be removed mechanically") is itself correctly placed.

---

## Convergence assessment (process step 11)

**Recommendation: one fold, then one more round — but a fold with a specific and unusual instruction.**

Reading the signals named in `agent-plans/2026-08-29-plan-review-process-plan.md`:

- **Blocking findings:** 3, on round 1. No trend yet, but all three are staleness rather than design: F1 and F2 are claims that `main` falsified in the 48 hours between the plan's commit (`e5c76b4`, 2026-09-08) and this snapshot, and F3 is a duplication that landed inside that same window. The plan's *design* drew no blocking finding.
- **New findings per round:** 13 on round 1, which is unremarkable for a first pass and is inflated by the staleness cluster (F1, F2, F10, F11 are four instances of one cause).
- **Second-order share:** zero. There was no previous fold in this line.
- **Premise failures:** zero — every finding above is grounded in a quoted line at this snapshot. But note the *reviewed* premise failures: F1, F4, F5 and F6 are the plan asserting repository facts that do not hold, which is the mirror-image signal and the one that killed the predecessor draft. Four such errors in a 99-line document is a high rate, and three of them (F1, F4, F6) are in the "Why" section that carries the whole argument.
- **Checklist item count:** 32 items across six phases. Small, stable, and well below the ~30-item-per-slice threshold at which the process recommends splitting. No split needed.
- **Unmeasured premises carried forward:** one — Q1, whether the lint's in-crate location exemption can be exercised in a `dylint_testing` ui fixture. Every other premise in the plan is now measured.
- **Findings per decision:** no decision has accreted three findings. The closest is the "Linux-gated crate" decision (F5, F9), and both findings say the decision is right and the stated reason is wrong.

The reading: **this plan's architecture is not what needs another round.** The thesis holds and gained evidence during the review — F3 is a *third* parallel implementation of a boundary mechanism, introduced two days ago by a fix for the very defect class the plan cites, in a form the duplication ratchet demonstrably did not see. That is the strongest argument for a lint anyone has produced in this line, and it arrived after the plan was written.

What needs work is that the plan states repository facts in the present tense without re-checking them, and the repository moved underneath it three times. So the fold instruction is not "address 13 findings" but: **re-verify every present-tense factual assertion in the plan against `main` at fold time, and prefer past-tense or measurement-bearing phrasings that cannot go stale again** ("both budgets encode 500 ms today, by two different mechanisms" instead of "they differ five-fold"). Several findings (F1, F2, F4, F10, F11) close automatically under that instruction; F3, F5, F6, F7, F8, F9 need real edits.

Round 2 should then be short and should check three things only: that the "Why" section's four factual claims now hold; that `exited` is in scope with a stated home; and that the `Supersedes` residue is below the cut. It should **not** re-litigate the crate's existence.

**One spike is worth authorizing alongside the fold, not instead of it:** Q1. A half-hour probe that writes a throwaway `dylint_testing` fixture and checks whether a `LOCAL_CRATE` name exemption can be exercised at all would settle the only unmeasured premise in the plan, and it is exactly the "settle a premise by measurement" case the process defines. If the answer is no, phase 4's exemption mechanism changes — probably to the attribute form the existing five lints already use, applied once inside the new crate — and that is a change round 2 should see rather than discover during execution.

Not recommended: `split the plan` (32 items, one subject), `question the decision` (no decision is accreting findings), `stop` (no disagreement the loop cannot resolve). `freeze and execute` is close — the remaining design surface is small — but three blocking findings, two of which would have an executor doing already-landed work, is one fold short of it.

# Plan review round 2 — `agent-plans/2026-09-08-os-boundary-crate.md`

**Plan:** `agent-plans/2026-09-08-os-boundary-crate.md` (`giwri-threshold`, a crate that owns the operating-system boundary)
**Snapshot:** `5eb75ba` on `plans/os-boundary-fold`, read at `/home/sonic/Projects/Alex/giwri-fold` (code tree = `aa0ffd0`, `main`)
**Round:** 2 (round 1 record: `agent-plans/2026-09-08-os-boundary-crate-review-round-1.md`, immutable)
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (prose; `workflows/plan-review/PROCESS.md` does not exist)
**Verdict:** `findings` — 9 new findings (0 blocking, 4 major, 5 minor), 1 reopened finding, 4 questions.

Round 1's three blocking findings are genuinely closed and the crate's design is not re-litigated here. Eleven of thirteen findings resolved cleanly. But the round-2 brief's three checks do not all pass: one Why-section factual claim the fold *introduced* is false, the duplication table the fold rebuilt is still incomplete, and review residue sits above the strip line in a new place. Of the nine new findings, six cite text the fold wrote — the second-order share the process warns about.

---

## Round 1 finding transitions

| finding | claimed | verdict | evidence |
| --- | --- | --- | --- |
| F1 budgets differ five-fold | resolved | **resolved** | Plan:82 now states both encode 500 ms by two mechanisms and that they agreed only after #92 widened the sandbox side from 100 ms. Verified: `supervision.rs:52-53` (125 × 4 ms), `hermetic_store_tooling.rs:653` (500 ms), and `git show 270040d` changes `BUSY_ATTEMPTS` 25 → 125 (25 × 4 ms = 100 ms). The new encoding item at :83 is a real design question the plan had not posed. |
| F2 `settle` fix already landed | resolved | **resolved** | Plan:92 restates the item as the invariant to preserve and says in terms "This item is not a bug fix: the bug is already fixed on `main`." The named regression test exists: `supervision.rs:508 a_child_is_still_a_zombie_when_settle_is_asked_to_signal_its_group`. |
| F3 `exited` is a third parallel copy | resolved | **resolved** (for its stated scope) | `exited` appears in `Consumes` (:6) for both crates, in both phase-3 delete lists (:91, :93), in the duplication table (:29), in a phase-1 test (:69), in the phase-2 pairing item (:86) and in phase 4's blind-spot item (:108). Bodies re-verified identical modulo path qualification (`supervision.rs:346-359` vs `hermetic_store_tooling.rs:1055-1069`). The rebuilt argument around it carries two new defects — see N1 and N2 — but `exited` itself is in scope with a stated home. |
| F4 fifth defect is not fixed | resolved | **resolved** | Plan:13 now says "four fixed where they were found and one still open"; :19 marks the bind-mount defect **open** and cites `DEFERRED.md` "Descriptor-based scope binding (TOCTOU)", `Status: Pending` — verified at `DEFERRED.md:351-360`. The TOCTOU plan is declared in `Does not implement` (:9). See Q1 on the word chosen. |
| F5 `giwri-domain` has dependencies | resolved | **resolved** | Plan:37 now argues from no-I/O plus the `pure` blake3 backend, citing `crates/giwri-domain/Cargo.toml:22-23` — exact. `grep -rn "std::fs\|std::io\|std::process\|std::net" crates/giwri-domain/src/` still returns nothing. One citation slip (`portable-check.sh:8` vs `:7`) recorded as N5. |
| F6 density figures unreproducible | resolved | **resolved factually; created a layout defect** | The argument is withdrawn in terms (:41) and the normalized table (:43-49) reproduces exactly on line counts — I measured 45000 / 10119 / 6882 / 7178 production lines by the stated truncation. Call counts do not reproduce under the stated regex (I get 155 / 6 / 55 / 17 against the plan's 130 / 5 / 48 / 14); ordering and conclusion are unchanged. Keeping the withdrawal above the strip line is a new defect: N3. |
| F7 `Supersedes:` is review residue | resolved | **reopened** | The `Supersedes:` line is gone and the round/finding counts moved below the cut — that half is done. But the fold reintroduced the same defect class in two new places above the cut: line 3 `**Date:** 2026-09-08 (folded 2026-09-08 after review round 1)` carries a round number and a fold claim, which the layout rule names explicitly ("No finding id, round number, probe label, record path … appears there"); and :7 `Builds on:` ends "The draft was abandoned rather than patched.", which is narrative of a superseded route, the exact material the rule assigns to `## Review history`. F7 remains open. |
| F8 no evidence package for a `Deny` rule | resolved | **resolved** | Plan:103 commits to the eight-point package as the lint's own documentation and cites `docs/engineering-rules.md:312-321` — verified exact, all eight bullets at those lines. Plan:104 makes the disposition a three-way comparison naming the ratchet, and `docs/engineering-rules.md:17` is verbatim the ratchet preference. |
| F9 Linux gating does not exempt the crate | resolved | **resolved** | Scope (:5) now states the truthful mechanism; phase 2 gained the gating item (:81) and `members` (:79). Verified `cargo check -p giwri-sandbox --target` exists in `portable-check.sh` and `Cargo.toml:3-12` is the only per-crate registration in the repo (`coverage.sh`, `complexity.sh`, `duplication.sh` enumerate no crates). Line citation wrong — N5. |
| F10 `Depends on:` is stale | resolved | **resolved** | Line removed; no text in the plan treats the renames as future. `ad978ea` is on `main`. |
| F11 helper payload launch already fixed | resolved | **resolved** | Plan:94 is now "a one-line import relocation, not a behaviour change" and :95 keeps the re-exec as the behaviour change; `giwri-sandbox-helper.rs:922` goes through the primitive and `:253-259` is still a bare `.spawn()`. The visibility narrowing is its own item at :96, and `supervision.rs:115` is still `pub`. |
| F12 `tests/` over-read | resolved | **resolved** | Plan:73 adds "may be added *in addition* — never instead" with the `kernel_isolation.rs` precedent, keeping the `--lib` coverage reason intact. |
| F13 crate unnamed; two files missing | resolved | **resolved** | Named `giwri-threshold` in the title, Scope and phase 2. Name checked against `scripts/rules-check.sh:20-24` — the ban list is `util\|utils\|helper\|helpers\|core\|common\|misc\|shared\|base\|manager\|handler`; `threshold` is not on it, so the crate-name rule passes. "threshold" appears nowhere in `docs/`, so it collides with no existing lore term. Both construct-only files are in `Consumes`. The gloss the fold added about them is wrong — N6. |
| Q1 in-crate lint exemption | carried → spike | **carried, with a defect** | Promoted to phase 0. Still unmeasured, correctly. The phase-0 item's framing is defective — N7. |
| Q2 token trait surface | resolved | **resolved** | Folded into phase 2 at :87 as a caution, citing the no-uncovered-function gate. |
| Q3 dylint `--all-targets` on a new member | carried | **carried, correctly** | Not settleable read-only; phase 6 (:121) still observes the lint failing on each migrated site, which would expose it. |
| Q4 dependency position | resolved | **resolved** | Plan:80 states the crate sits beside `giwri-domain` rather than beneath it, with the reason. |

**Net: 11 of 13 findings genuinely closed, 1 closed-with-consequences (F3), 1 reopened (F7).**

---

## New findings

### N1 — "The third pair is two days old" is false; #95 landed 24 minutes after the plan merged

**Severity:** major

**Defect.** The Why section's central evidence sentence turns on an interval that does not exist. Plan:31 says "The third pair is two days old," and :33 says the duplication was introduced "two days after the plan was written, by a competent contributor, with the ratchet green." Every event named happened on 2026-09-08, within about seventy-seven minutes of each other. This is the same class of unverified present-tense assertion that produced four of round 1's findings, reintroduced by the fold that was instructed to eliminate it — and it is in the sentence the plan calls "this is the plan's central evidence".

**Evidence.**

```
59f28e6 2026-09-08 00:14:49 -0700 docs(plan): a crate that owns the operating-system boundary  (the plan, authored)
270040d 2026-09-08 00:32:53 -0700 fix(sandbox): the helper waits out a busy payload … (#92)
ad978ea 2026-09-08 01:07:00 -0700 refactor: rename giwri-core to giwri-domain … (#94)
e5c76b4 2026-09-08 01:07:28 -0700 docs(plan): a crate that owns the operating-system boundary (#93)  (the plan, merged)
aa0ffd0 2026-09-08 01:31:44 -0700 fix(sandbox): settle signals the group … (#95)
```

24 minutes after the plan merged; 77 minutes after it was written. Today is 2026-09-08, so the pair is hours old, not two days.

**Recommendation:** `fix`. The true interval is *stronger* evidence, not weaker: the duplication was introduced by a fix for the plan's own defect class less than half an hour after the plan describing that class merged, with the ratchet green. State the interval as a measurement ("#95 landed at 01:31 on 2026-09-08, twenty-four minutes after #93 merged this plan") rather than as an elapsed-time phrase that goes stale by the day.

---

### N2 — The duplication table's group-end row omits a third production copy: `StreamDrain::settle`

**Severity:** major

**Defect.** The table at :25-29 presents "end everything the child started" as a two-crate pair. There are three production implementations of the negate-the-identifier-and-`SIGKILL` mechanism, two of them inside `giwri-sandbox` itself. `StreamDrain::settle` does not call `Supervised::terminate_group`; it re-derives the negated group from `child.id()` and issues its own `kill`. The consequence is not only argumentative: phase 3 (:91) routes "the start, the ceiling kill, the backstop kill and the non-reaping question" through the crate and never mentions settle's kill, while phase 3's audit item (:98) demands that "each remaining `kill` to a negative identifier is either the crate's or a documented non-group case". Settle's is neither, so the audit as written fails against the plan's own migration, and the executor is left to invent a disposition.

**Evidence.** Production group-end sites, `mod tests` excluded:

```
crates/giwri-sandbox/src/supervision.rs:300:    fn terminate_group(&self) {
crates/giwri-sandbox/src/supervision.rs:307:        let _ = kill(Pid::from_raw(-group), Signal::SIGKILL);
crates/giwri-sandbox/src/supervision.rs:452:        let _ = kill(Pid::from_raw(-group), Signal::SIGKILL);   // inside StreamDrain::settle
crates/giwri-engine/src/hermetic_store_tooling.rs:1090:    let _ = posix::sys::signal::kill(
crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs:983:  let _ = kill(Pid::from_raw(-1), Signal::SIGKILL);        // the documented non-group case
```

`settle`'s body (`supervision.rs:449-452`) is the engine's copy, not the method's: it takes `&Child` and converts `child.id()`, where `Supervised::terminate_group` converts the retained `self.pid`. The plan already knows `settle` exists — it is in `Consumes` (:6) and has its own phase-3 item (:92) — but that item is only about preserving the unreaped-`&Child` ordering, and says nothing about the kill.

**Recommendation:** `fix`. Add the third occurrence to the table (it makes the pair-count argument stronger: the sandbox crate holds two copies of one mechanism), and add a phase-3 item routing `settle`'s group end through the crate. Note that this is the item that forces the phase-2 token to work for a caller holding only a `&Child` — which is the design constraint the plan's structural-precondition item most needs.

---

### N3 — The withdrawn call-density argument is superseded-route narrative above the strip line

**Severity:** major (process step 10)

**Defect.** `### On the call-density figures` (:39-50) opens "An earlier version of this section argued from raw filesystem-call counts across crates. That argument does not survive normalization and is withdrawn," and closes with a table the plan itself says "is not evidence for this plan either way." Strip `## Review history` and read the rest as an execution plan: an executor meets a whole numbered-out section whose stated content is that it supports nothing. The layout rule assigns exactly this material — "the narrative of superseded routes" — to `## Review history`, and requires that above the cut the plan "reads as a normal guided execution plan". A withdrawn argument is not review residue by the letter (it carries no finding id or round number), but it is residue of the same kind, and it is the largest block of it in the document.

**Evidence.** `agent-plans/2026-08-29-plan-review-process-plan.md`, "Plan layout: the review history is one strippable section":

> "Everything a reviewer or fold needs to say about *how the plan got here* lives there: round entries, folds, finding transitions, a provenance map from finding to design sentence, **the narrative of superseded routes**, the location of probes, spike reports, and pre-fold snapshots."

and, on what a design paragraph looks like: "Design paragraphs state the rule and the measurement that justifies it … not the round that found it."

**Recommendation:** `fix`. Move the whole subsection into `## Review history` under the F6 transition, where the fold's own reasoning for withdrawing it already sits. If the normalized table is worth keeping at all, it is worth keeping as one design sentence above the cut — "filesystem-call density does not distinguish these crates and is not part of this plan's case" — with the table below. Round 1's F6 offered "state the method and figures, or drop the paragraph"; the fold did both at once, and the layout rule settles which.

---

### N4 — The phase-2 token proves the child is unreaped but not that it leads a group

**Severity:** major

**Defect.** Two phase-2 items are underdetermined against a phase-3 requirement. :85 makes group leadership "a parameter of starting, not an assumption of it"; :86 asks for "a token minted at spawn that borrows the unreaped child … such that the group end cannot be named without one". A token minted at *every* spawn witnesses only that the child is unreaped. Phase 3 (:95) then requires a start that deliberately does *not* ask for leadership — the stage-1→stage-2 re-exec, which "must stay in the group the engine's ceiling signals". If that start yields the same token, the crate's signature permits `terminate_group` on a child whose group is its *parent's* group: the helper would be able to name a call that `SIGKILL`s the engine's own group. That is a boundary defect of exactly the class the crate exists to make unnameable, and it is introduced by the plan's own composition of two items rather than present in the code today.

**Evidence.** Plan:85, :86, :95. In today's code the two properties are welded together — `Supervised::start_telling` unconditionally calls `command.process_group(0)` (`supervision.rs:165`) before spawning, and `Supervised::start` is a delegation to it (`supervision.rs:143-145`) — so no live caller can hold a non-leader in a group-endable handle. Splitting leadership out, as :85 requires, is what creates the case.

**Recommendation:** `fix`. State in :86 that the token witnesses both facts, or that only a leadership-requesting start returns a group-end token and a non-leader start returns a plain child handle. One sentence settles it, and it is the item the plan leans on hardest ("A signature that accepts a bare child invites the reaped-identifier defect at every future call site").

---

### N5 — Three line citations in executable items point past the end of the file they cite

**Severity:** minor

**Defect.** Phase 2 (:81) cites `scripts/portable-check.sh:24`; the file is 21 lines long and the `cargo check` is line 21. Phase 4 (:104) cites `scripts/dylint.sh:41`; the file is 38 lines long and the `--all-targets` invocation is line 38. The Why section (:37) cites `scripts/portable-check.sh:8` for the pure-backend statement; line 8 is "this needs no cross C toolchain or cross linker — only the target's std", and the statement being relied on is line 7. The first two were carried verbatim from round 1's record without re-verification, which is the second-order pattern §2's between-rounds requirement exists to prevent (step 1: verify the finding's premise against the exact snapshot — including the evidence you are about to copy).

**Evidence.**

```
$ wc -l scripts/portable-check.sh scripts/dylint.sh
  21 scripts/portable-check.sh
  38 scripts/dylint.sh
scripts/portable-check.sh:21:cargo check -p giwri-sandbox --target "${TARGET}"
scripts/dylint.sh:38:cargo dylint --all -- --workspace --all-targets
scripts/portable-check.sh:7:# blake3 uses its pure-Rust backend off Linux (crates/giwri-domain/Cargo.toml), so
```

Every other citation I checked is exact: `crates/giwri-domain/Cargo.toml:22-23`, `docs/engineering-rules.md:312-321` and `:17`, `docs/execution-sandbox-isolation.md:86`, `DEFERRED.md:360`, `docs/lore.md:150`, `supervision.rs:115/300/346`, `hermetic_store_tooling.rs:805/1055/1082`, helper `:253-259`, `unsandboxed.rs:121`, `linux_namespaces.rs:121`, `resource_ceiling_mechanisms.rs:1300`.

**Recommendation:** `fix`. Correct to `:21`, `:38` and `:7`.

---

### N6 — `linux_namespaces.rs` reaches the start through `start_telling`, not `Supervised::start`

**Severity:** minor

**Defect.** The gloss the fold added for F13 is wrong for one of the two files. `Consumes` (:6) says both files "*construct* a `Command` and reach the start through `Supervised::start`", and phase 3's audit item (:98) repeats it: "they construct a `Command` and start it through `Supervised::start`, which is the crate's caller, not a second start path." `linux_namespaces.rs` calls `Supervised::start_telling` directly. There are two `pub(crate)` start entry points, not one, and an executor auditing "no production execution of a `Command` … remains outside the crate" against a single named function will not find the second.

**Evidence.**

```
crates/giwri-sandbox/src/supervision.rs:143:    pub(crate) fn start(command: &mut Command, limit: Duration) -> io::Result<Self> {
crates/giwri-sandbox/src/supervision.rs:144:        Self::start_telling(command, limit, None)
crates/giwri-sandbox/src/supervision.rs:158:    pub(crate) fn start_telling(
crates/giwri-sandbox/src/unsandboxed.rs:141:        let supervised = Supervised::start(&mut command, spec.timeout())
crates/giwri-sandbox/src/linux_namespaces.rs:134:        let supervised = Supervised::start_telling(
```

**Recommendation:** `fix`. Say "through `Supervised::start`/`start_telling`" in both places. Worth noting for phase 2: `start_telling` writes the request to the child's stdin under the same ceiling, which is supervision policy and stays in `giwri-sandbox` — the crate takes only the spawn beneath it.

---

### N7 — Phase 0 contradicts the process on spike authorization, is placed after phase 6, and omits two of the five things a spike proposal must state

**Severity:** minor

**Defect.** Three problems in one item. (a) The heading says the spike is "safe to run before authorization". The process definition says the opposite in terms: a spike is authorized work whose approval is a maintainer decision distinct from authorizing the plan, and `CLAUDE.md` says a plan is a proposal until explicitly authorized. A plan cannot grant itself an exemption from the rule that governs it. (b) The section is numbered 0 but placed after `### 6. Validation`, so an executor reading top to bottom meets the closing gate and then a step that must run before phase 4. (c) The process requires a spike proposal to state what it must *not* do ("no production code path change, no plan execution beyond the slice") and the form its evidence takes; the item states the question, the mechanism and the dependent plan items, but neither of those two.

**Evidence.** Plan:124-126 against `agent-plans/2026-08-29-plan-review-process-plan.md`, "Spike branch: settling a premise by measurement":

> "the responder proposes a spike as a bounded checklist slice — the questions it must answer, the mechanism it will exercise, the form its evidence takes …, what it must *not* do (no production code path change, no plan execution beyond the slice), and the plan items whose wording depends on the answer."
> "Approval of a spike is a maintainer decision, distinct from authorizing the plan: a spike is authorized work, and this repository's planning rule is that plans are proposals until explicitly authorized."

**Recommendation:** `fix`. Drop "(and safe to run before authorization)" and say instead that the spike is separable and can be authorized on its own; move the section above `### 1.` so the numbering and the reading order agree; add the two missing statements. Phase 4's "Settle by the spike below" (:110) becomes "the spike in phase 0" once it moves.

---

### N8 — "turns red only on a production clone occurrence with no marker" understates `duplication.sh`

**Severity:** minor

**Defect.** Plan:31 characterizes the gate as having one red condition. The script's own header names three failure conditions, two of which are red: untriaged/empty/stale markers, and a CEILING breach; the recorded baseline is a warn-only ratchet. The plan's inference — the detector cannot have reported the clone, because the gate was green and no marker exists — is sound, but the word "only" makes the premise false and the argument harder to check.

**Evidence.**

```
scripts/duplication.sh:4:# Copy-paste detection over the workspace's Rust sources. Three things fail it:
scripts/duplication.sh:6:#   * a production clone occurrence with no `clone-accepted:` marker beside it
scripts/duplication.sh:15:#   * a CEILING: production duplication past it turns the check red;
scripts/duplication.sh:16:#   * a recorded BASELINE (ratchet): any rise is warned about even far under the
```

The rest of the claim holds: `grep -n "clone-accepted"` returns nothing in either file, and `scripts/duplication-baseline.json:8: "recorded": "2026-09-07"`.

**Recommendation:** `fix`. Rewrite as the inference it is: the gate goes red on an unmarkered production clone occurrence; neither file carries a marker; #95 merged green; therefore the detector did not report the pair as a clone at all — which is the point, since the copies differ only in path qualification.

---

### N9 — "a fourth copy of the non-reaping question" miscounts

**Severity:** minor

**Defect.** Phase 4 (:108) says "a fourth copy of the non-reaping question would be a `waitid` on a raw `Pid`". There are two copies today (`supervision.rs:346`, `hermetic_store_tooling.rs:1055`), which the plan itself calls "the third pair"; the next one is the third copy, not the fourth. The item is executable either way, but the number an executor writes into `docs/engineering-rules.md` would be wrong.

**Evidence.** Plan:29 (the table row naming two) against :108.

**Recommendation:** `fix`. "A further copy" avoids the count entirely and does not go stale.

---

## Questions

**Q1 — Is "consumes" the right relationship to the TOCTOU plan, and which lands first?**
`Does not implement` (:9) says the filesystem slice "**consumes**" `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`. Nothing in that plan contradicts it — its sequencing is exploit-first (T0 real-kernel specimen, then a forced-race challenge seam, then descriptor-anchored binding), and its `Does not implement` excludes "new filesystem-binding semantics", so it does not claim the home this crate would own. But `consumes` in this repository's plan metadata names inputs a plan *reads* — documents, schemas, existing surfaces — and an unexecuted sibling plan is not that. What the gloss actually describes is a sequencing dependency on the TOCTOU plan's *measured outcome*. The open question is the order: if the TOCTOU hardening lands descriptor-anchored mount attachment inside `bind_scope` first, the filesystem slice inherits a mechanism it must then move, and the two plans should say which of them expects to be second. Not a finding — no contradiction exists yet — but one sentence would settle it.

**Q2 — Does `threshold` satisfy `docs/lore.md`'s naming rule, as against merely not failing `rules-check`?**
The mechanical check passes: `scripts/rules-check.sh:20-24` bans `util|utils|helper|helpers|core|common|misc|shared|base|manager|handler` for a crate stem after dropping `giwri-`, and `threshold` is not among them; the same list governs module components. "threshold" also appears nowhere in `docs/`, so it takes no existing lore term. The prose rule at `docs/lore.md:150` is stricter than the ban list — "modules are named for coherent responsibilities … Generic buckets are rejected before dependency gravity turns them into accidental architecture" — and `threshold` names a *place* rather than a responsibility, which is the shape ("the boundary crate") that attracts unrelated boundary-ish code. The plan's own module-doc item (:79) is the mitigation and is well written. Recording as a question because I have no evidence the name has caused a problem, and because the alternative the fold rejected (`giwri-host`) is genuinely worse in a codebase that already says "host filesystem".

**Q3 — The withdrawn density table's call counts do not reproduce under the method it states.**
Reproducing "each file truncated at its first `mod tests`" gives the plan's production line counts exactly — 45000, 10119, 6882, 7178 — so the truncation is right. Counting `std::fs::`/`fs::` plus `File::open|create` and `OpenOptions` as stated gives 155 / 6 / 55 / 17 against the plan's 130 / 5 / 48 / 14. The ordering, the ratios and the conclusion are unaffected. Under N3 the table moves below the cut and the discrepancy stops mattering; if any of it stays above the cut, the regex needs stating.

**Q4 — carried from round 1 (Q3): does `cargo dylint --all -- --workspace --all-targets` behave for a new workspace member?**
Still not settleable read-only, and phase 6 (:121) still exercises it by observing the lint fail on each migrated site. No change.

---

## Confirmed-correct

Verified at this snapshot; the round-2 brief's checks 1 and 2 pass except where a finding says otherwise.

- **The four fixed defects and the one open one.** `c3c6f94` (FIFO close-on-exec), #92 `270040d` (helper `ETXTBSY`), #95 `aa0ffd0` (reaped-identifier `SIGKILL`), #89 (`GIT_INDEX_FILE`); the fifth is `DEFERRED.md:351-360`, `Status: Pending`. The count sentence at :13 is now accurate.
- **The duplication table's three pairs, by file and line.** `supervision.rs:115` / `hermetic_store_tooling.rs:805`; `supervision.rs:300` / `hermetic_store_tooling.rs:1082`; `supervision.rs:346` / `hermetic_store_tooling.rs:1055`. All six symbols exist at the cited lines. (What the table *omits* is N2.)
- **The `exited` bodies are semantically identical and differ only in path qualification.** Both compute `Pid::from_raw(i32::try_from(child.id()).unwrap_or(i32::MAX))`, build `WEXITED | WNOWAIT | WNOHANG`, and negate `matches!(waitid(Id::Pid(pid), flags), Ok(StillAlive) | Err(_))`; the engine copy spells every one through `posix::sys::wait::`. Verbatim as the plan describes.
- **No `clone-accepted:` marker in either file, and the baseline predates #95.** `scripts/duplication-baseline.json:8: "recorded": "2026-09-07"`; `aa0ffd0` is dated 2026-09-08. #95 is on `main`, so it passed the gate. (The characterization of *which* condition would have fired is N8.)
- **The `giwri-domain` claims.** Three dependencies (blake3, serde, uuid); `[target.'cfg(not(target_os = "linux"))'.dependencies] blake3 = { features = ["pure"] }` at `:22-23`; no `std::fs`/`std::io`/`std::process`/`std::net` anywhere in its `src/`.
- **`exited` is in scope with a stated home** — check 2 of the brief. `Consumes` :6, phase-1 test :69, phase-2 pairing :86, both phase-3 delete lists :91 and :93, phase-4 blind spot :108.
- **`Cargo.toml`'s `members` is the only per-crate registration a new crate needs.** No script enumerates crates: `coverage.sh` measures `--lib` workspace-wide, `duplication.sh` and `complexity.sh` walk `crates/`, `rules-check.sh` walks `git ls-files -- 'crates/*/Cargo.toml'`. Phase 2's `members` item is sufficient.
- **The crate name passes `scripts/rules-check.sh`.** See Q2.
- **The two construct-only files remain as the plan expects.** `unsandboxed.rs:121` and `linux_namespaces.rs:121` both `Command::new`; neither calls a start method on it, so neither leg of the phase-4 lint would fire on them. (Round 1's F13 said the lint "will see them"; the plan's phase-3 wording is the more accurate of the two. The `Supervised::start` half is N6.)
- **Six production `Command::new` sites, four production start sites.** Constructions: `hermetic_store_tooling.rs:830`, `git_provenance.rs:705`, `linux_namespaces.rs:121`, `unsandboxed.rs:121`, helper `:253` and `:902`. Starts: inside `spawn_past_transient_busy`, inside `spawn_through_busy`, helper `:259`, `git_provenance.rs:717`. Production `process_group` calls remain exactly two (`supervision.rs:165`, `hermetic_store_tooling.rs:844`), both inside code phase 3 moves.
- **`docs/engineering-rules.md:312-321`, `:17`, and `docs/execution-sandbox-isolation.md:86`** say what the plan says they say, verbatim.
- **`Status: Not Started`** — no implementation work exists; the fold changed only the plan and added the round-1 record.

---

## Layout check (process step 10)

**Fails**, on two items above the cut.

1. Line 3, `**Date:** 2026-09-08 (folded 2026-09-08 after review round 1)` — a round number and a fold claim in the plan's metadata. This is F7's defect class, reintroduced; F7 is reopened rather than counted as a new finding. The fold date belongs in `## Review history`, which already records it.
2. `### On the call-density figures` (:39-50) — a superseded-route narrative and a table the section itself says supports nothing. N3.

Borderline and recorded but not counted separately: `Builds on:` (:7) ends "The draft was abandoned rather than patched.", which is history rather than design; round 1's F7 sanctioned a reference-free design sentence there and the fold added one sentence more than that. Folded into F7's reopening.

Everything else above the cut is clean. Checklist items carry no finding ids, round numbers or record paths; `#92`/`#95` references are repository history, which the rule does not forbid; :92's "the bug is already fixed on `main`" and :96's "(#92)" read as design rationale for why an item exists. `## Review history` itself is well formed: the fold table records premise verification, enumerated options and a reasoned choice for every finding, which is exactly what §2's between-rounds requirement asks for and which no previous fold in this repository has recorded this completely.

---

## Convergence assessment (process step 11)

**Recommendation: one more fold, then a verification-only round 3 restricted to the fold's own edits.** Not converged; not far from it.

Reading the signals:

- **Blocking findings:** 3 → **0**. Monotone fall, and the fall is real: all three round-1 blockers are closed against the snapshot, and the design still draws no blocking finding.
- **New findings, all severities:** 13 → **9** (0 blocking, 4 major, 5 minor), plus one reopened. Falling, but not fast, and two of the majors (N2, N4) change what gets built rather than what the document says.
- **Second-order share:** **high — 6 of 9**. N1, N5, N6, N7, N9 and the reopened F7 all cite text the fold introduced or copied; N3 exists only because of an edit the fold made. This is the signal the process singles out ("Above roughly half, the folds themselves are the defect source"). It is mitigated by the fact that the fold's substance was right — every one of these is a sentence-level error inside a correct decision — but it is the reason round 3 should exist rather than the plan going straight to execution.
- **Premise failures:** zero against the fold; the fold's own table rejected nothing, and I found no round-1 finding whose premise it should have rejected. But two of round 1's *evidence citations* were wrong (`portable-check.sh:24`, `dylint.sh:41`) and the fold copied both — the between-rounds requirement's step 1 covers the finding's premise and should be read to cover the evidence it carries.
- **Checklist item count:** 32 → **45**. Growing, and this is the one signal moving the wrong way. Most of the growth is warranted (the eight-point evidence package, the gating shape, `members`, the encoding decision, the visibility narrowing, the three-way ratchet comparison, the lint's blind spot, the spike), and 45 is still under the ~30-per-slice splitting threshold applied to a plan of one subject with two natural halves. If round 3 pushes it past roughly sixty, split the lint into its own line — it is already the phase with its own evidence package, its own spike and its own fixtures.
- **Findings per decision:** no decision has accreted three. The closest is the phase-2 token (Q2 in round 1, N4 here) — two findings, both saying the design is right and its statement is incomplete. Watch it; do not question it yet.
- **Unmeasured premises carried forward:** still exactly one, Q1/phase 0, correctly promoted to a spike. Authorize it alongside the fold; it is thirty minutes of work and it is the only thing in the plan nobody knows the answer to.

The line is converging. Round 2 found no defect in the crate's existence, its boundary, its gating, its lint tier or its non-goals, and the two majors that touch design (N2's third group-end copy and N4's token) both *strengthen* the plan's thesis in the same way F3 did — the mechanism the crate wants to own turns out to be copied one more time than anyone had counted. The fold's discipline was good; its proofreading against the snapshot was not, and the fix is a narrower instruction rather than a further round of analysis.

**Fold instruction for round 3:** N2 and N4 are design edits and need the options-and-reason treatment. N1, N5, N6, N8, N9 are corrections, and every one of them is a claim the fold could have checked with one command — before editing, re-run every file:line citation and every elapsed-time phrase in the document against the snapshot, including citations inherited from a review record. N3 and the reopened F7 are one layout pass. Round 3 should read only the diff from `5eb75ba`, confirm those transitions, re-run the strip test, and consume the phase-0 spike's result if it has been authorized and run. If round 3 finds nothing new, this line is converged and the recommendation becomes **freeze and execute**.

Not recommended: `split the plan` (one subject, 45 items, though see the item-count signal); `question the decision` (nothing is accreting); `stop` (no disagreement). `freeze and execute` is one fold away and would be the right call today if N2 did not change the phase-3 work list.

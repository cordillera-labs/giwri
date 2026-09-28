# Plan review round 6 — `agent-plans/2026-09-17-capture-unmapped-reporting.md`

**Plan:** `agent-plans/2026-09-17-capture-unmapped-reporting.md` ("unmapped paths are reported, and may refuse admission")
**Snapshot:** `2aec4be` ("docs(plan): two attributions follow the descent move"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. The branch is `main` at `d926f3d` plus plan documents only, so every code citation below is a citation of `main` after #113, the crate split.
**Round:** 6. The fold under review is `0422001` ("docs(plan): descent and the unmatched warning move to slice 4, which gains a spike"), joint with slice 4's round 3, plus the one-line attribution residue fix `2aec4be`. Slices 1, 2 and 4 are read; none is reviewed here.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "One round", "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — all 42 prior findings and all three questions resolved (15 of them *moot* rather than merely resolved: their subject is not in this plan at all); 5 new findings (1 blocking, 1 major, 3 minor). **One blocking finding exists**, so freeze-and-execute is **not** warranted — but it is a one-paragraph edit to the *parent*, not to this plan, and the plan's own body is the cleanest it has been on this line.

The move did what the assessment asked, and it did it by subtraction rather than by another rule. Every sentence the last four rounds fought over — the complement, the subtraction, the nine-row refusal table, the narrowing, the absorption site — is gone from this slice rather than reworded, and each landed in slice 4 in its corrected form rather than in the form that produced the finding. The item count fell 46 → 43, phase 2 fell from seven items to six, and the Design lost two bullets.

What is left is small, and four of this round's five findings are about the residue of the material that left: one sentence that still argues with the table it no longer has, one bullet that still mandates the sink refactor the sibling's newly authorized spike is supposed to measure, one justification that now invites work the prune makes unnecessary, and one comment in a sibling slice that this slice is what falsifies. The blocker is the one place the move did not reach: slice 3's Design delegates "the algorithm" to a parent section that still instructs the executor to descend unmapped directories.

---

## Prior findings

**All 42 findings and all three questions are resolved.** U1–U37 were re-read against the moved text rather than carried forward from round 5's confirmation, because a move retires a finding differently from a fix: fifteen of them are *moot* — the sentence, rule or site they were about is not in this plan at all — and the distinction matters, because a moot finding's subject is now slice 4's to keep resolved and this line can no longer regress it.

### Rounds 1–4 (U1–U37, Q1–Q3)

**Moot — subject left with the descent or the complement (15; the last four since round 3):**

- **U1**, **U16**, **U17**, **U27**, **U33** — all five were about which refusal a *descent* absorbs at an unmapped node, and about the words "unlistable"/"cannot be listed"/"cannot be opened" used to say it. There is no descent here: plan line 17 states the positive rule ("no `descend`, no listing, no `inspect`, no read"), and the absorption rule, the site (`capture_walk.rs:706`) and the wording are slice 4's, where its ten-row table splits the two opens (its lines 46 and 47) that U40 found merged. `grep -Ei "unlistable|cannot be listed|listable|absorb"` above the cut returns nothing.
- **U31**, **U32** — the `NodeState::Other | Absent` arm (`capture_walk.rs:741-743`) and `inspect` (`:695`) are not reached at an unmapped node here for a stronger reason than round 4's narrowing: `observe` is never called at all, because the `Skip`/`Unmapped` `continue` at `:638-641` precedes the call at `:643`. The probes survive as item pins (plan line 36: mode-`000` directory, unix socket, fifo, removed-between-listing-and-disposition) and the included-position guard survives as line 37.
- **U13**, **U24**, **U30** — the matched-entry set, where the complement can be computed, and what it subtracts. No complement is taken in this slice; `grep -i "complement|unmatched|equal to"` above the cut returns only the `Does not implement` line (8) and the non-goals paragraph (92), both of which are exclusions rather than statements.
- **U34** — the `docs/boundary-summon-semantics.md` item's unmatched half. Correctly retired rather than relocated: with no admission-path unmatched warning at all, "a Summon reports no unmatched grant entry" is no longer a silence that needs recording, and slice 4's `giwri status` is not a Summon. Item 76 keeps the unmapped half only ("a Summon classifies nothing as unmapped, because `conjoin` collapses `Unmapped` to `Excluded`"), which is still true against slice 1's re-derived `conjoin`.
- **U18**, **U23**, **U26**, **U29** — already moot since round 3's move of the classifier; re-checked and still absent. `grep -n "classify_root|Classification|classify_project|collecting sink|reserved marking"` above the cut returns only line 8's exclusion.

**Resolved and still resolved (22, plus S4):**

- **U2** — phase 1's first block is still `giwri-engine`'s over a synthetic tree (lines 32–45), and the placement reason survives the subtraction: `sorted_names` (`capture_walk.rs:793-808`) and the disposition site (`:638`) are still the only places a listing and an ordering exist.
- **U3** — line 42 keeps "no `CaptureRecord` body is preserved and the registry admits nothing". Re-verified on the tree: `record_observation` (`capture.rs:921`) is still the only function that preserves the body (`:947`) and admits (`:949`), and `capture_at` still calls it after `preserve_root_at` returns (`:766-781`).
- **U4** — plan line 20 still narrows the claim to `execute.rs`'s pre-flight warning vector and still says this slice edits nothing else in that file. The `Command` variant and dispatch arm stayed with slice 4 (line 8).
- **U5** — `LocalConfigSearch::of_this_process` plus a by-hand constructor, on the shape `HelperSearch::of_this_process` (`installation.rs:446`) and `NixEnvironment::of_this_process` (`hermetic_store_tooling.rs:669`) still use.
- **U6** — codes in `error_code.rs`, construction in `capture_warning_report.rs` with its doc widened to both families (lines 20, 68).
- **U7** — line 71 keeps the `CaptureFailure`-taking helper `still_anchored` calls. The four test callers are re-verified and all four are still test-module callers: `instance_recovery.rs:1119` and `:1183`, `publish.rs:3518`, `publish_command.rs:479`; `capture` still delegates to `capture_at` (`capture.rs:578`), so the pair argument holds.
- **U8** — resolved by vacancy; the retraction is still in its own history entry.
- **U9** — line 69 gives `admit_graph_instance` the policy and the `&mut Vec<MachineWarning>`, and still says the outcome's warnings are unread on that path today.
- **U10** — line 79 says `Pending`.
- **U11** — effect in `boundary-summon-semantics.md` (76), location/search order/override in `packaging-and-host-integration.md` (77), cross-referenced each way.
- **U12** — four items carry `(guard)` (37, 38, 45, 52), each over a surface that exists on the tree the slice starts from: the included-position refusals, the two `continue` prunes (`:624`, `:638-641`), `PASSED_VARIABLES`, and `every_capture_failure_kind_maps_to_a_stable_exec_error_kind`. The heading sentence (27) still says what the marker means.
- **U14** — `preserve_root_at` is still the one widened entry, still `capture_at`'s (`capture.rs:766`), and `lib.rs:350-353` still re-exports only `preserve_anchored`, `preserve_root`, `preserve_subtree`, `preserve_subtree_at`, so neither root entry is published.
- **U15** — the decision stays in `capture_at`; `record_observation` keeps its error type and takes derived `HostWarning`s (lines 21, 60).
- **U19** — the hermetic guard is line 45, under the `giwri-engine` heading, where `PASSED_VARIABLES` is visible.
- **U20** — the host-warning-surface item (41) carries no marker.
- **U21**, **U22** — nothing here builds a boundary outside `capture_at`/`capture_within_at`, and nothing here resolves a project root.
- **U25** — line 40 pins the Summon's silence, now in its one surviving half, and line 21 keeps the empty-by-construction reason.
- **U28** — line 14 keeps the authoritative-parameter clause; line 44 keeps the two-row pin.
- **U35** — `local_config::resolve_unmapped_policy(project, local) -> (UnmappedPolicy, PolicyProvenance)` is named at lines 24, 66 and 67, and slice 4's consumer still calls it with both scopes. The naming reason still holds: `crates/giwri-cli/src/provenance.rs` still owns the bare word.
- **U36** — `observe`'s `#[expect(clippy::too_many_arguments)]` and its enumerating reason are still at `capture_walk.rs:675-683`, and line 57 still requires the reason restated over whatever list the factoring leaves. What the fix's *other* half now contradicts is U44.
- **U37** — the U8 entry still carries its retraction, and the sibling half is taken: slice 2's `Does not implement` line now reads "the machine-local configuration file (slice 3); `classify_root`, `giwri status` (slice 4)" (`2aec4be`), closing the last item round 5 reported to the owner rather than filed.
- **S4** (from slice 4's round 1) — line 66 gives the reader the value and the source; line 67 keeps both beside the effective one.
- **Q1**, **Q2**, **Q3** — answered, and their premises still hold.

### Round 5 (U38–U42) — transitions

- **U38** (blocking) — **resolved by the move, and the corrected rule landed intact where it belongs.** No complement is taken in this slice, so the four mutually contradicting pins are gone with the item that held them (plan line 8 and the non-goals paragraph name `capture_pattern_unmatched` only as an exclusion). The rule the finding recommended is stated once, in slice 4's line 20, in exactly the corrected form: "less every entry whose own position no visited node could have occupied", with the explicit contrast the finding turned on ("subtracting by disposition would delete the whole exclude half of the report and with it the ordinary stale-`giwri.toml` case"), all four worked pins, and both required clauses — `include = []` as decision 5's special case, and the equality recorded before the prune. The disproved premise ("the walk never visits a node the relation excludes") appears nowhere above either plan's cut; re-verified against the tree, `preserve_directory` lists (`:609`), name-checks (`:611`), builds the pattern (`:622`) and asks (`:638`) before it prunes (`:639-641`), so the premise is still false and is still not relied on.
- **U39** (minor) — **resolved by the move.** `grep -i hook` above the cut returns nothing; the sentence about the descent's sink hook left with the descent, and what replaces it is the positive leaf statement at line 17, which makes no claim about hooks.
- **U40** (minor) — **resolved by the move, and the successor is correct.** Slice 4's table keeps the two opens apart on separate rows: `host.descend` (`:706`) "inside the kind arm … **not reached**: the frame that holds it is never entered at an unmapped node. Unchanged at every mapped position, and guarded there" (its line 46), and "the listing-only descent's own open … **absorbed**" (its line 47). Both carry the clause the merged row lacked.
- **U41** (minor) — **resolved by the move.** Neither the claim nor the `openat` it was about survives here, and the word did not follow: `grep -i listable` returns nothing in either plan. Slice 4's descent bullet states only what the descent asks ("asks nothing about them but their names"), so the erroneous positive claim is not restated anywhere.
- **U42** (minor) — **resolved by the move, with the argument carried rather than dropped.** Slice 4's table row (its line 49) now names `TreeRecord::new` (`:661`), `TreeEntry::symlink` (`:702`) and both `TreeEntry::new` sites (`:713`, `:735`) together with the store writes, and carries the unreachability reason the finding asked to have written down — `check_name` has already run the identical rule, and `ChildDomain` cannot arise. Re-verified: `TreeEntry::check_name` and `TreeEntry::build` run the same `validate_name` (`giwri-domain/src/tree.rs`), so no later name refusal is reachable.

### Cross-slice checks

- **The move is complete in both directions, and nothing was dropped in transit.** Slice 4 gained the descent (its line 19), the refusal table rewritten over its own read-only traversal as ten rows and six variants (its lines 34–55), the unmatched warning under the corrected subtraction (its line 20), and a phase-0 spike (its lines 63–68) measuring how the classifying reader and the storing walk should be joined, with two Design paragraphs marked *(depends on the spike)*. The parent's Slices table rows 3 and 4 were rewritten to match, and the parent's Reporting bullet on unmatched entries now attributes the warning to `giwri status`. What the fold did not reach in the parent is U43.
- **Slice 2 is now clean of this line's attributions.** Both halves round 4 and round 5 reported to the owner are taken: the coordination note (`…-capture-allowlist-flip.md:152`) and the `Does not implement` line (`:8`).
- **Item count: 43**, down from 46, distributed 20 / 6 / 6 / 6 / 5 across the five phases, with four `(guard)` markers. The Round 5 history entry's "43 checklist items after the fold, down from 46" is exact.
- **Terminal newline restored**, as the Round 5 entry says (`tail -c 1` is `0a`).

---

## New findings

### U43 — the Design delegates "the algorithm" to a parent section that still instructs the executor to descend unmapped directories, in three places the fold did not reach — **blocking**

Plan line 12 opens the Design with:

> The parent plan carries the rationale and **the algorithm**. What this slice settles beyond it:

and `Consumes` (line 6) names "its 'Reporting' section and 'Classification algorithm'" as inputs to this slice. The fold amended the parent's decision 2 and its Reporting bullet on unmatched entries. It did not amend the parent's **Classification algorithm** section, which still reads, for the unmapped case:

> - anything else → *unmapped*; report it if no ancestor is already unmapped (shallowest-node rule); **descend**, listing names only, so grant entries beneath it are classified against what is there. (`…-capture-allowlist-and-unmapped-paths.md:120`)

and, one paragraph later:

> The walk lists every directory that is not engine-reserved or excluded, so its cost is bounded by the number of directories the author has not excluded, not by the grant alone — an unmapped `node_modules/` is listed (one warning, many `readdir`s) … (`:122`)

and, in the edge-case matrix:

> **A grant entry matching nothing on the host.** Warning (`capture_pattern_unmatched`) and a `giwri status` line … **Because the walk descends unmapped directories (decision 2)**, an `exclude = ["target/cache/"]` under an unmapped `target/` is matched when it exists and truthfully reported unmatched when it does not; pinned by a test with both shapes … (`:132`)

All three are unqualified statements about "the walk", written when there was one. There are now two, and this slice's is the one that descends nothing: its Scope, its line 17, its line 59 and its non-goals paragraph all say so. An executor who follows line 12 to the algorithm gets the opposite instruction, together with a test the matrix says to pin ("one `capture_unmapped` for `target/` in each; `capture_pattern_unmatched` only when `target/cache/` is absent") that this slice's own non-goals forbid. The matrix bullet also still says the unmatched warning is reported by admission alongside a `giwri status` line, which the fold corrected at `:20` and not here.

This is the between-rounds step-4 check applied to the sibling and to slice 2 but not to the *parent's body* — the fold edited two of the parent's five statements about the descent and left three.

**Recommendation: fix**, in the parent, not here. Three options were available and only one fits. **(a) Qualify each of the three parent sentences** with which walk it describes, exactly as decision 2's opening paragraph was qualified — the algorithm's unmapped line becomes "report it … ; the admission walk stops here, and `giwri status`'s traversal descends, listing names only", `:122`'s cost paragraph becomes a statement about the status traversal, and the matrix bullet's "Because the walk descends" becomes "Because `giwri status`'s traversal descends", with its pinned test attributed to slice 4. Taken: it keeps one home for the algorithm, which is what both slices consume, and it is the same edit the fold already made once. **(b) Move the algorithm's descent clauses into slice 4 and leave the parent silent** — rejected: the parent is the document both slices are written against, and a silence there is re-derived twice. **(c) Drop `Consumes`' reference to "Classification algorithm" and restate the per-node rules in this slice** — rejected: it is a second home for the relation slice 1 owns, and it is what the three-rounds-running "one home for one fact" reasoning on this line has been removing.

Blocking because the plan's own Design names a consumed section as authoritative for the algorithm, and that section currently tells the executor to do the one thing this slice's non-goals paragraph says to raise as a finding rather than absorb.

### U44 — the Design mandates the store-into-sink refactor as "the way", in the same bullet that calls the carrier slice 4's question, and slice 4 has since been given a spike to measure it — **major**

Plan line 19:

> **the storing path carries the accumulator, and `preserve_root_at` hands it back**. **Moving the store into the sink and making the accumulator a member of it is the way to carry it** without growing an argument list … Whether the carrier is a sink *trait* **by the time this slice lands**, and which of `populated`, the per-node and per-directory results and the reports at the walk's prune sites belong inside it, is **slice 4's question**.

Three things are wrong with this after the move, and they compound.

**Slice 3 lands first**, so nothing can be "slice 4's question by the time this slice lands": slice 4's `Consumes` requires slice 3 Complete, and slice 3's `Unblocks` names slice 4. Whatever carrier slice 3 writes is the one slice 4 inherits.

**The fold gave that question to a spike**, in the sibling, authorized as bounded measurement: slice 4's phase 0 asks "how much of `preserve_directory`/`observe` is genuinely common once the store leaves the core" and its Design paragraph "**The sink owns the store**, which is what removes `P` from the core's signature" is explicitly marked *(depends on the spike)*. If slice 3 has already moved the store into a sink, the spike measures a decision already taken, and the two paragraphs it is supposed to rewrite are written against a seam that exists.

**And this slice has no second reader to justify a sink at all.** The sink was introduced in round 4's U36 fold as a way to avoid a ninth parameter on `observe`, at a time when this slice still carried a second, store-free traversal. It does not any more. A trait with one implementor, introduced by the slice that cannot exercise the abstraction, is the exact shape round 3's decision retired ("a surface with no reader in the slice that defines it is a surface nobody can assert"). Line 57 already knows this — it says "whichever carrier the factoring uses" — so the checklist and the Design disagree about whether the carrier is decided.

**Recommendation: fix**, by deleting the mandate and keeping the constraint. Options: **(a)** state the requirement as what it actually is — the storing path carries the accumulator, `preserve_root_at` hands it back, and *how* it is carried (a ninth parameter with the `#[expect]` reason restated, or a carrier struct) is the executor's, since either satisfies line 57 and neither is observable from outside the crate — with the sentence about the sink deleted and the seam left for slice 4's spike to measure against an unmoved core. **(b)** Keep the sink here and delete slice 4's spike as answered: defensible, and rejected — the spike is the sibling's authorized work, it asks a question ("should the classifying reader share the storing walk's frames at all") that is genuinely broader than the carrier, and taking it away from the slice that has the second reader repeats the mistake the classifier move corrected. **(c)** Keep both sentences and let the executor reconcile them: rejected by the process rule that a fold decides rather than delegates.

### U45 — "which `Unmapped` nodes are shallowest" survives as the accumulator's justification, but with no descent the prune makes every recorded node shallowest, and selecting for it is uncoverable work — **minor**

Plan line 16 opens:

> The admission Capture needs one observation of the host listing that no per-node question can answer: **which `Unmapped` nodes are shallowest**. `giwri-grammar` answers one question … and has no listing and no ordering, so nothing there can decide "shallowest".

and line 57 requires "a crate-private accumulator holding **the shallowest** unmapped nodes".

Both sentences were written when the walk descended unmapped directories and could therefore meet a second, deeper `Unmapped` node that had to be suppressed. It cannot now. The walk `continue`s at `:638-641` without descending, so nothing beneath an unmapped node is ever listed; and under slice 1's relation an `Unmapped` node's ancestors are `Traverse` or `Included` and never `Unmapped` (a proper ancestor of an include is `Traverse`, and a child of an `Included` node is `Included` or `Excluded`). **Every `Unmapped` node the admission walk meets is shallowest by construction, and none is ever met twice.** The accumulator records; it does not select.

The harm is concrete under this slice's own validation step: an executor who reads "holding the shallowest" as an instruction writes an ancestor-prefix test before pushing, whose false branch no fixture can reach, and `scripts/check.sh`'s 100%-line/function gate then fails on the dead arm — the same mechanism U29 used to argue the reserved accessor out of this slice.

**Recommendation: fix** — one clause where the justification is stated: the accumulator exists because a per-node relation has nowhere to put a list, and every node it records is shallowest because the walk never descends one, so no ancestor comparison is performed. Line 57's "holding the shallowest unmapped nodes" then reads as the property it is rather than as a computation. The alternative — leaving it, on the ground that a careful executor derives the same thing from line 17 — is rejected because line 16 is the paragraph that says what the accumulator is *for*, and it is the one an executor reads before writing it.

### U46 — slice 1 plants a comment at the skip site saying nothing reports the `Unmapped`/`Excluded` distinction yet, and this is the slice that falsifies it, with no item retiring it — **minor**

Slice 1's phase-2 item (`…-capture-boundary-relation.md:82`):

> `capture_walk.rs`: retire `Participation` … every `== Participation::Skip` site revisited; **`Unmapped` is handled as `Excluded` by the descent, with a comment saying it is because nothing reports the distinction yet**

That comment is true from slice 1 until this slice lands, and false the moment the accumulator records an `Unmapped` node — which happens at exactly that site, `capture_walk.rs:638-641`, since the recording has to precede the `continue`. This slice's phase 2 changes that site (line 57 threads the accumulator, line 59 keeps the leaf behaviour) and no item mentions the comment. A deliberately planted "not yet" marker that outlives its condition is worse than no comment: it tells the next reader the distinction is unreported at precisely the site that reports it.

The same site is slice 4's skip-site report hook (its line 16), so it is a site three slices touch in sequence.

**Recommendation: fix** — extend line 57 or line 59 with "replacing the comment slice 1 left at the skip site, which said the distinction was unreported". Options: leave it to slice 4 (rejected — slice 4 is not what falsifies it, and by then it has been false for a whole slice); ask slice 1 not to write it (rejected — it is correct and useful for the slice that does handle the two alike, and it is slice 1's line to write); name it here (taken, and it is one clause on an item that already edits the site).

### U47 — two clauses above the cut argue with artifacts that exist only in the review history — **minor**

Step 10 strips `## Review history` and reads what remains. Two clauses in line 17 do not survive that read intact:

> That is **not a narrowing of a wider descent**; it is today's behaviour kept …
> … and **no site-by-site table is needed** to say which ones might: nothing new is reachable, so there is nothing to rule.

Neither a "wider descent" nor a "site-by-site table" exists anywhere above the cut in this plan. Both are answers to rounds 4 and 5 — the narrowing decision and the nine-row table — and a stripped reader meets a denial of something the document never proposed. The layout rule names exactly this class: "a 'superseded' narrative" outside the history section.

This is the mildest of the five and the plan is otherwise clean: `grep -E "U[0-9]+|[Rr]ound [0-9]|review-round"` above the cut returns nothing, and the three hits round 5 recorded as not-residue are unchanged.

**Recommendation: fix** — state the property without the denial: "the admission walk stops at an unmapped node exactly as it stops at an excluded one … No refusal site becomes newly reachable, because every expression on the walk that can raise a `CaptureError` runs only where it runs today." The reason the arrangement was chosen over a descent belongs in the Round 5 history entry, which already carries it with its four options. The alternative — keeping the denials because they pre-empt a reader who wonders why admission does not descend — is rejected: that reader is answered by line 17's last sentence, which already says the listing belongs to `giwri status`.

---

## Questions

None. Every concern this round is grounded in a citation from the snapshot, from a sibling plan's own stated text, or from the tree.

---

## What was verified and held

All on `2aec4be`, which is `main` at `d926f3d` plus plan documents.

- **"An unmapped directory is a leaf" is exactly today's behaviour, and the slice adds one thing to the path.** Re-derived at the site: `preserve_directory` lists (`capture_walk.rs:609`), name-checks (`:611`), builds the pattern with the engine-reserved `continue` (`:622-631`), applies `refuses_nested` (`:635-637`), asks the boundary (`:638`) and `continue`s on `Skip` (`:639-641`), calling `observe` only at `:643`. After slice 1 that answer is `NodeDisposition` and `Unmapped` is handled as `Excluded` there. The only change this slice makes to the path is recording the node in the accumulator before the `continue` — no new call, no new refusal, no new read. Line 17's claim that no refusal site becomes newly reachable is therefore exact, and the absence of a refusal-site table is correct rather than an omission: the nine sites round 4 enumerated all sit either before the prune (where they already run at every position) or inside `observe`, which is not entered.
- **The accumulator's shape and its route to `capture_at` are coherent, and the one-member claim holds.** `preserve_root_at` is `capture_at`'s entry (`capture.rs:766`) and `preserve_subtree_at` is `capture_within_at`'s (`:892`); `record_observation` (`:921`) is the only constructor of `CaptureOutcome` and the only place `host_warnings()` could be populated, and its channel from the walk today is `tree.digest()` (`:776`). So the accumulator has to come back through `preserve_root_at`, and `capture_at` is the first frame that can both read it and refuse before `record_observation` preserves the body (`:947`) and admits (`:949`). The six entries are `preserve_root` (`:368`), `preserve_anchored` (`:391`), `preserve_anchored_at` (`:416`), `preserve_root_at` (`:434`), `preserve_subtree` (`:485`), `preserve_subtree_at` (`:511`); `lib.rs:350-353` publishes four of them and neither root-`_at` entry, so the widened signature and the accumulator stay crate-internal exactly as line 18 claims.
- **The policy decision's placement is unchanged and still coherent.** `capture_at` holds `config: &ProjectConfig` and builds the boundary from `config.capture` at `capture.rs:770`; the resolved `UnmappedPolicy` parameter is stated as authoritative and the key as the project scope's input to the CLI's OR (line 14), pinned by the two-row test at line 44. `capture` delegates to `capture_at` (`:578`), so the pair takes one policy in one place, and all four `capture` callers are still test-module callers.
- **`capture_within_at` passing an empty list is still the honest value.** Slice 1's re-derived `conjoin` collapses `Unmapped` to `Excluded` on either side, so a `RefinedBoundary` structurally cannot answer `Unmapped` and the accumulator a Summon's walk fills is empty by construction. Constructing the empty list at the call site rather than deriving it says so where a reader meets it, and the type split (`capture_within*` keeps `CaptureFailure`, which has no refusal variant) keeps the refusal off that path by construction. Line 40 pins both halves.
- **The local-config reader and the hermetic guard are unchanged and still placeable.** `PASSED_VARIABLES` is a private `const` in `hermetic_store_tooling.rs` (`:646`) and `NixEnvironment` is `pub(crate)`, so the allowlist assertion is expressible only from `giwri-engine`'s own tests — which is where line 45 puts it. `LocalConfigSearch::of_this_process` plus a by-hand constructor is the shape `HelperSearch::of_this_process` (`installation.rs:446`) and `NixEnvironment::of_this_process` (`:669`) use, and it is the only testable one while `std::env::set_var` is `unsafe`. Line 48 requires "no test mutating the process environment", which is the assertion that makes the shape load-bearing rather than decorative.
- **Every remaining test item is placeable in the crate that observes what it asserts.** Phase 1's `giwri-engine` block (32–45) asserts over a host tree, `CaptureOutcome::host_warnings()`, `AdmissionCaptureFailure`, the registry, and `PASSED_VARIABLES` — all in-crate. Phase 1's `giwri-cli` block (48–53) asserts the local-config reader, the `--json` payload, the OR and its message, the stable codes and the `awaken` exit — all CLI. No item references the descent, the unmatched warning, the refusal table or a classifier; `grep` above the cut confirms it.
- **The four `(guard)` items are green on the tree this slice starts from.** 37 (included-position `Unreadable` and `Unrepresentable`, and the root's illegal names) — unchanged code at `:706`, `:741-743`, `:611`; 38 (excluded, engine-reserved and unmapped directories never listed) — the three `continue`s at `:624`, `:635-637`, `:639-641`, with `Unmapped` already handled as `Excluded` after slice 1; 45 (`PASSED_VARIABLES`); 52 (`every_capture_failure_kind_maps_to_a_stable_exec_error_kind`, which the widening must not disturb).
- **Docs items are correctly divided and correctly narrowed.** Item 76 keeps the `boundary-summon-semantics.md` sentence about what the Summon path is silent on and it is now the unmapped half alone, which is right: with no admission-path unmatched warning at all there is no silence about it to record, and slice 4's `giwri status` is not a Summon (its own `boundary-summon-semantics.md` item, its line 114, describes the command and cross-references this slice's unmapped reporting). The same item still carries "the admission walk never opens an unmapped subtree, so what lies beneath one is reported by `giwri status` and not at admission", which is the sentence that makes the two documents' division readable from the document rather than from the plans.
- **Parent consistency, the half that was taken.** Decision 2's opening paragraph now reads "descended by the `giwri status` traversal … the admission walk treats an unmapped directory as a leaf and descends nothing beneath it"; the Reporting section's unmatched bullet now attributes `capture_pattern_unmatched` to `giwri status` while keeping the typo'd-include argument as an admission-visible signal; the Slices table's row 3 drops the descent and `capture_pattern_unmatched` and states the leaf rule, and row 4 gains the descent, the closed table and the unmatched warning. What it did not reach is U43.
- **Layout (step 10), otherwise.** `## Review history` is last; `grep` above the cut for a finding id, a round number, a probe label or a record path returns nothing. The hits my scan produced are the `Does not implement` exclusion line, `Consumes`' reference to the parent's sections, and line 19's forward reference to slice 4's question — the last of which is U44 for a different reason. The non-goals paragraph's instruction to raise rather than absorb survives the strip.
- **The Round 5 history entry is accurate and records the move as the process asks.** 5 findings in the stated 1/0/4 mix, no questions, all 37 prior findings and all three questions resolved, no reviewer premise failed for the fifth round running, 43 items down from 46, and the recommendation recorded. The entry opens with the decision, the four options **(a)**–**(d)** with the reason each was rejected, the reason (c) fits, and the neighbour check it was applied against — slice 4's existing report member, the parent's decision 2, slice 2 untouched — before any transition. It also records what the move retires rather than relocates (the refusal-site table) and why, which is the part a later reader would otherwise look for in slice 4 and not find.
- **Item count and distribution: 43** (20 / 6 / 6 / 6 / 5), four guards, down from 46. Phase 2 lost one item with the descent; phase 1 lost two.

---

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 2 → 2 → 2 → 2 → 1 → **1**. Flat rather than falling, but the region moved again and the character changed completely: every prior blocker was a rule inside this plan that did not compose. This one is a stale paragraph in the *parent* that the fold edited two-fifths of. It is the first blocker on this line whose fix touches no sentence of the plan under review. |
| **New findings per round, all severities** | 13 → 9 → 7 → 8 → 5 → **5**, over a plan that went 39 → 47 → 45 → 46 → 46 → **43**. The mix is 2/3/8 → 2/3/4 → 2/3/2 → 2/1/5 → 1/0/4 → **1/1/3**. Flat in count, but the first round on this line where the plan *shrank* and the first where three of five findings are one-clause deletions rather than rules to state. |
| **Second-order share** | **5 of 5 — 100%**, for the second round running, and the composition is the informative part. Four of the five (U43, U44, U45, U47) are *residue of the move itself*: text the previous folds wrote for a slice that had a descent, left standing in a slice that does not. The fifth (U46) is a cross-slice comment the move made falsifiable. This is the expected signature of a large subtraction rather than of a fold that patched a rule badly — none of the five is a new rule, and none reopens a prior finding. The counter-reading the process warns about does apply to one of them: U44 is a fix from round 4 that the round-5 fold did not re-examine when the surface it was written for left. |
| **Checklist item count** | 46 → **43**, the first fall since round 2's cut, distributed 20/6/6/6/5. No split signal; this is execution size, and two of the five findings would remove text rather than add items. |
| **Premise failures** | **None in either direction.** Every claim I re-checked against the tree held, including all of round 5's citations after the crate split (`capture_walk.rs:239/368/391/416/434/485/511/598-605/609/611/622-641/643/661/663/675-683/695/699/706/713/728/735/741-743/779-791/793-808`, `capture.rs:561/578/727/766-781/892/921/947/949`, `lib.rs:201/346-353`, `hermetic_store_tooling.rs:646/669`, `installation.rs:446`, `instance_recovery.rs:1119/1183`, `publish.rs:3518`, `publish_command.rs:479`, `reserved_name_policy.rs:30-66`). Round 5's own reported premise failure — the subtraction's "the walk never visits a node the relation excludes" — is re-confirmed false at `:609-641` and is relied on nowhere in either plan. |
| **Findings per decision** | "The classification is a second, publicly reachable sink living here": 10 across three rounds, **0 for three rounds**. "The refusals descent makes reachable are enumerated site by site": 6 across four rounds, **0 for two rounds** — the table left with the descent. "The unmatched complement is taken against the grant": 4 across four rounds, **0 this round**, closed by the move. The only decision carrying a finding this round is U44's sink carrier, which is **1** and is a leftover rather than an accretion. **No decision on this line is currently accreting findings.** |
| **Unmeasured premises** | None *in this slice*. The one that existed — how a store-free reader and the storing walk should be joined — left with the material that needed it and is now slice 4's authorized phase-0 spike. U44 is the observation that this slice still pre-empts that spike's answer. |

**Recommendation: freeze and execute, after one fold.**

This is the first round on this line where the recommendation is not "question the decision". Nothing is accreting: all three decisions that consumed rounds 1–5 are closed, the item count fell for the first time since the round-2 cut, no premise has failed in six rounds, and the plan above the cut is now a short, self-consistent description of a walk that does one new thing — record the `Unmapped` nodes it already prunes at — plus a configuration reader and a refusal decided one frame up.

The blocker is real and must be fixed, but it is a three-sentence edit to the parent of the same kind the fold already made twice, and it changes nothing in this plan. U44 is the one finding that needs a decision rather than an edit, and the decision is small: whether slice 3 performs the sink refactor or leaves the seam for the sibling's spike. U45, U46 and U47 are one clause each, and two of them remove text.

A seventh round is warranted only if the fold's answer to U44 introduces a new rule. If it answers by deletion — the storing path carries the accumulator, the carrier is the executor's, the seam is the spike's — there is nothing left on this line that another reading round would find, and the cheaper reviewer from that point is execution.

# Plan: executable reference model for consumer-declared admission (spike)

**Date:** 2026-11-07
**Status:** Not Started
**Scope:** A throwaway, fact-level executable model of the control semantics in `agent-plans/2026-11-07-consumer-declared-admission.md` (revision 3, §§4–7). It runs the plan's specimen Rituals and explores every completion order, result assignment, and cancellation within small bounds. It checks the properties the plan claims, as code rather than prose. Its findings feed revision 4 of that plan. **Authorized by the owner on 2026-11-07.**
**Consumes:** the admission plan, revision 3, as its specification. The specimens are §2, the rules §4.4–§4.8 and §5.3–§5.4, the leaves §6, and the analysis §7.1–§7.2. The round-2 review findings are in its §16.
**Does not implement:** anything in the GIWRI workspace; TOML parsing; processes, the CAS, the sandbox, or durable records; the runtime Expansion/Gather design beyond the §4.9 control contract.

## 1. Why a spike

Two review rounds found 4/7/9 and 4/6/7 defects (Major/Moderate/Minor). They concentrated in two places:
- cross-loop history resolution;
- reachable-state reasoning: which outcome combinations can co-occur, and which facts are "decided at the anchor".

Both are computations that prose approximates badly. A model that runs the specimens turns each review finding into a test. It also turns the §7.1 static analysis into code that can be compared against exhaustive exploration.

## 2. Shape

- **Where.** Branch `spike/admission-reference-model`, created from `design/recurrence-input-dataflow`, in worktree `/home/sonic/Projects/Alex/giwri-admission-spike`. It is never merged.
- **What.** A standalone Rust crate, `spikes/admission-model/`.
  - It has its own `[workspace]` table, so it is outside the GIWRI workspace, its lints, and its coverage gate.
  - It has no dependencies beyond `std`. A small property-testing crate may be added only if it is clearly needed.
  - It uses its own target directory (`CARGO_TARGET_DIR=$HOME/.cache/giwri-spike-target`), so it never contends with the shared workspace target.
- **The model's inputs.** Rituals are built in Rust with a small builder. It covers:
  - Summons with inputs: optional, `.disposition`, and `evidence-from`;
  - `when` and `again` predicates, normalized to DNF;
  - Summon gate outcomes, and the result alphabet;
  - loop entries with `max_visits`, `state` (initial and previous), and back-edge inputs;
  - groups with fail-fast and `tolerate`;
  - expansion sites and Gathers with count outcomes, with the population size as a parameter;
  - the count vocabulary: `at-least`, `fewer-than`, `all`, `any`, `"empty"`, and `"stopped"`.
- **The model's semantics.** The facts are:
  - Activations with visit paths;
  - settled results: a disposition plus an outcome;
  - artifacts, as opaque identities `(producer, path, slot)`;
  - `AdmissionDecision`s, keyed as the plan's §5.5 keys them;
  - `LoopVisit`, keyed with its parent;
  - `Exhaustion`;
  - `GroupResult` and `GroupStop`;
  - cancellation records.

  A scheduler step:
  - admits everything admissible (§5.3);
  - resolves its inputs (§5.4) into a recorded resolved-input set;
  - records decision points, and `Exhaustion` on final visits;
  - records stops.

  Settlement is the nondeterministic event: which admitted Activation settles next, with which result.
- **Exploration.**
  - The search is depth-first over interleavings and result choices.
  - Budgets are small (`max_visits` from 1 to 3), and population sizes are small (0 to 4, and 100 for the threshold cases with symmetric reduction).
  - States are memoized on a canonical fact set.
  - A **result oracle** fixes each Activation's result by identity, so runs with the same oracle can be compared across orders.

## 3. Properties to check

Each is a test that runs the full exploration for each specimen and its variants.

1. **At-most-once admission.** No two `AdmissionDecision`s share a key with different bodies. No two admissions mint the same `LoopVisitKey`. No consumer is admitted twice in one scope under different anchors.
2. **Determinism of what is admitted.** For a fixed result oracle, every interleaving yields the same set of admission keys, the same alternatives, and the same cohort result bodies. The only permitted difference is the set of cancelled members, and their Wakings.
3. **Determinism of what is received.** For a fixed oracle, every resolved-input set is identical across interleavings, except for inputs that the static analysis flagged as timing-dependent (§4.8 and §7.3). That flagged set must be exactly the set that actually varies.
4. **No stale inputs.**
   - Every resolved input lies within its consumer's nearest common enclosing visit (§5.4).
   - A same-loop input is from the same visit, or from visit n−1 for a back-edge input.
   - Nothing reaches an earlier outer visit.
5. **Termination and quiescence.** Every run reaches a state where nothing is active, admissible, waiting, or held. The work done stays within the §4.4 ceiling.
6. **Leaf accounting.** Every final-unclaimed fact gets exactly one leaf class (§6). A stranded join sibling, and a resolved lead-in of a loop that never started, are `blocked`. Cancelled members are never leaves. The annotation adds no occurrence.
7. **Static analysis agrees with exploration.** The §7.1 abstract reachable-state checker is implemented separately from the explorer.
   - **Soundness:** whenever it accepts a specimen, exploration finds no double admission and no undecided optional input.
   - **Precision:** it accepts every specimen the plan claims is legal.
   - It refuses each mutation listed in §4.
8. **Cohort arithmetic.** For every feasible n, including 0, the evaluation of count outcomes matches the plan's exact rational rules. `at-least X` and `fewer-than X` are complementary. The `tolerate` boundaries hold at n = 100, 50, and 10.

## 4. Cases

**Specimens.** These must be accepted, and must satisfy every property:
- §2.1 repair;
- §2.2 review loop;
- §2.3 feature loop. Model the expansion with a population parameter, and with a static-group stand-in;
- §2.4 cohort examples;
- the lead-in chain and the two-branch lead-in;
- stateless retry;
- an iteration-spanning side branch.

**Review-finding mutations.** Each must be refused statically, or must exhibit the defect under the revision-2 rule and be fixed under the revision-3 rule:
- M1: retry-context inputs, under revision 2's "every input is an edge" skeleton;
- M2: stale `plan_check.notes` on `prep#2/plan#1`, under unscoped history walking;
- M3: a stranded `summarize` counted as success;
- M4: joint-space enumeration refusing the specimens;
- Mo1: the decision point taken as `fold` rather than `decide`, which wastes `fold` on the last visit;
- Mo2a: a group body that includes trigger lists, so bodies differ across orders;
- Mo3: a stateless retry with exact reuse that loops until exhaustion;
- `"completed"` passing a `contract_failed` member;
- `at-least`/`at-most` overlapping at n = 0.

**Guardrail mutations.** Each must be refused:
- `split` without `when`, which makes `again` non-exclusive;
- `review` anchored on `implement.work`, which breaks the exit rule;
- an `any` over parallel producers;
- a predicate naming a group member;
- a non-optional back-edge input;
- an optional input from a side branch that may still be running;
- parallel sibling loops;
- overlapping loops.

## 5. Implementation checklist

### Phase 1 — Tests first (red)

- [ ] 1.1 Scaffold the crate, the builder, and the fact types. Write the §3 property harness and the §4 case list as failing tests.
- [ ] 1.2 Write the cohort-arithmetic unit tests (property 8) and the DNF and frontier unit tests.

### Phase 2 — Model

- [ ] 2.1 Implement the dependency graph, the acyclic skeleton, the loop forest, and membership.
- [ ] 2.2 Implement admission: alternatives, frontiers, decision points, `Exhaustion`, continuation-only skipping, and admission by visit with path identity.
- [ ] 2.3 Implement history resolution, rules 1–6 of §5.4, with explicit absences.
- [ ] 2.4 Implement groups: fail-fast, `GroupStop`, cancellation, merge precedence, and order-free bodies. Implement Gathers with count outcomes.
- [ ] 2.5 Implement quiescence, the derived frontier classes, and leaf classification.

### Phase 3 — Exploration and analysis

- [ ] 3.1 Implement the explorer, memoization, and the result oracle. Make the specimen tests pass.
- [ ] 3.2 Implement the §7.1 abstract reachable-state checker independently of the explorer, then compare the two (property 7).
- [ ] 3.3 Implement the mutation cases.

### Phase 4 — Findings

- [ ] 4.1 Write `spikes/admission-model/FINDINGS.md`. For each plan rule the model exercised, say whether it held, how it was refined, or where it failed, with the failing case. Record the state-space sizes for the §7.1 limit, and any rule the plan leaves underdetermined.
- [ ] 4.2 Run `cargo fmt`, `cargo clippy -- -D warnings`, and `cargo test` in the spike crate. Commit on the spike branch.

## 6. Non-goals

- Production code, or changes to any GIWRI crate, document, or plan other than this one. The admission plan is revised from the findings separately.
- Durability, crash recovery, or the record encodings. Resume is modelled only as "facts are the state".
- Performance beyond finishing the exploration in reasonable time.

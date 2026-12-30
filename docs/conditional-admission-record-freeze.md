# 0.6 conditional admission — candidate record contract and conformance

**Status (2026-11-13):** Controlling **candidate implementation/record protocol** for the planned 0.6 semantic amendment, pending real-binary classifier, Registry crash/recovery, and `why` proof conformance. The behavioral rules here are the agreed tests-first target, while record ownership and exact canonical bytes remain **unfrozen**. This document does not assert that the staged codec is production authority.

> **Superseded in part (2026-11-27).** Where this record says 0.5.1-era records "remain readable" or "decode" — historical singleton outcomes, `skipped`/`upstream_not_activated` records, and the producer-routed record families — that is no longer true: the 0.5.1 surface and every legacy-read path were removed, and nothing reads 0.5.1 histories. The 0.6 protocol below is otherwise unchanged. See [persistence-schema-freeze-requirements.md](persistence-schema-freeze-requirements.md) §16A for the landed families.

**Related:** [outcomes and negative eligibility](conditional-outcomes-and-causal-eligibility.md),
[record freeze checklist](persistence-schema-freeze-requirements.md),
[0.6 implementation plan](../agent-plans/2026-11-07-consumer-declared-admission.md),
[consolidated reference-model PR #157](https://github.com/cordillera-labs/giwri/pull/157).

## 1. Authoritative classification

The semantic result of an Activation has **one engine-defined disposition**.
When (and only when) it resolves, a finite, canonical **set of authored
outcome labels** is authoritative; it may be empty. The same completed
result may satisfy multiple outcome predicates without multiple Activations.

A classifier's WakingResult remains the physical attempt observation;
`ActivationResolution` is the authoritative semantic output. When a
substitution resolves an Activation, it creates a current-run
`ActivationResolution` but no Waking. It carries the same verified
outcome-set classification as its compatible source.

**Candidate classification policy (to be confirmed by real-binary tests):**

- **Ordinary exit 0** with required common slots valid is a successful
  resolution. All matching declared exit/value selectors contribute
  labels; zero matches is a **successful empty set**. A no-match condition
  is not itself `contract_failed` merely because outcomes are set-valued.
- **Nonzero exit** with an explicit matching exit selector may resolve and
  supply every matching label, subject to required-slot validation. An
  unclaimed nonzero exit is `execution_failed`, without outcomes.
- **Value selector** classification requires exit 0 and completed common
  selector source slots; nonzero exit is `execution_failed`. A missing
  selector source or missing required slot is `contract_failed`, not
  `outcomes: []`.
- **Several matching labels:** all selected labels must be recorded;
  required slots are the union of common slots and requirements of all
  matching labels. If any is invalid/missing, the whole result is
  `contract_failed` without an authoritative set; never truncate labels
  to the subset with available slots.
- **Selector dependency:** the value fields read by classification must
  come from unconditionally required common slots. A selector cannot
  depend on an output required only if some selector happens to match.
- **Invalid authoring:** mixing exit/value selector families for one
  classifier, duplicate label names, or an invalid selector source is
  rejected at validation; no arrival/selector declaration order wins.

This is a deliberate change from the earlier singleton-gate rule that
required exactly one match and classified an unclaimed exit zero as
`execution_failed`. Historical 0.5.1/early 0.6 record decoding remains
unchanged and never retroactively reinterprets old bytes. *(Superseded
2026-11-27: 0.5.1 record decoding was removed; see the note at the top.)*

## 2. The minimum authoritative fact closure

A conditionally required input is scoped by the *consumer's complete parent
visit path*. Its selection proof must identify:

1. the pinned RitualRevision/elaborated consumer/input contract;
2. the classifier producer, named label predicate and exact scope visit;
3. the settled classifier `ActivationResolution` or compatible cohort
   result RecordId **in the selected continuation cut**;
4. the computed membership boolean, verified against the classifier's
   authoritative outcome set;
5. the **selected** current producer's exact resolution/slot value, or
   explicit **absent** when the label did not hold.

The source producer's mere absence is **not** a negative proof. A failed,
pending, absent or out-of-cut classifier cannot justify a negative
eligibility decision. An excluded producer creates no fake `Activation`,
`Waking`, `WakingResult`, `TerminalDisposition::skipped` or
`upstream_not_activated` in the new 0.6 protocol.

A consumer with no selected branches is still admissible **after** its
classifier(s) have resolved; the input set records the proven absences.
An explicitly historical optional input retains its existing bounded
causal-latest interpretation and must be distinguishable from a guarded
current-occurrence source in the normalized input contract.

## 3. Record ownership and proposed encoding

New canonical record bodies should be independently schema-versioned;
do not bump the global content identity schema just to add fields.
`RitualRevision` pins the authored selector/source contract.

**`ActivationResolution` successor schema.** A resolved record must carry
the canonical sorted/deduplicated string array `outcomes` (including
`[]`) and the source classification witness:

- for physical execution, the recorded WakingResult and an exit/value
  selection witness bound to the exact selector contract of the pinned
  definition;
- for substitution, the exact compatible source resolution and
  source proof chain, verified in the selected lineage.

A non-resolved record never carries `outcomes: []`; that would falsely
assert successful empty classification. The current staged schema-3
singleton selection should be adapted, not overwritten. The unwired
ReuseKey layout-4 gate-selector draft was removed (decision log,
2026-11-26); exact reuse on the 0.6 surface stays refused until its key is
designed against the outcome-set contract. Original versioned record bodies remain readable with
their original meaning. *(Superseded 2026-11-27 for 0.5.1-era bodies, which
are no longer read.)*

**`ResolvedInputSet` successor schema.** Each input is either an
unconditional value binding, an ordinary historical optional binding,
or a *guarded current-occurrence* input. The last pins both the
classifier/label predicate identity and the evaluated proof, plus
either the selected immutable source slot or explicit absent. This
representation is canonical by authored input position (not
completion order), with each outcome label sorted as a set and source
refs in deterministic declared order. It must be possible to reconstruct
all process-visible values from this record without asking the scheduler
to reevaluate the graph.

**`AdmissionDecision` successor schema.** The admission binds its exact
scope continuation, parent-qualified visit path, consumer ID, one
normalized admission alternative, unordered canonical anchor facts,
the classifier-proofs (or a reference to the proved `ResolvedInputSet`)
and the input-set reference. No duplicate contradictory proof fields:
if the resolution record owns the proof, the admission references it
rather than independently asserting a second boolean.

The `Activation` and its admission are admitted together under the
existing transaction/fact-key rules. A same-key different-body
`AdmissionDecision` is a **divergent claim**, not an accidental
last-writer-wins override. The writer's continuation/owner remains
distinct from the scope-continuation key, and recovery only reads
records visible in the selected lineage cut.

**No additional universal negative-eligibility record family** is needed:
a completed classifier + pinned definition determines closed branches,
and each admitted consumer pins the exact proof it used. A standalone
`--why not admitted` view may derive non-selection from that closed
authoritative context, without inventing skipped work.

## 4. Atomicity and crash cuts

For an admission with conditional inputs:

1. Verify all referenced classifier and selected-source facts in the
   selected continuation cut and compute the complete immutable input
   set (including proof-backed absences).
2. Preserve any canonical input-set/proof content durably to CAS. CAS
   presence alone conveys **no authority**.
3. In one RecordRegistry atomic group, admit the
   `AdmissionDecision`, its `Activation`, and any accompanying
   `LoopVisit` fact, referencing the preserved `ResolvedInputSet`.
4. Only a successfully admitted complete group may lead to reuse
   planning or Waking authorization.
5. After a crash **before** group admission, stray CAS content is
   non-authoritative; recompute from authoritative facts when the
   relevant cut permits it. After admission, recover the *pinned*
   input set and proof rather than re-resolving from newly discovered
   results. Recovery checks each pinned proof against the selected cut
   without re-deciding it: the proof's `classification` is the
   classifier's own recorded `ActivationResolution`, the classifier was
   admitted in the reader's occurrence, and `selected` is the label's
   membership in that resolution's outcome set. A mismatch is an
   integrity failure of the branch.

Replaying the same observation in one scope must be idempotent; a
same-key different semantic body must be detected as conflict. A
new sibling continuation must neither see its sibling's classifier
result nor inherit a sibling's negative-eligibility proof by matching
producer names, visit ordinals or content digests.

The normal terminal WakingResult/ActivationResolution and exact-reuse
atomicity groups remain as specified by the existing persistence
contract. New outcome-set evidence must participate in these
existing groups, never create an out-of-band success side channel.

## 5. Cohorts and mixed dynamic populations

A cohort criterion counts **member occurrences**, not outcome labels.
A member with `{auth_changed, api_changed}` contributes **one** vote
to a count of members satisfying either label. `stop-on` also counts
that member once. The denominator is the complete frozen population,
including members that failed or were cancelled.

Internally, keep engine dispositions and authored outcomes typed and
distinct. The 0.6 count-selector syntax spells an engine disposition
`{ disposition = "execution_failed" }` and an authored label as a bare
name, and disposition spellings are reserved as outcome names, so no
string namespace collision is possible. Existing historical scalar
count expressions keep their versioned meaning.

The cohort's own result is set-valued (2026-11-26): `GroupResult`
records `outcomes`, the sorted, distinct names of every declared
outcome that holds, possibly empty, under a family schema bump to 2
with no `CANONICAL_RECORD_SCHEMA` change. An empty set is a resolved
result, not a contract failure: `group_outcome_unmatched` and
`gather_outcome_unmatched` are retired. The schema-2 Gather resolution
records `outcomes` the same way, and `<cohort>.disposition` delivers
`{ outcomes, n }`.

For mixed conditional static and mapped branches:

- the classifier first freezes each branch's eligibility in the exact
  current occurrence;
- if a mapped branch is excluded, no Expansion site/mapped member/Gather
  is required and the consumer pins absent with its classifier basis;
- if selected, an authoritative finite collection and Expansion
  membership fact establish the exact population; Gather waits for
  the closed population, including **zero-cardinality**;
- the join admits only when every selected ordinary branch and every
  selected Gather projection is authoritatively resolved. No prior-visit
  Gather can substitute for a pending/failed current Gather;
- member identity remains keyed by site and mapped occurrence, not
  merely content equality or label count.

`GatherPopulation` schema 1 is retired (2026-12-28); schema 2 is the live
encoding, and [mapped expansion runtime semantics](mapped-expansion-runtime-semantics.md) the
runtime contract.

## 6. Required conformance evidence

The pure spike is **not** proof that production registry encoding or a real
Ritual binary obeys these rules. Before marking this record contract
frozen, require:

| Case | Required proof |
| --- | --- |
| Member co-labels | 0/1/multiple matching labels count one member, under threshold, stop and reduced settlement interleavings |
| Mixed join | 0/1/2 mapped members + independent ordinary branch, selected/excluded permutations, pending/failed selected member, recurrence boundary |
| Selector classification | overlapping/empty, missing common/selected slots, exit 0/unclaimed nonzero/claimed nonzero, incompatible reuse contract. The value half is proved on the real binary by `crates/giwri-cli/tests/consumer_value_outcome_execution.rs` (file verdicts, co-holding labels, the empty set, adapter refusal, missing slots, nonzero exit, exact reuse, settled resume) and against the reference model by `giwri-engine` `admission_conformance/consumer_value_outcome_reference.rs` |
| Negative eligibility | forged boolean, mismatched classifier visit, absent fact, changed classifier result, and substituted stale producer are refused. Recovery refuses a forged classification, a classifier outside the reader's occurrence and a membership boolean its outcome set contradicts (`giwri-engine` `instance_recovery::tests::a_recovered_guard_proof_states_its_classifiers_own_classification`) |
| Record atomicity | crash before/after CAS Preserve, before/after registry admission; no partial authoritative admission |
| Lineage isolation | two sibling resumes with different classifier results, same visit ordinal and even equal payload digest never borrow the other's proof |
| Exact substitution | current ActivationResolution pins the verified full label set and references a reusable source in its selected cut |
| Compatibility | historical singleton outcome and skipped records decode, while new pull admission never mints synthetic skipped records *(superseded 2026-11-27: no legacy decoding is kept; the remaining obligation is that pull admission never mints synthetic skipped records)* |
| Explanation | `giwri why` shows classifier fact, label membership, occurrence and selected/absent binding without inferring missing history |

The experimental [PR #157](https://github.com/cordillera-labs/giwri/pull/157) contains specimens for the first four cases; its current consolidated head additionally contains staged production code and **real-binary conformance tests intended to fail until wired**. None of these cases is established as **production-conformant** by the earlier green standalone spike. Actual Registry authority, crash cuts, continuation isolation, exact-reuse and `why` rendering must be verified against production records before claiming completion.

## 7. Freeze posture

The proposed control semantics are now specific enough to implement
tests-first without another free-form architecture pass. The staged `input.when` parser, `OutcomeSetExitClassification` and the since-removed schema-1 `AdmissionDecisionRecord` codec do **not** by themselves fix the public grammar or make those records authoritative. **Do not
freeze the persistence schema** until the above record serialization,
atomicity, lineage and real-binary conformance gates are green. Preserve
the already-frozen history/CAS/execution-effect contracts; this proposal
does not add general runtime graph mutation, universal deterministic
process replay, or arbitrary cross-lineage reconciliation.

## 8. Implementation status (2026-11-25)

The `wip/157-engine` runtime writes these records for real: `AdmissionDecision` schema 2, the positional `admission` member of `ResolvedInputSet` (guard proofs name the classifier's settling `ActivationResolution`), `ActivationResolution` schema 4 outcome sets, `Exhaustion` schema 2 decision points, `GroupResult` (schema 2 `outcomes` set since 2026-11-26), and a consumer-surface `GraphInstance`. Each admission is preserved to the CAS and admitted in one registry transaction (§4); a mid-transaction crash cut admits nothing and a retry admits all. Recovery enforces one decision per causal key and in-order visit minting. The exact encodings, and every choice this document left open, are in `agent-plans/2026-11-08-consumer-admission-decision-log.md` (2026-11-25 entry). Serial fail-fast groups cancel queued members (cancel claim and fate in one transaction). Still not production-conformant: concurrent fail-fast staging and stop/settlement claims (§4–§5), exact substitution (0.6 reuse is refused), sibling-lineage isolation evidence, and `why` beyond the graph-instance view. §7's freeze posture is unchanged.

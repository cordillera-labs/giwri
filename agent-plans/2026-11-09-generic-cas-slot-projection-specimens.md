# State-free recurrence specimens: generic CAS slot projection

**Date:** 2026-11-09
**Status:** Proposed architecture correction / executable-proof target, **not** an approved schema change.
**Base:** design/recurrence-input-dataflow at fe80ef38236d9e6a54fe09a656490bf199b43595.
**Scope:** Re-express the consumer-admission plan's §§2.2, 2.3 and 2.5 without special recurrence state. Keep the existing §5.4 bounded causal walk, pull admission, loop forest, scopes, cohort gates, exhaustion, and no-live-pipes rule. Preserve original specimens and tests on the base branch while the alternative is reviewed.

## Files

| Specimen | What it tests | Relation to original |
| --- | --- | --- |
| [Review loop](specimens/consumer-cas-projection-review.toml) | Initial/previous plan, continuation-only fold, final report/exhaustion | Rewrites admission plan §2.2 without state |
| [Feature loop](specimens/consumer-cas-projection-feature.toml) | Three nested/sequential loops; outer feedback, inner plan and work; scope restart | Rewrites admission plan §2.3 without state |
| [Coding agent](specimens/consumer-cas-causal-self-read.toml) | A code agent's optional previous work and review notes | Standalone form of §2.5; no projection needed |
| [Transcript](specimens/consumer-cas-transcript.toml) | Optional self-read with first-visit absence | Additional small reference case |
| [Early projection](specimens/consumer-cas-early-projection.toml) | A second consumer can read an existing CAS value while the projecting Summon's Waking remains in flight | Targeted counterexample to post-terminal-only projection |

**These are proposed TOML specimens**, not currently accepted by GIWRI's 0.6 parser: ordinary command slots do not yet support a 'from' adapter, and the production CLI still uses the landed 0.5.1 grammar. No code or reference-model pass is claimed by adding these files. The two larger specimens were derived from the corresponding real-binary fixtures, retaining their other declarations; existing fixtures remain unchanged.

**Reference-model implementation:** The isolated [`spike/generic-cas-slot-projection`](https://github.com/cordillera-labs/giwri/tree/spike/generic-cas-slot-projection) branch extends the existing std-only admission spike with `project` / `project_visits`, independently authoritative admission-time aliases, state-free review/feature/self-read specimens, and differential regression cases in [`tests/cas_projection.rs`](https://github.com/cordillera-labs/giwri/blob/spike/generic-cas-slot-projection/spikes/admission-model/tests/cas_projection.rs). See [spike findings §15](https://github.com/cordillera-labs/giwri/blob/spike/generic-cas-slot-projection/spikes/admission-model/FINDINGS.md). **Compilation and test execution remain unverified** because the execution environment did not provide Rust tooling. This is a fact-level model extension, not a CAS storage implementation.

## Architectural hypotheses under test

1. Every cross-Summon value is an **already-preserved, authoritative CAS value**. No live producer-to-consumer pipe and no ambient mutable workspace lookup. Stdout may be preserved into a CAS file/collection slot; a downstream Waking may receive CAS bytes on stdin or in its private view.
2. A generic slot contract contains a semantic kind and one **producer adapter**. Existing 'path' and 'stream' adapters produce new content; proposed 'from' aliases an existing immutable value, retaining its CAS digest and giving the alias its own authoritative provenance.
3. A 'from' projection is **admission-phase**, independent of whether the associated command ultimately succeeds. It becomes authoritative after source selection, contract validation, and durable projection/admission recording, not on command termination. This is required by a Summon reading its own projected slot, and by independent consumers reading while the command runs.
4. For recurrence, the provisional 'from = { first = ..., previous = ... }' is a *generic, occurrence-conditioned producer adapter*, not an engine-owned state namespace. 'first' is evaluated in the first visit of **this** loop within the current parent visit; 'previous' is evaluated against the **immediately preceding visit** within the same parent. Each must resolve to an authoritative value, or the projected slot is unsatisfied. This is deliberately distinct from an ordinary optional input's most-recent-causal-producer walk, which can skip an omitted intermediate occurrence.
5. Same-Activation self-binding to a declared admission-phase projection resolves the **local projected fact**, not the same-named slot in a previous visit. All other source reads still use the §5.4 bounded causal walk. A projection's own source graph must be statically acyclic **within an Activation**; prior-visit self-sources are allowed only through a known bounded-recurrence relationship.
6. Each projection retains a typed value contract (kind; JSON shape where applicable). Input materialization is a separate operation. A value's digest may be shared by many projected slots without duplicating CAS bytes or losing source/occurrence provenance.
7. A source projection cannot silently make a failed Waking's **result** successful. The projection needs independent authority (possibly in the admission record, but the durable record encoding is **not** decided here). A terminal command failure remains a failure. Consumers of the projection must depend on that projection fact, not on a successful command result.
8. Normal successful output slots continue to require terminal observation and authoritative resolution. Optional inputs record actual absence, not a missing locally cached CAS blob. Exact reuse keys cover the resolved input identities and their causal origins according to existing reuse rules.

## A. Review loop: separate input CAS identity from Waking output

The relevant change to §2.2 is:

~~~toml
[ritual.summon.review]
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
again = { producer = "decide", outcome = "revise" }

slots.plan = { kind = "tree", from = { first = "prepare.plan", previous = "fold.plan" } }
input = [
  { from = "review.plan", target = "/in/plan", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.notes = { path = "/out/notes.json", kind = "file" }
~~~

The rest of the review, summarize, check, decide, fold and report graph is unchanged, except that 'fold' and 'report' read 'review.plan' rather than 'review.state.plan'.

| Observation | Visit 1 | Visit 2 after 'revise' | Visit 2 after 'done' |
| --- | --- | --- | --- |
| Projection source | 'prepare.plan' | 'fold.plan' from visit 1 | no visit 2 |
| CAS content | exact prepare digest | exact fold digest | — |
| Admission of review | requires prepare resolution | requires 'again' and **fold** resolution | not admitted |
| 'fold' on final done/exhausted visit | — | not admitted when ending | — |
| 'report' on done/exhaustion | reads ending visit's 'review.plan' and 'decide.assessment' | reads ending visit's projection | — |

**Critical test:** 'decide#1:revise' settling cannot permit 'review#2' to run before 'fold#1.plan' is authoritative. The selection itself is a hard prerequisite. This preserves the original design's separation of the decision point ('decide') from the later continuation prerequisite ('fold'). A naïve "latest available from any source" alias would violate this and is **not** sufficient.

**Failure/exhaustion:** If 'check' fails, no 'decide' and no continuation; the same failure/blocked leaves remain. On final-visit 'decide:revise', the engine writes 'Exhaustion' and does not run 'fold'. The exiting 'report' reads the final visit's admitted 'review.plan' projection, not an imaginary next visit.

## B. Feature loop: three ordinary projections, not a state namespace

The complete §2.3 graph remains in the linked specimen, including the fail-fast test group, expansion, Gather, and outer review gate. Its three changes are:

~~~toml
# Outer feature loop: first brief vs latest prior feature review
slots.feedback = { kind = "json", shape = { type = "string", max_bytes = 4096 }, from = { first = "invocation.brief", previous = "review.feedback" } }

# Nested planning loop: parent visit's prep brief vs prior planning visit draft
slots.seed = { kind = "tree", from = { first = "prep.brief", previous = "plan.draft" } }

# Nested implementation loop: captured project vs prior implementation visit work
slots.seed = { kind = "tree", from = { first = "project.capture", previous = "implement.work" } }
~~~

These slots are respectively 'prep.feedback', 'plan.seed', and 'implement.seed'. Every previous 'state.*' consumer now reads its projected slot through the ordinary input binding contract.

| Instance | Projected source | Required consequence |
| --- | --- | --- |
| 'prep#1.feedback' | invocation brief | seeded outer entry |
| 'prep#2.feedback' | 'review#1.feedback' | available only after first feature round's revise feedback |
| 'prep#2/plan#1.seed' | 'prep#2.brief' | fresh **parent** round; not 'prep#1/plan#last.draft' |
| 'prep#2/plan#2.seed' | 'prep#2/plan#1.draft' | inner planning continuation |
| 'prep#2/implement#1.seed' | 'project.capture' | first inner attempt resets each outer round |
| 'prep#2/implement#2.seed' | 'prep#2/implement#1.work' | previous inner attempt, same outer parent |
| 'review' after implementation | latest causal 'implement.work' | ordinary §5.4 history resolution |

The 'first/previous' adapter uses the entry's visit identity and parent path, **not** the last globally completed work or a mutable state cell. If the previous source is absent, fail/strand the continuation rather than fall back to the seed. If a previous implementation attempt failed without a resolved 'work', the next attempt is not authorized by merely finding an older 'work'.

**Across outer rounds:** the linked specimen deliberately begins each feature's implementation from 'project.capture', exactly as §2.3 does. If a different workflow wishes to retain code across feature rounds, the generic alternative is an **outer** 'prep' projection:

~~~toml
# Variant, not added to the baseline feature specimen:
[ritual.summon.prep]
slots.work_seed = { kind = "tree", from = { first = "project.capture", previous = "implement.work" } }
# 'prep' delivers prep.work_seed; inner loops consume it through a declared input.
~~~

The 'previous' source then denotes the exiting inner 'implement' occurrence **of the previous prep visit**, by parent-qualified causal identity. This is a proof obligation for cross-nested-loop projections; it must not select a result from an unrelated feature round or a side branch.

## C. Coding-agent self-read: no projection and no conditional source syntax

The §2.5 coding agent reads:

~~~toml
[ritual.summon.code]
input = [
  { from = "attempt.context", target = "/in/context", access = "read" },
  { from = "code.work", target = "/in/last-work", access = "read", optional = true },
  { from = "review.notes", target = "/in/last-review.md", access = "read", optional = true },
  { from = "attempt.iteration.number", env = "ATTEMPT" },
]
slots.work = { path = "/out/work", kind = "tree" }
~~~

| Case | 'code.work' input | 'review.notes' input |
| --- | --- | --- |
| Attempt 1 | absent | absent |
| Attempt 2 after review 1 | work 1 | notes 1 |
| Attempt 3 when review 2 was bypassed by another 'again' arm | work 2 | notes 1 |
| New enclosing feature round, attempt 1 | absent | absent |

The third row remains a variant of the current specimen, not a new gate added in the standalone TOML. It protects **causally latest producer**, *not necessarily immediate previous visit*. If the most recent causal 'review' resolved without 'notes', the input is absent: never fall back to an older review's notes in that case.

This use case already works as an ordinary optional input in the proposed consumer-admission semantics. Introducing even a projected alias here would be unnecessary.

## D. Transcript: optional first-visit absence

The transcript specimen is the same mechanism in its smallest form:

~~~toml
input = [
  { from = "project.capture", target = "/in/project", access = "read" },
  { from = "review.transcript", target = "/in/previous.txt", access = "read", optional = true },
]
slots.transcript = { path = "/out/transcript.txt", kind = "file" }
~~~

The prior transcript is loaded from CAS and the new transcript is preserved to CAS as a separate immutable value. Visit 1 has an explicitly recorded **absent** input. The output slot is not a mutable append target or a direct pipe from the preceding command.

## E. Early availability: the actual genericity stress test

The early-projection specimen has an ordinary 'audit' Summon declaring 'slots.source_plan = { kind = "tree", from = "prepare.plan" }', and 'preview' reading 'audit.source_plan'.

At the moment 'audit' is admitted, the engine has the already-authoritative 'prepare.plan' CAS value. A separate 'preview' Waking may therefore start before 'audit' finishes. Whether 'audit' succeeds or fails cannot retroactively revoke that independently authoritative input. This **cannot** be implemented solely as a post-terminal 'ActivationResolution' output alias.

A generic admission-phase projected-slot fact, independently verifiable from its source, is one way to implement it. The exact record-family and atomic transaction design remains open. It must preserve crash/replay, scope, failure and CAS authority semantics; it must not create a successful command output from a failed Waking.

## F. What the execution graph already collapses

- The graph selects **which occurrence** an ordinary 'producer.slot' input reads, bounded by the reader's enclosing visit (§5.4). Self-reads and optional previous-visit inputs need no recurrence value namespace.
- The graph also determines when a projected 'first' or 'previous' source is **causally eligible**, and which exact fact would satisfy it, using loop visit/parent identity. A projected slot can forward the CAS digest with no new bytes.
- The graph does **not** by itself say that a missing 'fold.plan' on visit n−1 may be replaced with 'prepare.plan' or a 'fold.plan' from visit n−2. We must retain the first-vs-immediately-previous source **contract**, or prove a generic selector with equivalent admission guarantees.
- The graph does **not** automatically make an admission-phase projection authoritative when the owning command fails. That is a distinct generic source-fact ownership problem, not recurrence state.

The authored 'first/previous' selector may turn out to be reducible to a generic causal-maximal source selector **plus a required-immediate-predecessor rule**. That equivalence is **not** established here: an absent or late 'fold.plan' is the counterexample to an eager "choose latest currently available" algorithm. Do not erase the requirement while simplifying syntax.

## G. Falsification and conformance checks required before replacing state

1. **Local projection transaction:** resolving an entry's self-referenced projected slot does not wait on its own Waking or create a same-visit self-edge; failure leaves command disposition and projection provenance independent.
2. **Order independence:** decide/revise, fold resolution, next admission and crash/resume commute to the same history; delayed fold never causes a premature visit, and failure never falls back to an older value.
3. **Cross-scope provenance:** 'prep#2/plan#1' selects the current 'prep' fact, and a projected outer 'prep' seed can select the prior parent visit's exited nested work; unrelated branches cannot leak.
4. **Optional self-read:** first-visit absence, most-recent older producer, bypass, latest-producer-without-slot, nested reset, and real CAS hydration failure remain distinguishable.
5. **Early visibility:** 'preview' does not wait for 'audit' Waking's result; both see the same immutable digest, and a later failed audit cannot rewrite the projection.
6. **Reuse and authority:** projection recording is idempotent and included in causal evidence; projected bytes never need to be re-preserved; reuse, substitution and terminal disposition remain separate.
7. **Static graph:** generic projected-slot dependencies (including 'previous') participate in loop-forest and admission validation; their **local** aliases do not add fake self-cycles; unresolved requirements fail closed.
8. **Parser and quality gate:** parse the proposed syntax only after it is adopted; compare traces to the existing reference-model cases, then run the real-binary CLI tests, crash/recovery tests, and full repository quality gate.

## Conclusion / scope of the change

The five specimens give an explicit replacement for every 'state.*' use in the three targeted design examples, while leaving the rest of their control graph intact. **This is a concrete candidate, not a completed equivalence proof**. It demonstrates that recurrence-specific *storage* and a parallel value namespace are unnecessary in these cases, but reveals a real implementation obligation: a **generic, independently authoritative admission-phase slot projection**.

No persistence/schema-freeze decision, production syntax change, or proof of reference-model compatibility is claimed by this specimen rewrite.

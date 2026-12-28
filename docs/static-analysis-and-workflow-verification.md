# Static analysis and workflow verification for GIWRI

**Status:** roadmap/design note  
**Scope:** define the generic static-analysis surface that should follow the fault-injection milestone, identify prior art, and distinguish analyses inherited from ordinary graph/workflow verification from analyses enabled by GIWRI's stronger execution semantics.
**Current state (2026-11-27):** part of this surface now exists for the consumer-declared `giwri_schema = "0.6.0"` surface. Validation runs a reachable-state analysis of every loop, and answers the same questions about the root one node at a time (exclusivity, decided-at-the-anchor optional inputs, gate-anchored loops and exits, satisfiability, the work ceiling), and `giwri check` reports the advisory findings — unhandled outcomes, failures, and exhaustions, cohort coverage gaps, timing-dependent inputs — as diagnostics of the static topology document that `giwri graph --json` emits ([consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) §7). The milestone below is the broader analyzer that would build on it.

## Why this belongs in the roadmap

GIWRI already treats a Ritual as an explicit, versioned executable graph rather than as an implicit convention hidden inside arbitrary program control flow. That makes static analysis unusually cheap to integrate and unusually valuable to expose as a first-class engineering surface.

The immediate motivation is **Agentproof: Static Verification of Agent Workflow Graphs** (Xavier et al., arXiv:2603.20356, 2026). Agentproof demonstrates that useful agent-workflow properties can be checked before execution by extracting framework-specific workflow objects into a common graph, running ordinary structural checks, and evaluating a restricted temporal-policy language over the graph.

For GIWRI, the main lesson is not that another extractor is needed. GIWRI already owns the authored definition and the validated graph computed from it. The lesson is:

> **A structured workflow system should expose useful static analyses directly rather than stopping at syntactic graph validity.**

Static analysis should therefore become an explicit post-V1 milestone, placed immediately after the fault engine / initial EAGE publication milestone. It is complementary to EAGE rather than part of the empirical execution kernel:

- static analysis asks what is possible, impossible, unavoidable, bounded, or malformed in the declared computation;
- EAGE asks what actually happens under repeated execution and controlled intervention;
- retained traversal evidence can later test whether useful static proxies predict empirical behavior.

## Agentproof's generic analysis core

Agentproof contributes six structural checks over a typed directed workflow graph. All six are generic enough to inform GIWRI, although some map more naturally than others.

### 1. Exit reachability

Verify that declared exit/terminal nodes are reachable from the workflow entry.

GIWRI analogue: every declared terminal continuation that is intended to be reachable should have a path from the relevant entry/control origin.

### 2. Reverse reachability / no trapped reachable region

Starting from exits and traversing edges backward, identify nodes that are reachable from entry but from which no exit can be reached. Agentproof treats these as livelock regions.

GIWRI analogue: identify reachable control regions from which no legal terminal disposition, completion, or declared continuation can be reached.

This should be recurrence-aware. A strongly connected region is not automatically defective if GIWRI can prove that every recurrence edge is bounded and exhaustion itself has a terminal continuation.

### 3. Dead-end detection

Flag non-terminal nodes with no outgoing transition.

GIWRI analogue: a reachable control point or result disposition that has no valid downstream resolution when the authored semantics require continuation.

### 4. Router-shape validation

Agentproof verifies that router nodes only emit edges marked conditional.

GIWRI should generalize this as **control-shape validation** over GIWRI's own typed control constructs rather than import a semantic `router` role. Examples include validating that conditional admission conditions, mapped expansion sites, gathers, loop back-edge dependencies, and the consumers of Vigil outcomes have only legal dependency shapes.

### 5. Human-in-the-loop presence and coverage

Agentproof supports both a weak existence check and a stronger path property: for selected sensitive tools, no entry-to-tool path may avoid a human node.

GIWRI has a stronger generic basis for this because a **Vigil is a real control primitive**, not an inferred `human` node label. The useful primitive is therefore not merely "does this graph contain a Vigil?" but path and dominance analysis such as:

- can target T be reached without crossing any Vigil?;
- do all paths from source S to target T cross at least one Vigil?;
- which Vigils dominate T?;
- which target nodes become reachable if Vigil V is bypassed or removed?;
- is there any path from an unreviewed origin to an external-effect boundary without a Vigil decision?;
- for a set of targets, what is the minimal Vigil cut separating them from entry?

The targets need not carry domain-specific labels such as `dangerous` or `deployment`. A policy may select them generically by node identity, Runtime capability/effect authority, Publish boundary, or user-authored tags outside the execution kernel.

### 6. Tool-declaration checks

Agentproof flags tool nodes with missing tool metadata.

GIWRI should not invent a generic `tool` node kind. The corresponding class of checks is instead **contract completeness**: every executable Summon and boundary operation must have the declarations required by its semantics, including exact Runtime selection/resolution requirements, finite effective resource ceilings where required, declared inputs/outputs, and explicit external-effect authority.

### Witness generation

Agentproof produces a concrete path demonstrating a structural violation. GIWRI should treat witness generation as part of the user-facing contract for static analysis, not as optional diagnostics.

For every failed path property, return the smallest or otherwise useful witness path/counterexample that explains the failure in Ritual terms. `giwri validate` / `giwri analyze` / `--why` should be able to render the same witness in human-readable and machine-readable form.

## Temporal-policy analysis

Agentproof also defines a deliberately limited temporal-policy DSL compiled to deterministic finite automata and checks the graph × DFA product. Its evaluation exercises seven expression families: forbidden-event policies, implication/future-response policies, bounded response, response chains, until, conjunction, and disjunction.

GIWRI should investigate a similarly constrained policy layer rather than immediately embed full LTL into the authored Ritual language.

The policy layer should remain **semantically generic**. The engine may know predicates such as:

- node/control identity;
- edge/control kind;
- Vigil crossing/decision;
- Runtime/capability/effect-authority declaration;
- Capture/Publish boundary;
- recurrence edge and bound;
- expansion/gather relationship;
- terminal disposition;
- declared tags supplied by the workflow author.

It should not know domain predicates such as `deploy`, `financial`, `reviewer`, `PII`, or `destructive` unless those are ordinary author-defined labels consumed by a generic predicate mechanism.

Candidate policy forms include:

```text
forbid(target)
require_before(gate, target)
require_after(source, target)
require_between(source, target, gate)
require_eventually_after(source, target)
require_within_visits(source, target, n)
until(blocked, release)
all(policy...)
any(policy...)
```

These are research/design candidates, not frozen syntax.

## Prior art to investigate

Agentproof is best understood as a modern agent-framework application of much older verification ideas.

### General-purpose model checking

Classical model checkers such as **SPIN** and **NuSMV** already provide reachability, deadlock detection, temporal-logic verification, counterexample traces, and state-space exploration. Their usual cost is a separate formal model: users translate the implemented system into Promela, SMV, or another verifier-specific language.

Agentproof's practical contribution is largely to remove that modeling step for supported agent frameworks by extracting a graph automatically and restricting the verification target to properties visible in that abstraction.

GIWRI occupies an even cleaner position: the exact validated Ritual graph is already an authoritative executable input. For graph-level properties, there should be no manually maintained second model and no framework extractor whose fidelity becomes part of the trusted computing base.

### Workflow nets and business-process soundness

The workflow/BPM literature has a long tradition of verifying workflow structure, especially through Petri-net-derived **workflow nets (WF-nets)**.

Van der Aalst's original workflow-net soundness work and later surveys/classifications establish a useful conceptual baseline. Soundness-style properties include:

- completion remains reachable;
- no deadlock prevents proper completion;
- no unavoidable livelock traps execution;
- tasks are not permanently dead/uncoverable;
- completion does not leave unintended residual state/tokens behind.

The later **Soundness of workflow nets: classification, decidability, and analysis** literature is especially relevant because it distinguishes multiple notions of soundness and shows that richer workflow extensions can change decidability. GIWRI should not casually promise complete verification merely because its graph is explicit.

### Rich workflow languages and the cost of expressiveness

YAWL and related workflow-verification work are useful cautionary prior art. Features such as cancellation regions and OR-joins introduce non-local semantics; some combinations make even reachability undecidable in the general case, motivating conservative abstractions and incomplete-but-sound analyses.

This is directly relevant to GIWRI architecture. The design choice to reject arbitrary runtime topology mutation and dynamic dependency discovery, and to require bounded recurrence and declared expansion sites, is not only good for provenance: it preserves a substantially more analyzable computation model.

### Process-model temporal compliance

The BPM literature also uses temporal logic to express workflow-specific compliance properties beyond generic soundness: e.g. one activity must eventually follow another, one transition may not occur before a prerequisite, or a particular event must occur on all relevant cases.

That is the clearest antecedent for Agentproof's graph × automaton policy checking and for a future GIWRI generic path/temporal-policy surface.

## GIWRI-specific static-analysis opportunities

The main research/design opportunity is to exploit semantic information that an extractor over LangGraph/CrewAI/AutoGen-style objects may not have, or may only infer approximately.

### Exact definition identity

Every analysis can name the exact RitualRevision and normalized-definition identity it checked. A verification result cannot silently drift when the workflow source changes.

Potential consequence: verification results themselves can be immutable derived artifacts keyed by graph identity + analyzer version + policy version.

### No extraction gap

Agentproof must trust framework-specific extraction and classify heterogeneous objects into common node/edge kinds. GIWRI can analyze the same validated representation used by execution.

This makes a strong possible invariant:

> **No graph-level execution may occur from a structure different from the structure that was statically analyzed, unless the new exact graph revision is analyzed separately.**

Declared mapped expansion does not violate this principle because executable templates and connectivity remain authored; runtime data only establishes finite membership at declared sites.

### Bounded-recurrence proof obligations

GIWRI explicitly distinguishes retry from semantic recurrence and intends hard recurrence ceilings. Static analysis can therefore reason about cycles at a finer semantic level than generic SCC detection:

- every semantic recurrence edge has an explicit finite bound;
- every recurrence SCC has a statically identifiable exhaustion path;
- no retry policy plus recurrence policy can create an unbounded combined control loop;
- stop predicates and budget exhaustion have legal terminal/recovery continuations;
- recurrence nesting has a computable worst-case semantic-activation bound where all component bounds are finite.

This directly complements the `When Agents Do Not Stop` / IAL-Scan line of work but starts from declared semantics instead of reconstructing loop dependence from arbitrary agent code.

### Mapped expansion and gather soundness

Because GIWRI distinguishes declared expansion sites from runtime expansion instances and records authoritative membership, static analysis can verify the template-level obligations that make runtime gather soundness possible:

- mapped execution cannot create undeclared executable topology;
- every gather names a valid expansion/membership source;
- every declared member resolution has a defined contribution to gather completion;
- zero-cardinality membership has a defined completion path;
- nested expansion/gather structures do not create impossible dependency cycles;
- no gather depends on cardinality inferred only from observed outputs.

Some guarantees are necessarily two-stage: template properties can be checked statically, while membership-specific obligations are checked immediately after a concrete `ExpansionInstance` is recorded.

### Vigil dominance and authority reachability

GIWRI's generic Vigil primitive creates a particularly strong static-analysis surface.

Candidate built-in analyses:

- `reachable_without_vigil(target)`;
- `vigils_dominating(target)`;
- `all_paths_cross_vigil(source, target)`;
- `effect_boundary_reachable_without_vigil(effect_selector)`;
- `minimal_vigil_cut(source, targets)`;
- identify a concrete bypass witness when a path avoids required review.

Because a Vigil records one of its declared outcomes, which only declared consumers act on, and does not mutate Waking authority, the analysis can reason over a stable declared control boundary rather than an arbitrary callback convention.

### External-effect and capability reachability

GIWRI already separates immutable/private dataflow from external-effect authority. Static policy analysis can therefore select targets by generic authority rather than domain labels.

Examples:

- can any path reach a Waking with `network` authority before a specified Vigil?;
- can Publish become reachable from this source without a Vigil?;
- which graph regions can causally contribute to an external-effect boundary?;
- does every path to an effectful Summon pass through a node that produces the required immutable approval/evidence value?;
- are there effect-authority declarations that are unreachable/dead and therefore likely stale configuration?

The static checker does not claim that network access is inherently dangerous. It reports declared authority and verifies user-selected structural policies over it.

### Runtime/secret least-authority consistency

Because Runtime definitions, secret requirements, and capability declarations are explicit and exact, analysis can detect structural mismatches that would be hard to infer from a generic agent-framework graph:

- Summons that select a Runtime granting authority they never structurally need, as a lint rather than a correctness failure;
- paths where a secret-bearing Runtime can reach effect boundaries contrary to an author policy;
- impossible Runtime/capability combinations;
- policy assertions that particular workflow regions remain free of selected capabilities or secret requirements.

Care is required: static graph reachability is not evidence that a payload actually uses a capability. These are authority-envelope analyses, not behavioral claims.

### Join, fan-in, and immutable-dataflow analysis

GIWRI knows more than control adjacency: it knows declared immutable value bindings and producer/consumer relationships.

Candidate analyses include:

- dependency cycles versus legal control recurrence;
- impossible AND-join/fan-in due to mutually exclusive predecessor dispositions;
- conflicting immutable bindings that can be detected before any GraphInstance exists;
- values that can never be produced on any path reaching a consumer;
- outputs that can never be consumed;
- required inputs whose producers are gated behind mutually incompatible branches;
- dominance/post-dominance of value producers relative to consumers;
- redundant ordering edges already implied by immutable data dependence.

These analyses should distinguish definite errors from conservative warnings when control predicates depend on runtime values.

### Resource-bound analysis

Once `EffectiveResourceCeilings` and machine-admission semantics are stable, static analysis can check:

- every potentially executable Waking has finite required ceilings;
- nested recurrence/expansion has a finite semantic work bound where derivable;
- obviously impossible resource declarations;
- worst-case fan-out × recurrence counts at the semantic level, while keeping execution concurrency separate from graph cardinality;
- resource-policy violations selected by user-authored constraints.

Static worst-case bounds must remain distinct from empirical cost estimates derived by EAGE.

### Reuse and provenance analyzability

Because exact-reuse semantics are explicit, a checker may be able to flag:

- structurally impossible reuse expectations;
- nodes whose declared semantic envelope includes volatile/effectful inputs that make exact reuse impossible or misleading;
- provenance gaps that would make an authored result impossible to explain later;
- graph revisions whose changes invalidate previously established static properties.

This should be developed cautiously; reuse is partly a property of concrete immutable inputs and execution contracts, not topology alone.

## Static analysis versus runtime verification

Not every useful property is statically decidable, especially as GIWRI gains richer control constructs. The analysis surface should explicitly classify results:

- **proved for the declared graph/model**;
- **disproved with witness/counterexample**;
- **conditionally proved under listed assumptions**;
- **unknown / analysis incomplete**;
- **requires concrete expansion membership**;
- **runtime-only / empirical property**.

Avoid converting conservative inability to prove a property into a false defect claim.

A future runtime verifier may consume the same temporal policy representation over retained traversal/control events. That would mirror Agentproof's static + runtime duality while gaining GIWRI's exact causal history.

## Relationship to EAGE

Static analysis should not be folded into EAGE as though formal verification and empirical graph engineering were the same method.

The useful relationship is:

```text
validated Ritual
        |
        +--> static analysis / model checking
        |       what paths and properties are possible?
        |       what is impossible/unavoidable/bounded?
        |
        +--> repeated execution / retained traversal evidence
                what actually happens under this workload?
                how often, at what cost, with what outcomes?
                        |
                        +--> EAGE controlled interventions
                                which structural changes cause measured effects?
```

This creates several future EAGE questions without weakening the distinction:

- do static complexity/risk proxies predict empirical failure or cost?;
- does removing a statically redundant edge change realized behavior?;
- are nodes identified as structural bottlenecks actually load-bearing experimentally?;
- do Vigil-dominance policies impose measurable cost or improve terminal reliability?;
- do recurrence-bound changes trade quality for cost as predicted?;
- which static warnings are useful enough to retain as engineering guidance?

Static proxies themselves become hypotheses that EAGE can validate.

## Proposed roadmap milestone

Insert immediately after the fault-engine / initial EAGE publication milestone:

### Milestone 8: static Ritual analysis and workflow verification

Minimum milestone scope:

- implement a versioned analyzer over the exact validated Ritual and its static topology document, with no framework extraction layer;
- implement reachability, reverse reachability, dead-end, SCC/cycle, dominance/post-dominance, and witness-path infrastructure;
- implement GIWRI-aware control-shape checks for conditional admission, recurrence, mapped expansion/gather, and terminal dispositions;
- implement bounded-recurrence checks that distinguish retry from semantic recurrence and verify finite recurrence/exhaustion structure where statically decidable;
- implement mapped expansion/gather template checks, with a second membership-aware validation hook for concrete recorded expansion instances;
- implement Vigil path/dominance analysis, including whether a selected target/effect boundary is reachable without crossing a Vigil;
- implement generic authority/effect reachability selectors over Runtime capabilities, external-effect authority, Capture/Publish boundaries, and exact node identities;
- implement contract-completeness checks instead of Agentproof-style tool declarations;
- generate machine-readable and human-readable witness paths/counterexamples for every failed path property;
- define a small generic path/temporal-policy representation and prototype graph × automaton verification for the highest-value safety forms before considering full LTL;
- version analyzer and policy definitions so derived verification results name the exact graph revision and can be recomputed;
- add conformance fixtures for bypassed Vigils, trapped recurrence regions, impossible termination, malformed gather/expansion structures, effect-authority bypass paths, and conservative/unknown analysis outcomes;
- document which analyses are complete, conservative, membership-dependent, or deliberately unsupported.

Stretch/research scope:

- export selected exact Ritual semantics to SPIN, NuSMV, TLA+, or another external model checker and compare results against native analyses;
- investigate workflow-net/Petri-net translations for the subset of GIWRI control semantics where the mapping is semantics-preserving;
- add policy runtime monitoring over retained GIWRI traversal/control events using the same policy representation;
- compare static proxies against Milestone-6/7 empirical evidence as an EAGE study;
- identify decidability boundaries before adding future graph-control features that could silently destroy useful analysis guarantees.

The milestone is **post-publication-target** by default. Agentproof and the classical prior art show that it is valuable engineering infrastructure, but the first EAGE paper should not be delayed merely to provide a full formal-verification suite.

## References / prior-art seed set

Initial references to retain and audit more deeply:

- Melwin Xavier, Vaisakh M A, Melveena Jolly, Midhun Xavier. **Agentproof: Static Verification of Agent Workflow Graphs.** arXiv:2603.20356, 2026.
- Gerard J. Holzmann. **The Model Checker SPIN.** IEEE Transactions on Software Engineering, 1997; and later SPIN/Promela references as appropriate.
- Alessandro Cimatti, Edmund Clarke, Fausto Giunchiglia, Marco Roveri. **NuSMV / NuSMV 2** model-checker papers, 1999–2002 versions to be canonicalized in the reference ledger.
- Wil M. P. van der Aalst. **Verification of Workflow Nets.** Application and Theory of Petri Nets, 1997.
- W. M. P. van der Aalst et al. **Soundness of Workflow Nets: Classification, Decidability, and Analysis.** Formal Aspects of Computing 23, 333–363, 2011. DOI: 10.1007/s00165-010-0161-4.
- W. M. P. van der Aalst, A. H. M. ter Hofstede. **YAWL: Yet Another Workflow Language.** Information Systems 30(4), 245–275, 2005.
- H. M. W. Verbeek, W. M. P. van der Aalst, A. H. M. ter Hofstede. **Verifying Workflows with Cancellation Regions and OR-joins: An Approach Based on Relaxed Soundness and Invariants.** The Computer Journal 50(3), 294–314, 2007.
- Heerko Groefsema, Doina Bucur. **A Survey of Formal Business Process Verification: From Soundness to Variability.** BMSD 2013.
- broader BPM/process-model verification and temporal-compliance literature, to be audited before publication claims are made.

## Immediate design questions

1. Which static checks should be hard `validate` failures versus warnings versus explicit opt-in policies?
2. Should generic temporal policies live in the Ritual definition, in a separate policy artifact, or both?
3. Which parts of mapped expansion can be proved from the template and which require a concrete recorded membership?
4. Can all recurrence SCCs be assigned a finite symbolic upper bound under the intended Milestone-5 semantics, or are some only provably terminating without a useful closed-form bound?
5. What is the right generic selector language for "all effectful nodes", "all nodes with capability X", "this Publish boundary", or author-defined tags?
6. Should Vigil dominance be a native analyzer primitive even if general path policies can express it, because it is common, cheap, and explainable?
7. Which future graph features would cross a decidability/tractability boundary serious enough that static analyzability should constrain their design?
8. Which native analyses should later be cross-checked against an external model checker as conformance evidence rather than reinventing formal-methods machinery?
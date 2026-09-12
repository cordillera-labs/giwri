# EAGE reference-ledger addenda

This file records audited references that belong in the EAGE reference corpus but intentionally do not belong in the empirical intervention matrix. It exists so analytical, verification, substrate, taxonomy, and boundary-setting work is not forced into an intervention taxonomy merely to keep it visible to the paper.

## Agentproof

**Agentproof: Static Verification of Agent Workflow Graphs**  
Melwin Xavier, Vaisakh M A, Melveena Jolly, Midhun Xavier.  
arXiv:2603.20356. Submitted 2026-03-20.

**Disposition:** direct static-analysis / workflow-verification neighbor; reference-ledger entry only, not an intervention-matrix row.

**Why it matters to EAGE:** Agentproof normalizes workflow structure from LangGraph, CrewAI, AutoGen, and Google ADK and performs static structural checks with witness traces, plus temporal safety-policy verification through a policy DSL compiled to deterministic finite automata. Its structural checks include exit reachability, reverse reachability, dead-end detection, router-shape checks, human-in-the-loop presence/coverage, and tool-declaration checks. This is strongly adjacent to EAGE because it treats declared workflow structure as an object of engineering analysis, but it does not report a controlled intervention on that structure.

**Boundary with EAGE:** Agentproof asks whether a declared/recovered workflow satisfies structural or temporal properties. EAGE asks what empirical consequences follow when computation structure or control is changed under repeated stochastic execution. Static verification and empirical intervention are complementary, not interchangeable.

**GIWRI relevance:** GIWRI should not need Agentproof's extraction layer for Rituals because GIWRI owns the authoritative normalized/elaborated representation. Agentproof is nevertheless important prior art for the class of generic analyses GIWRI should expose directly: reachability, trapped regions, dead ends, path/gate coverage, witness generation, and temporal/path policy checking. GIWRI's exact representation, typed dependence semantics, bounded recurrence, mapped expansion/gather semantics, Vigils, authority/effect boundaries, and retained execution evidence create additional analysis opportunities.

**Matrix rule:** Do **not** add Agentproof to the intervention/toolbox matrix merely because it analyzes workflow structure. Static verification is an analytical/formal method, not an empirical treatment. It may be discussed alongside AgentFlow, When Agents Do Not Stop / IAL-Scan, workflow-net soundness, SPIN/NuSMV, and related static-analysis/model-checking antecedents.

**Paper use:** related work and the EAGE boundary between (1) static structural verification, (2) runtime observation/reconstruction, and (3) controlled empirical intervention. It also supports the broader claim that ordinary engineering questions about agentic computation structure are repeatedly becoming standalone research contributions.

## Huang and Zhou dual-axis agent design patterns

**A Two-Dimensional Framework for AI Agent Design Patterns: Cognitive Function and Execution Topology**  
Jia Huang, Joey Tianyi Zhou.  
arXiv:2605.13850. 2026. Archival version: Zenodo DOI 10.5281/zenodo.19036557.

**Disposition:** taxonomy / design-pattern antecedent and positioning neighbor; reference-ledger entry only, not an intervention-matrix row. EAGE's vocabulary and structural taxonomy remain independently defined rather than adopting this framework's coordinates or pattern names.

**Why it matters to EAGE:** Huang and Zhou explicitly motivate a shared vocabulary for recurring agent architectures and separate two dimensions that are often conflated: cognitive function (what a component or pattern is doing) and execution topology (how execution is structurally organized). Their framework crosses seven cognitive-function categories with six topology archetypes (Chain, Route, Parallel, Orchestrate, Loop, Hierarchy) and uses the resulting coordinates to distinguish patterns that can share a structural shape while serving different purposes and exhibiting different failure modes. This is useful prior work for EAGE's own distinction between structural motifs and semantic purposes, and for the broader observation that practitioners repeatedly rediscover recurring agentic structures.

**Boundary with EAGE:** the paper primarily asks how recurring agent architectures should be classified and named, and how design constraints relate to pattern selection. EAGE asks a complementary empirical-engineering question: once a structure or relation is identified, what happens when it is deliberately changed, ablated, repartitioned, rerouted, repeated, instrumented, or otherwise treated as an experimental variable under repeated execution? A design-pattern coordinate is therefore not itself an EAGE treatment or result.

**Taxonomy rule:** cite this work in the vocabulary/taxonomy related-work discussion, but do **not** derive EAGE's vocabulary section or structural taxonomy from its 7x6 matrix. EAGE needs its own intervention-oriented vocabulary capable of distinguishing declared typed dependence/control relations, semantic purpose, structural motif, component treatments, and realized traversal. Huang and Zhou are evidence that topology and purpose should not be collapsed, not a requirement to inherit their ontology.

**Matrix rule:** do **not** add this paper to the empirical intervention/toolbox matrix solely because it classifies execution topologies or reports pattern-selection observations. If later work from the authors performs controlled structural interventions, code that work separately on its own evidence.

**Paper use:** prior work for the shared-vocabulary problem and a clean bridge into EAGE's motivation. The useful progression is: recurring agent structures are being independently rediscovered and need a common vocabulary; researchers and engineers are also independently rediscovering experiments for determining whether those structures work, when they work, and why. EAGE's contribution is the latter empirical discipline and toolbox, while retaining its own vocabulary for the experimental objects it needs to distinguish.

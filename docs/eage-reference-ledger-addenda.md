# EAGE reference-ledger addenda

This file records audited references that belong in the EAGE reference corpus but intentionally do not belong in the empirical intervention matrix. It exists so analytical, verification, substrate, and boundary-setting work is not forced into an intervention taxonomy merely to keep it visible to the paper.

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

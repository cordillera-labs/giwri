# Qualified relational terminology lint and engineering-rules plan

**Status:** planned
**Date:** 2026-09-05
**Scope:** repository terminology, code identifiers, normative documentation, contributor/agent instructions, linting, CI integration, migration of ambiguous legacy terminology

## Motivation

GIWRI now contains several distinct relational structures whose semantics must not be collapsed into an undifferentiated notion of "the graph." Within a single Ritual or its retained history, independently meaningful structures include at least:

- declared value/data dependence between producers and named input slots;
- causal/control and activation-order dependence;
- mapped-expansion membership and gather/completion relations;
- realized traversal / execution history;
- immutable Ritual revision lineage;
- intertwined immutable project-content histories and the retained observations that refer to them;
- later structures such as communication topology, promotion/selection lineage, and other evidence relations.

These structures intersect, but they are not interchangeable. In particular, named-slot value dependence can skip control-adjacent Activations, so data dependence and causal activation order must remain distinct even when both participate in scheduling eligibility.

The repository should therefore adopt the following engineering law:

> **Bare or ambiguous `graph` terminology is prohibited when more than one GIWRI relational structure could plausibly be meant. Code and documentation must name the specific dependence, traversal, history, lineage, topology, or other relation being discussed.**

A related scheduling/static-analysis law is:

> **Scheduling and static analysis must derive from the same typed dependence semantics; neither may reconstruct workflow meaning from an undifferentiated adjacency structure.**

The intended result is not to ban graph theory or generic graph algorithms. It is to prevent the overloaded word `graph` from becoming an architectural junk drawer or from obscuring which GIWRI relation a type, field, invariant, query, or claim actually concerns.

## Goals

1. Define a canonical qualified vocabulary for GIWRI relational structures.
2. Identify ambiguous existing terminology in code, schemas, CLI output, docs, tests, and agent instructions.
3. Introduce a repository lint that detects prohibited generic references while supporting explicit, reviewable exceptions.
4. Make public API/type/field terminology stricter than ordinary prose.
5. Update contributor and coding-agent instructions so new ambiguous terminology is prevented before linting.
6. Integrate the lint into local quality gates and CI without relying on brittle blanket substring rejection.
7. Migrate existing ambiguous terminology deliberately, preserving compatibility where persisted/public identifiers require staged changes.
8. Keep semantics-free graph-algorithm utilities possible when they truly operate below GIWRI domain terminology.

## Non-goals

- Do not ban the English word `graph` in quotations, paper titles, prior-art discussion, or genuinely qualified terms such as `data-dependence graph`.
- Do not require every relation to use a graph data structure internally.
- Do not create one universal GIWRI `Graph` abstraction.
- Do not rename stable persisted identifiers blindly; schema and compatibility consequences must be reviewed separately.
- Do not conflate qualified terminology with a claim that every relation is acyclic, directed, finite, or even best represented as a graph.

## Phase 1: freeze the vocabulary before writing the lint

Create a short normative terminology document, likely `docs/relational-structure-terminology.md`, that defines the approved names and distinguishes at minimum:

- **value dependence / data dependence** — producer/value to named-slot relationships;
- **control dependence** — routing and continuation conditions that affect semantic activation;
- **activation-order dependence** — precedence constraints, including order requirements that do not themselves transmit values;
- **expansion membership** — runtime finite membership created at a declared mapped-expansion site;
- **gather/completion relation** — the declared/runtime facts used to determine collection completion;
- **realized traversal** — retained facts describing what semantic execution actually occurred;
- **Ritual revision lineage** — immutable ancestry/branching between exact Ritual revisions;
- **project-content history** — immutable ancestry of project content/state;
- **project observation/evidence history** — retained execution/evaluation/history facts referring to immutable content;
- any additional history or lineage structures already normative in current semantics.

The document must explicitly state that a Ritual does not have one canonical undifferentiated graph. It induces or participates in several typed relational structures over authored and runtime entities.

Before freezing names, audit the authoritative semantics and current code so the vocabulary matches existing persisted concepts rather than inventing aliases casually.

### Naming guidance

Prefer names that describe the relation rather than its container representation:

- `ValueDependencies`, not `Graph`;
- `ControlDependencies`, not `ControlGraph` when the API is fundamentally a query service over relations;
- `RealizedTraversal`, not `RuntimeGraph`;
- `RitualRevisionLineage`, not `GraphHistory`;
- `ProjectContentHistory`, not `StateGraph` unless that exact term is deliberately defined.

Qualified uses of `...Graph` remain acceptable where graph structure itself is the intended formal object and the qualifier is unambiguous.

## Phase 2: repository terminology audit

Build an inventory before enforcing failures. Search at minimum:

- Rust type, trait, enum, field, function, module, crate, constant, error, and test names;
- serialization keys and persisted record fields;
- CLI commands, JSON fields, diagnostics, and `--why` output;
- normative docs under `docs/`;
- `README.md`, `CONTRIBUTING.md`, `CLAUDE.md`, any `AGENTS.md` or equivalent agent instruction surfaces, `.claude/`, `.agents/`, `.codex/`, and project skills;
- `agent-plans/`, while distinguishing historical plans from current normative guidance;
- fixtures and examples;
- comments where they encode architecture assumptions.

Classify each match into:

1. **correct qualified use**;
2. **external/prior-art name**;
3. **semantics-free graph-theory use**;
4. **ambiguous prose**;
5. **ambiguous internal identifier**;
6. **ambiguous public/persisted identifier**;
7. **historical material that should remain untouched but excluded from normative search**.

The audit should produce a machine-readable baseline so the initial lint can prevent regressions before every legacy instance is migrated.

## Phase 3: lint design

Implement a dedicated repository terminology check rather than a raw `grep -w graph` quality gate.

### Enforcement tiers

**Tier A — hard error immediately**

For new or modified production code and public API identifiers, reject clearly generic names such as:

- `Graph`;
- `graph_id`;
- `graph_state`;
- `graph_history`;
- `graph_revision`;
- `graph_node` / `graph_edge` when the intended GIWRI relation is domain-specific;
- similarly generic module/function names where context does not make one exact formal object unavoidable.

The canonical list must be derived from the vocabulary audit rather than frozen from these examples alone.

**Tier B — normative-document error or warning**

Flag prose such as:

- `the graph`;
- `workflow graph`;
- `runtime graph`;
- `graph state`;
- `graph history`;

when the surrounding text does not explicitly bind the term to one named qualified structure. Prefer deterministic lint rules over natural-language guessing; limited line/section-scoped suppression is acceptable when reviewed.

**Tier C — compatibility warning**

Existing persisted/public identifiers whose immediate rename would be breaking should be inventoried, documented, and migrated through normal schema/versioning rules. The lint should stop new uses from spreading while permitting the compatibility surface until its migration milestone lands.

### Allowed cases

Support explicit allowlisting/suppression for:

- citations and exact paper/project titles;
- quoted external terminology;
- third-party APIs and framework names;
- formal discussion of graph theory;
- a semantics-free low-level graph algorithms module, if introduced;
- historical documents deliberately preserved verbatim;
- exact compatibility identifiers during a staged migration.

Suppressions must carry a reason and should be narrow enough to avoid becoming a blanket escape hatch.

### Implementation approach

Start with a small purpose-built checker that can inspect both source identifiers and Markdown/plaintext. Prefer an implementation that reports:

- file and line;
- matched generic term;
- enforcement tier;
- suggested qualified alternatives or link to the terminology document;
- suppression syntax and reason requirement.

Evaluate whether the checker belongs in an existing repository tooling crate, a small `xtask`/developer command, or another existing quality-gate mechanism after inspecting current build tooling. Do not introduce a new tooling architecture before checking what GIWRI already uses.

The linter should be deterministic, fast enough for pre-commit use, and runnable without network access.

## Phase 4: shared engineering rules

Once the vocabulary is frozen, update the repository's human and agent-facing engineering instructions in the same change set or an immediately adjacent one.

### `CLAUDE.md`

Add a concise mandatory rule that:

- bare `graph` terminology is prohibited for GIWRI domain concepts;
- authors must name the specific relation/history/traversal/lineage;
- `workflow graph` is not an acceptable generic synonym;
- scheduling and analysis changes must identify which dependence relations they consume;
- new public identifiers containing unqualified `graph` require explicit architectural justification;
- contributors should consult the normative terminology document before introducing relational vocabulary.

### `AGENTS.md` / agent instruction surfaces

The current repository has `.agents/`, `.claude/`, and `.codex/` instruction/tooling surfaces; verify whether a root `AGENTS.md` exists or should be introduced before changing structure. The rule must ultimately be visible to all coding-agent entry points rather than only Claude-specific instructions.

If a root `AGENTS.md` is introduced, keep the canonical terminology rule in one normative document and have agent surfaces point to it rather than duplicating a long vocabulary that can drift.

Update relevant project skills or agent instructions to require terminology-lint compliance during architecture/docs/code work.

### `CONTRIBUTING.md`

Add the rule to contributor quality expectations and document how to run the terminology lint locally, how to request a justified suppression, and how compatibility exceptions are handled.

### Architecture documentation

Add the terminology law to the architecture/contributor documentation that governs module boundaries. In particular, prevent creation of a generic GIWRI domain `graph` module that owns unrelated semantics. Shared algorithms may exist below domain modules, but domain modules should own typed relations such as dataflow/dependence, traversal, lineage, history, authority, and control.

## Phase 5: dataflow/scheduling/static-analysis architecture alignment

Use the terminology work to sharpen a separate but related module-boundary decision:

> **The scheduler does not own dependence semantics. It consumes shared typed dependence queries. Static analysis consumes the same semantics.**

The likely shared module may include `dataflow` in its name, but the module must not imply that all ordering/control relations transmit values. Before naming it, document the distinction between:

- named-slot value/data dependence;
- causal/control dependence;
- activation ordering without value transmission;
- runtime membership/completion dependencies;
- realized traversal, which is retained history rather than declared dependence.

Candidate shared queries include producer/consumer resolution, unresolved requirements, eligibility prerequisites, dependency closure, reachability, dominance/post-dominance, terminality propagation, and expansion/gather constraints. Exact API design belongs to the scheduling/static-analysis architecture work, not to the terminology lint itself.

The lint should reinforce this architecture by rejecting APIs that erase these distinctions into generic `Graph`/`Edge` domain types unless a deliberate qualified formal model requires them.

## Phase 6: migration strategy

Do not turn the lint on as an all-repository hard failure before the baseline is understood.

Recommended rollout:

1. land terminology document and audit;
2. land linter in baseline/regression mode;
3. hard-fail ambiguous terminology in newly changed code/API names;
4. migrate normative current docs;
5. migrate non-persisted internal code identifiers;
6. update `CLAUDE.md`, agent instructions, `CONTRIBUTING.md`, and quality-gate docs;
7. handle persisted/public identifiers through explicit compatibility/schema changes;
8. remove baseline exemptions as migrations land;
9. make the lint a normal required quality gate.

Historical plans and quoted literature should not be churned merely to make a count reach zero.

## Phase 7: tests and conformance

The lint needs its own fixtures covering at least:

- prohibited bare prose (`the graph`);
- prohibited ambiguous code identifier (`graph_state`);
- accepted qualified term (`data-dependence graph`);
- accepted relation-first identifier (`ValueDependencies`);
- accepted external title containing `Graph`;
- accepted semantics-free graph-algorithm utility case;
- accepted narrow suppression with reason;
- rejected broad/unreasoned suppression;
- compatibility-baselined legacy identifier;
- Markdown headings, code spans, fenced code, links, and citations so parser behavior is deliberate rather than accidental.

If lint behavior differs between docs and Rust identifiers, test those policies separately.

## Phase 8: CI and local workflow

Integrate the final checker into the repository's existing quality gate after inspecting current hooks/workflows. Target:

- one documented local command;
- pre-commit or repository hook integration if that is already the project convention;
- CI failure for new Tier-A violations and, once migration completes, normative Tier-B violations;
- machine-readable output where practical so coding agents can repair findings automatically.

Avoid introducing a network-dependent or heavyweight natural-language lint.

## Acceptance criteria

This work is complete when:

- a normative qualified relational-structure vocabulary exists;
- current normative docs no longer use ambiguous bare `graph` terminology except justified suppressions/external references;
- new production/public identifiers cannot introduce generic `Graph`/`graph_*` concepts without an explicit exception;
- compatibility-bound legacy names are enumerated and have explicit migration disposition;
- `CLAUDE.md`, agent-facing instructions, and `CONTRIBUTING.md` all point at the same engineering law;
- the check runs locally and in CI;
- lint diagnostics identify a concrete offending location and direct authors toward qualified terminology;
- the scheduling/static-analysis architecture explicitly shares typed dependence semantics rather than an undifferentiated adjacency model;
- there is no generic GIWRI domain module that silently becomes the owner of unrelated relational semantics.

## Immediate next actions

1. Audit the authoritative architecture/semantics documents and current Rust identifiers for existing meanings of `graph`, `Graph*`, and `*Graph`.
2. Draft `docs/relational-structure-terminology.md` from that audit.
3. Decide the exact distinction and names for value dependence, control/activation-order dependence, realized traversal, Ritual revision lineage, and the two intertwined project-content/evidence histories.
4. Inventory persisted/public identifiers separately from internal terminology.
5. Inspect existing quality-gate tooling and choose the smallest native home for the lint.
6. Implement baseline/report-only mode with fixtures.
7. Update human and agent instructions after the vocabulary is frozen, not before.
8. Turn regression prevention on before undertaking broad legacy cleanup.

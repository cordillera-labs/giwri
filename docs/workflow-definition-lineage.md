# Workflow definition lineage and longitudinal identity

GIWRI's empirical graph-engineering goals require a durable answer to a problem that ordinary workflow execution can often ignore:

> **How do we make longitudinal claims about a workflow after the workflow itself has changed?**

A content-addressed artifact store is not enough. Execution provenance can say what happened during one graph instance, but longitudinal research also needs to know exactly which workflow definition produced that history, how that definition relates to earlier and later definitions, and which graph entities should or should not be considered the same conceptual structures across revisions.

This document records the design direction before the exact storage format or authoring syntax is chosen.

See [`decentralized-project-state.md`](decentralized-project-state.md) for the replication model that makes this history portable across machines while preserving branch structure and mergeable execution evidence.

### Current implementation

The M1 `giwri-lore` store and `giwri ritual` CLI implement the settled
portions of this design: immutable revision records with observation
identity, compare-and-set heads, two-level (textual/semantic) divergence
reporting, unbound lineage, apocryphal imports, and exact-content
correspondence reporting that does not claim historical origin. Cross-replica
reconciliation and entity-lineage correspondence remain unimplemented,
matching the open questions below. The CLI subcommand vocabulary
(`track`/`status`/`record`/`snapshot`/`import`) is intentionally unstable and
not a claim about the eventual reconciliation surface. See
[`definition-revision-store.md`](definition-revision-store.md) for the
as-built guide.

## A separate authoritative state domain

Workflow-definition history should be a distinct engine-authoritative state domain, separate from ordinary workflow artifacts and outside workflow capabilities.

It is analogous to the role source control plays for software: workflow actions may consume definitions selected by the engine, but they must not be able to rewrite the authoritative history that says what definitions existed or which definition a historical run used.

Conceptually GIWRI therefore has at least these distinct durable domains:

1. **Workflow-definition history** — immutable versions and lineage of Ritual definitions and their graph entities.
2. **Execution/provenance history** — graph instances, activations, Wakings, outcomes, traversal, treatments, timing, and resource observations.
3. **Workflow artifact state** — content-addressed inputs, successful outputs, private descendants, and retained failure evidence according to workflow contracts.
4. **Administrative/engine state** — retention roots, reclamation authority, indexes, and other engine-private control data.

The definition-history domain may reuse the same low-level content-addressed storage machinery internally, but it is not part of the workflow-visible CAS namespace and must not inherit workflow reclamation semantics.

Logical separation matters more than whether bytes happen to share a physical blob backend.

## Exact version identity and longitudinal lineage are different

Two kinds of identity are required.

### Exact definition identity

An immutable definition revision identifies one exact normalized workflow definition.

A semantic digest can answer:

> "Is this the same exact definition as before?"

This is useful for execution pinning, reproducibility, exact comparison, and cache/provenance references.

### Longitudinal lineage identity

A stable lineage identity answers a different question:

> "Is this later structure intended to be the continuation of the same conceptual Ritual, Summon, edge, gate, or other graph entity?"

Hashes and names cannot answer that reliably.

For example:

- a Summon may be renamed without changing its conceptual role;
- a Summon may keep its name while its purpose changes completely;
- one Summon may be split into two;
- two Summons may be merged;
- a recovery edge may have its predicate changed while remaining the same maintained recovery relationship;
- a subgraph may be extracted without the contained work becoming conceptually new.

Longitudinal statistics need explicit evidence about those relationships rather than guessing from textual similarity after the fact.

## Revision graph

Workflow-definition history should itself be immutable and versioned.

Conceptually a definition revision records information such as:

```text
Ritual lineage identity
exact definition revision identity
parent definition revision(s)
canonical source/semantic snapshot
canonical elaborated graph snapshot or digest
parser/compiler/schema version
referenced definition revisions
entity-lineage correspondence
source origin metadata
human/agent authoring provenance where known
record annotation/message where supplied
```

Versions should form a history graph rather than assuming a single linear sequence. Experimental workflow development may branch, compare alternatives, and later merge decisions just as software source control does.

### Revision identity — settled

The identity scheme for definition revisions is settled. It follows the uniform durable identity law and the observation/content split already realized in `giwri-domain`.

**A definition revision is an independently created durable historical fact.** Creating one is an authoring event, and it receives its own opaque UUIDv7 observation identity, `DefinitionRevisionId`, joining the reserved observation namespaces. Two authors independently recording byte-identical content remain two distinct historical events; the revision record is not content-addressed.

**Parent pointers name revision observation identities.** Creating a revision against exact expected parent identities compares `DefinitionRevisionId` values. Concurrent authors working from the same parent naturally produce sibling revisions rather than last-writer-wins updates.

**The revision record references content identities rather than embedding them in its own identity:**

- the exact authored **document snapshot** digest — the whole root document's raw bytes under the `definition-text` domain;
- the per-domain normalized digests — the Ritual under `normalized-definition`, and the fault overlay and run metadata each under their own reserved domains.

**The document snapshot and the domain revisions are different identities.** The raw-bytes digest identifies the exact bytes the author had; it is content evidence and execution-pinning material, but equality with another revision's snapshot does not establish historical provenance between the observations. A domain revision's content identity is its normalized digest. A change confined to descriptive metadata or to formatting therefore produces a new document snapshot without producing a new Ritual content identity, exactly as DB-INV-01/DB-INV-02 in [`definition-bundling-and-continuation-semantics.md`](definition-bundling-and-continuation-semantics.md) require. Divergence reporting is correspondingly two-level: a working file may be textually diverged while semantically identical, and the two conditions are distinguishable by construction.

> **Exact-content equality establishes content correspondence, not causal, authoring, transport, lineage, or historical provenance. Provenance requires an authoritative provenance fact.**

### Normalization contract — settled

Normalized definition identity is the **canonical identity of what was explicitly authored, modulo representation choices that the authoring surface declares non-semantic, but before semantic elaboration**:

- the authored document is parsed into typed per-domain structures; each domain's canonical value is encoded with RFC 8785 canonical JSON and digested under that domain's context;
- normalization erases authoring representation differences that the surface schema declares non-semantic: comments, formatting, map/table key ordering, and ordering within explicitly unordered collections;
- collection order remains content wherever the surface declares it meaningful, such as command argv or other sequence-valued fields; reordering a set-valued field does not manufacture a new normalized content identity;
- multiplicity follows the authored collection contract rather than falling out accidentally from serialization: where a collection is a set, repeated identical members carry no additional content and may be rejected during validation or collapse to one canonical member; ordered or multiplicity-bearing collections preserve their declared semantics;
- normalization does **not** fill defaults, desugar constructs, canonicalize authored identifiers or path spelling, derive graph structure, resolve scope equivalence, or otherwise perform elaboration: an omitted field remains absent from the normalized record, and effective/default semantics are resolved later under the elaborated-graph identity;
- authored identifiers are not rewritten; identifier validation requires NFC input instead.

Consequently two definitions differing only in the ordering of an order-free collection have the same normalized identity, while two definitions differing by an explicit default versus an omitted field remain distinct normalized identities. Likewise, authored spellings that the surface preserves, such as `/x` versus `/x/`, may remain distinct at normalized identity even when elaboration proves them semantically equivalent. Those later equivalences surface at the elaborated-graph digest, not by erasing authored intent prematurely.

### Lineage spans schema evolution — settled (owner decision 2026-11-27)

Authored schemas will keep changing, and a Ritual's history must stay one history across those changes. The difference is **recorded, not severed**:

- **A revision carries the schema its identities were taken under.** A `RitualRevision`'s normalization schema names the authored-surface normalizer that produced its normalized digests (`0.6.0` for the consumer-declared surface), not the version the recording build happens to execute. A later surface adds its own normalizer and version; nothing recorded earlier is re-identified.
- **Normalized identities are schema-scoped.** Each surface's canonical record carries its own Ritual-domain version inside the digested bytes, so identities from two schemas never collide and never match. Semantic comparison, divergence, and automatic history association therefore only ever match within one schema; across a schema change the divergence is necessarily semantic, and a reader says that the schema changed.
- **Cross-schema advancement is ordinary history.** A revision on a newer schema may descend from, or be advanced onto from, a revision on an older schema of the same Ritual in the same Grimoire and Bloodline — and the reverse. Ancestry and advancement are unchanged by it: the same intra-Grimoire, ancestry-monotonic rules apply ([bloodline-advancement-semantics.md](bloodline-advancement-semantics.md)).
- **Nothing old is rewritten.** Keeping a lineage never requires re-recording an older revision or rewriting an older observation. Verification re-derives each revision's identities under the normalizer its recorded schema names.
- **Verification fails closed on a schema the build cannot normalize.** The rule above is general, but this build carries exactly one normalizer, `0.6.0`. A revision whose recorded normalization schema is anything else cannot have its identities re-derived, so `giwri ritual verify` reports it as a located problem naming the revision and its recorded schema, with the stable code `unsupported_normalization_schema` (distinct from the parser's `unsupported_schema_version` for a document on a schema this build does not accept, because the subject is a recorded revision rather than a document), and exits 1. It is never silently skipped or treated as verified (owner decision 2026-11-27).
- **Schema migration is future work.** A later build may offer an explicit, recorded migration: normalizing an older revision's definition under a newer schema as a *new* revision linked to the original, never rewriting the original. No such operation exists yet; it is recorded in `DEFERRED.md`.
- **Older schemas may be less detailed; that is a fidelity distinction, not a lineage break.** Readers (`ritual status`, `why ritual-revision`, `report`, `why`) render an older-schema revision and its runs with what they actually recorded, say plainly which details that schema does not have, and never fabricate them or refuse the whole lineage for them.
- **The rule is general.** A future schema joins the same way, with no special case for any particular pair of versions; what a given build can *verify* is bounded by the normalizers it carries.

### Cross-replica convergence is deliberately not identity-level

Two replicas that independently create revisions from the same parent — or independently author identical content — mint distinct revision observations. That is correct history, not an error, and it converges the same way every observation family does: copied revision records merge idempotently by UUID.

Reconciling *independently created* overlapping histories is an **intentional, explicitly invoked operation whose semantics are deferred**. A normalized- or exact-content digest index may propose candidate correspondence, but content correspondence never silently becomes provenance or authoritative lineage. Replicating a copied revision record is different: the record carries the observation identity and explicit historical claims being replicated, which are then verified through the ordinary trusted storage primitives.

## GIWRI-mediated authoring is the intended edit path

Once workflow-definition history is authoritative, an interface consequence follows:

> **The preferred way to change a tracked Ritual is through GIWRI's workflow-authoring commands, not by treating the source text as the authoritative history.**

The editable text representation should remain readable, inspectable, exportable, and compatible with ordinary source-control practices. But for a tracked Ritual it is best understood as a **working projection of authoritative workflow-definition state**.

GIWRI-mediated edits can record author intent at the moment a structural change is made, when correspondence is still knowable. A CLI operation can preserve facts such as:

- this Summon is newly introduced;
- this Summon is a rename/continuation of an existing Summon;
- this Summon replaces another Summon;
- these two Summons were split from one earlier Summon;
- this Summon merges responsibilities previously represented by several Summons;
- this control edge is the continuation of an earlier recovery relationship;
- this structure is intentionally unrelated to superficially similar historical structures.

The exact CLI syntax remains open. The important requirement is that both humans and agents have a structured mutation interface capable of updating the workflow definition and its lineage metadata atomically.

An eventual GUI editor should be a convenience layer over the same authoring operations and history model, not a second source of truth. The initial authoring interface can therefore be CLI-first and machine-friendly.

### Detecting raw-text edits

Raw text editing should remain possible. GIWRI should not make a valid declarative workflow unusable merely because it was written in an ordinary editor or generated by another tool.

However, for a tracked Ritual GIWRI can compare the parsed/normalized working definition against the current registered definition revision. If the working text has changed without a corresponding history operation, GIWRI should surface the definition as having **unregistered workflow changes** rather than silently inventing lineage.

The reconciliation flow can inspect the semantic graph diff and ask for missing intent where it matters. For example:

```text
The working definition adds Summon `download-zip`.
How should it relate to existing history?

- new conceptual Summon
- rename/continuation of <existing Summon>
- split from <existing Summon>
- replacement for <existing Summon>
- other / leave correspondence unknown
```

Similar reconciliation can be requested for removals, merges, renamed edges, extracted subgraphs, or other structural changes where the semantic diff alone cannot establish longitudinal identity.

Automatic similarity detection may propose likely correspondences, but heuristic inference should not silently become historical fact.

This gives raw text a useful role without making text diffs carry more semantic authority than they actually possess:

```text
raw edit or generated definition
        ↓
parse + semantic diff
        ↓
lineage reconciliation
        ↓
new immutable definition revision
```

### Unbound lineage

A raw edit to a previously tracked Ritual does not create "no history." If GIWRI sees or executes the changed definition, it should preserve an immutable exact definition revision even when the semantic relationship to the prior tracked lineage has not yet been reconciled.

The canonical term for this state is **unbound lineage**.

An unbound revision or sequence may have exact definition identity and even an observable local revision sequence while lacking trusted claims about some longitudinal entity relationships or about where that sequence attaches to the established lineage.

Conceptually:

```text
tracked R42
    |
    X  unresolved lineage boundary
    |
unbound D43 -> D44 -> D45
```

If integrated authoring later resumes, GIWRI should reconcile the boundary and any ambiguous entity-level transitions rather than reconstructing the entire period from memory. Because the intermediate exact definitions were preserved, the system can walk semantic diffs one revision at a time and ask only for the authorial meaning that cannot be inferred safely.

> **Execution may proceed with unbound lineage. It should not proceed without preserving the definition.**

This is an important distinction: missing lineage is missing interpretation of continuity, not missing knowledge of what graph ran.

### Apocryphal imports

A different case occurs when a complete Ritual appears in a project with no locally verifiable definition history at all: for example, a large workflow copied from another machine after its GIWRI history store was lost, pasted from another organization, or recovered from text without the authoritative lineage data that originally accompanied it.

The user-facing warning term for such a definition may be **apocryphal**.

"Apocryphal" should describe uncertain or unavailable provenance, not invalidity. An apocryphal Ritual may be perfectly valid and executable. GIWRI should still snapshot its exact normalized definition and elaborated graph and may intentionally establish it as the root of a new local lineage.

Import transport alone must not determine provenance quality. Copy/paste is provenance-neutral. If pasted bytes exactly match one or more known revisions or published examples, GIWRI may report those observations as **content correspondence**, but it may not claim that any one of them is the source of the paste without separate authoritative provenance evidence.

Conversely, an elaborate workflow imported through a formal command is still provenance-incomplete if the claimed historical lineage cannot actually be established.

Conceptually:

```text
known revision(s) + exact digest match
    -> exact-content correspondence only

copied authoritative revision/provenance record + verified content
    -> historical provenance may be established

complete definition + no authoritative lineage/provenance
    -> apocryphal import notice
       -> execute as exact preserved revision
       -> optionally establish new lineage root
       -> or later tether/reconcile when authoritative evidence arrives
```

GIWRI should avoid implying that apocryphal means unsafe, untrusted code, or semantically suspect. Code/workflow trust and lineage provenance are separate questions.

### Authoring and execution remain separate authorities

The authoring interface may create new immutable workflow-definition revisions. The execution kernel consumes a selected pinned revision. These responsibilities should not collapse into one subsystem.

A command that edits a Ritual is not an executing workflow node, and workflow actions must never gain authority to rewrite the definition-history store merely because GIWRI exposes authoring commands to humans or external agents.

Agents may invoke the same explicit authoring API as humans when operating with appropriate host-level authority. That is different from a running workflow receiving ambient authority over its own historical definition state.

## Authored definition and elaborated graph are not necessarily the same identity

GIWRI's static-topology rule permits configuration to elaborate repeated or parameterized structure before execution.

Therefore longitudinal provenance may need to distinguish:

1. the **authored definition revision**; and
2. the **fully elaborated graph revision** actually traversed by a graph instance.

The same authored Ritual may elaborate differently under different fixed configuration. Conversely, semantically equivalent authored forms may elaborate to the same normalized graph.

Every graph instance should pin enough information to reconstruct both what the user authored and the exact static graph that execution was permitted to traverse.

On the current consumer-declared surface (`giwri_schema = "0.6.0"`) there is no separate elaborated-graph record: a `GraphInstance` pins the exact definition text it ran (`definition_text`), and the static structure execution may traverse — the dependency graph, loop forest, and execution plan — is recomputed deterministically from that text by validation and published as the static topology document (`giwri graph`). The distinction above remains the conceptual rule for any later surface that elaborates parameterized structure.

A composed GraphInstance ([`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md)) pins several texts: its `definition_text` is the parent's, and its effective configuration (schema 3) pins every fill text by Alcove and the flattened-definition identity they compose to. One parent revision therefore elaborates differently under different fills, and resume, report and `graph` recompose from the pinned texts, never from the project's files.

## A graph instance is pinned to a definition revision

A graph instance must not silently change meaning because the source Ritual was edited after the run began.

> **Resume means continue the same graph instance against the definition revision that instance was created from.**

If a user wants unfinished work to continue under a newer workflow definition, that should be an explicit operation with explicit provenance. It creates a new graph instance or migration/fork relationship rather than mutating the historical meaning of the old instance.

This preserves statements such as:

```text
instance 1047 used Ritual revision R37
instance 1048 used Ritual revision R38
R38 descends from R37
```

rather than allowing `resume` to mean "whatever the workflow file happens to contain today."

## Entity lineage is necessary for longitudinal graph statistics

The empirical research program wants to ask questions such as:

- how has the latency distribution of this Summon changed over six months?
- did this recovery edge become less useful after an upstream redesign?
- did retry recovery improve after the underlying tool/model changed?
- was an evaluator moved, replaced, or merely renamed?
- how did path density change across successive graph architectures?
- did splitting one stage into two improve quality or only add latency?

Those questions require more than a Ritual revision identifier. They require correspondence among graph entities across revisions.

At minimum, GIWRI should reserve a model capable of representing relationships such as:

- continuation / same conceptual entity;
- rename;
- replacement;
- split from;
- merged from;
- introduced;
- retired/interred;
- uncertain correspondence.

Whether stable entity identifiers live directly in authored Ritual source, in sidecar metadata, or in the authoritative definition-history store remains open. The important requirement is that correspondence must be durable and inspectable, not reconstructed later from names alone.

Automatic rename/similarity detection may assist authors, but ambiguous lineage should not be silently asserted by heuristic inference.

## Version-local statistics and longitudinal aggregation

GIWRI should preserve raw observations at the most specific identity available.

Conceptually an observation can be associated with dimensions such as:

```text
Ritual lineage
exact Ritual revision
elaborated graph revision
Summon lineage
exact Summon revision
edge/control-structure lineage where relevant
graph instance
activation / Waking
workload/cohort identity
fault-campaign/treatment identity
runtime/tool/model/environment identity where declared or observed
```

The exact schema remains open.

This lets GIWRI distinguish two very different analyses:

### Within-revision analysis

"For exact graph revision R37, what were the timing, traversal, failure, and outcome distributions?"

This is the cleanest empirical unit because graph structure is fixed.

### Across-lineage analysis

"Across revisions R20 through R52 of this Ritual lineage, how did the behavior of this conceptual stage or recovery relationship change?"

This requires lineage correspondence and should not blindly pool observations from semantically incompatible revisions.

Longitudinal aggregation is therefore a derived analytical operation, not permission to erase version boundaries.

## Workflow changes are experimental events

For empirical graph engineering, a definition change is not merely configuration churn. It may be the intervention being studied.

A workflow-definition history should make it possible to express and later query changes such as:

```text
R37 -> R38
removed retry 3 from Summon A

R38 -> R39
moved evaluator E before expensive renderer R

R39 -> R40
split agent stage X into independent generator + reviser stages
```

Semantic graph diffs can then become first-class research evidence.

This supports controlled before/after studies, treatment branches, workflow ablations, and later simulator calibration.

## Definition history is not Git, though Git is useful prior art

An external Git repository can remain a useful authoring origin and GIWRI should record Git revision identity when definitions come from Git-controlled files.

But Git alone cannot provide the full longitudinal model GIWRI needs:

- workflows may be generated or composed from multiple sources;
- configuration may elaborate the final static graph;
- source-text diffs do not define semantic graph diffs;
- Git does not know whether renamed/split/merged graph entities are conceptually the same structures;
- historical execution must remain meaningful even if the original external repository disappears or rewrites history;
- GIWRI needs graph-instance pinning and entity correspondence tied directly to execution provenance.

The design should therefore borrow the decentralized VCS model—complete local authority, immutable snapshots, portable object identity, branching, concurrent authoring, and explicit merges—while specializing the object model for workflow semantics and execution evidence. See [`decentralized-project-state.md`](decentralized-project-state.md).

## Retention and authority

Definition history is part of the evidence base required to interpret execution history.

Normal workflows must not be able to delete or rewrite it.

Administrative storage maintenance may eventually compact, migrate, deduplicate, or archive physical representations, but it must preserve the logical history needed to interpret retained execution evidence.

A useful invariant is:

> **If GIWRI retains an execution observation, it must retain enough definition history to say exactly what graph that observation came from.**

This may imply reference-aware retention between execution history and definition history.

## Relationship to the workflow artifact CAS

Workflow-definition history should not be stored as an ordinary output artifact merely because definitions are bytes.

The workflow artifact CAS answers questions such as:

> "What content did this activation consume or produce?"

The definition-history store answers questions such as:

> "What workflow structure governed this activation, and how does that structure relate to other versions?"

Those are different authorities and different retention obligations.

Physical deduplication between them is an implementation detail. Semantic authority must remain separate.

## Open design questions

This direction should be settled before persisted graph identity is difficult to change, but several details remain intentionally open:

- exact CLI command vocabulary for workflow mutation, status, import, tethering, reconciliation, clone/fetch/merge, and bundle exchange;
- whether graph-entity lineage IDs appear in authoring syntax or sidecar/registry metadata;
- how semantic rename/split/merge correspondence is proposed and confirmed;
- whether control-edge lineage receives stable identity directly or is derived from endpoint/entity relationships plus edge role;
- how subgraph extraction/inlining affects entity lineage;
- how elaboration/configuration identity is represented;
- how external Git revisions, generated definitions, published examples, exported revisions, and imported subgraphs are recorded as authoritative provenance;
- how definition-lineage merge revisions and cross-replica reconciliation are represented (branching by sibling revisions against explicit parents is settled; reconciliation is an intentional explicit operation, deferred);
- how untethered sequences are tethered into established Grimoire ancestry after raw editing or ambiguous import;
- how apocryphal imports are distinguished from intentionally new Grimoire roots in the final authority model;
- exact replication/packing/transport protocol and trust/attestation model;
- how divergent continuations of one unfinished graph instance are represented and resolved;
- how long-lived histories are archived while retaining queryable semantics;
- how simulator models and empirical cohorts pin the definition revisions from which they were learned.

Exact-content provenance inference is intentionally **not** an open question: content equality provides correspondence only.

These are appropriate subjects for the workflow-tooling failure matrix and the broader literature reviews. Source-control systems, schema/data lineage systems, experiment trackers, process-mining systems, model registries, and workflow platforms may each contain relevant mechanisms.

## Design posture

The central requirement is:

> **Execution history without definition history is not longitudinal evidence.**

And the corresponding authoring rule is:

> **Capture lineage intent when the workflow changes, not months later when analysis needs it.**

GIWRI should know not only what happened, but exactly which graph made it possible to happen—and how that graph evolved into the one being run today.
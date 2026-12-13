# Execution identity and privacy-safe environment cohorts

GIWRI's decentralized evidence model requires every execution to remain uniquely identifiable after project histories are copied, branched, and merged across machines. At the same time, empirical analysis needs to compare executions that used equivalent workflows, inputs, policies, and execution environments.

Those are different identity problems and should not be collapsed into one hash.

## Run identity and run comparability are separate

A graph instance has a globally portable unique identity whose only job is to identify that exact execution history.

> **Run identity answers "which exact run is this?" A run fingerprint answers "which runs are meaningfully comparable?"**

GIWRI uses a **time-sortable globally unique UUIDv7 for `GraphInstanceId`**.

Conceptually:

```text
GraphInstanceId = UUIDv7
```

Time-sortability is useful beyond human-readable chronology. Long-lived empirical histories will commonly be scanned, indexed, exchanged, and merged by time range. A timestamp-ordered identifier can improve locality in ordered indexes, make append-heavy histories friendlier to storage engines, make chronological range queries cheap, and allow replication/merge implementations to identify broad "newer than this region" candidates without first sorting arbitrary random identifiers.

These are optimizations rather than semantic shortcuts. UUID ordering is **not** a distributed causal clock. Clock skew or concurrent creation on separate machines can place near-simultaneous graph instances in an order that differs from causal or lineage relationships. Parent/continuation identities and explicit timestamps remain authoritative where causality matters.

The graph-instance identity is generated independently of workflow contents, host details, or analytical assumptions. The UUID is not a claim that the run is reproducible or equivalent to any other run. Two independent executions of identical work receive different graph-instance identities.

Start time remains explicit immutable metadata even when the identifier contains sortable time information. The timestamp encoded into an identifier is useful for ordering and storage locality; it is not the only retained execution-time record and has no causal or semantic authority.

## Uniform durable identity law

GIWRI uses one deliberately boring identity rule across durable execution/history observations:

> **Every independently created durable historical fact receives its own opaque UUIDv7. Every canonical immutable semantic value receives a versioned content-derived identity. Relationships are explicit records; child identities are not derived from parent identities.**

The UUIDv7 rule applies uniformly to independently created durable observations and events, including where applicable:

- `GraphInstanceId`;
- `ExecutionContinuationId`;
- `ActivationId`;
- `WakingId`;
- Runtime resolutions and their results;
- runtime `ExpansionInstanceId`;
- mapped occurrence identity;
- Capture observations;
- Promotion/Advance events;
- Interment/Resurrection events;
- Publish attempts and Waking-effect-authority observations;
- other independently created typed durable observations.

Children receive independently generated IDs rather than hashes, counters, or compound identifiers derived from parents. Causal and structural relationships are represented explicitly:

```text
ExpansionInstance E
    contains occurrence O

occurrence O
    creates Activation A

Activation A
    attempted by Waking W
```

GIWRI must not encode semantic meaning into UUID layout beyond UUIDv7's ordinary time-sortable representation. In particular, UUID order is never authoritative scheduler order, causal order, fan-out order, recurrence order, or lineage position.

Machine-local row numbers, insertion sequence, PIDs, scheduler counters, or parent-local visit numbers may be useful implementation metadata but are not durable identity.

Copied observations preserve their UUIDs and therefore reconverge idempotently across replicas. Independently created observations receive independently generated UUIDs even when every semantic field happens to match.

### Content-derived identity is a different identity class

Canonical immutable semantic values use deterministic content-derived identities rather than observation UUIDs. Examples include immutable file/tree content, normalized definition revisions, Runtime definitions, collection values where represented canonically, and other immutable semantic values for which equal canonical content is intended to converge.

The Runtime definition is a clean illustration of the split, because the Runtime layer produces one of each. The *definition* — the authored capabilities, non-secret `env`, secret requirements, and provider `source` naming a reusable execution environment — is a canonical immutable value under its own digest domain: two Rituals declaring the same environment converge on one identity, which is what makes a realization obtained for one legitimately usable by the other. The *resolution* of that definition into executable userspace is an independently created durable observation with its own UUIDv7, because it happened at a time, on an executor, and may have produced a different realization than a later resolution of the same definition would.

**[Added 2026-12-04]** A Nix package-set definition (a nixpkgs revision plus a set of attribute paths) adds a fourth, narrower value beside these: the **provider input**, the content digest of the expression GIWRI rendered from the definition and handed to Nix. It is canonical immutable content like the definition, but it is not the definition — the nixpkgs pin it embeds was established on first use and read back from history — and it is not the realization. A result names it on success and on refusal, and it never enters an exact-reuse key. See [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) §4.1 and §9.

#### Realization identity is a third thing, and its strength is recorded rather than assumed

A successful resolution names the userspace it obtained, and that name is neither of the two identities above. It is not the observation's UUIDv7, which identifies the *event*; and it is not the definition's digest, which identifies what was *asked for*. It is provider-native identity for what was actually obtained, and how much it can be trusted to mean is a property of the provider rather than of the engine.

> **The engine records realization strength truthfully and never upgrades it. A weak realization has no exact userspace identity; a strong one does, and only a strong one may support an equivalence claim between two Wakings.**

Both values now exist, which is why the rule needs stating rather than merely reserving. The **weak** bootstrap realization is ambient host userspace: there is no exact identity to record, so each Waking takes a fresh observation and nothing asserts that two temporally separated host environments were the same. The **strong** OCI realization landed in Milestone 2.2 is identified by its exact platform manifest digest, and its construction is the reason the distinction is more than bookkeeping. A multi-platform reference carries two immutable digests — the index's and the platform manifest's — and only the second names a specific userspace. Identifying a realization by the index digest would make two Wakings on different architectures compare equal while having run against entirely different filesystems, which is exactly the silent upgrade the strength rule exists to forbid. The index digest is retained beside the identity as provenance, never as the identity.

Milestone 2.3 added a second strong identity whose physical shape is deliberately unlike the first: a Nix realization is identified by the realized output store path, which is provider-native and immutable, while the closure that output stands on is executor-local physical input and is recorded only as a count. Strength is therefore a property of the claim rather than of the shape — and two strong identities of different provider classes still establish nothing about each other. An image and a closure are never inferred to be one environment, which is measured at the definition, the durable records, the comparison authority, and the executor's reuse rather than left to convention.

An immutable authored source and a stable realization identity are therefore also two claims, not one. Honouring `image@sha256:AAA` means resolving to AAA or failing truthfully; it does not mean the realization identity equals AAA, because AAA may name an index.

A content-derived identity must carry or imply enough version/domain information to interpret and verify it correctly, including as appropriate:

- canonical encoding or semantic-schema version;
- digest algorithm/version;
- domain separation between identity classes;
- integrity verification on import/merge.

The digest algorithm and canonical encodings are settled in [`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md): BLAKE3 under per-identity-class domain separation, raw-byte digesting for byte content and exact authored definition text, RFC 8785 canonical JSON (JCS) for structured canonical values, and versioned Merkle tree records for directory state.

Equal canonical content intentionally produces the same content-derived identity. That convergence is the point: copies and independently rediscovered identical immutable values should deduplicate and compare equal without acquiring new semantic identity merely because they were observed twice.

A digest collision between **different canonical values** is not ordinary convergence. It is an integrity failure and must not silently identify different semantic content as the same value.

Observation identity and content identity therefore answer different questions:

```text
UUIDv7 observation ID
    -> which historical fact/event is this?

versioned content-derived ID
    -> which canonical immutable value is this?
```

Neither substitutes for the other. A fresh Activation may have a new UUIDv7 while resolving to content with an already-existing `ContentDigest`; two independent Captures may have different UUIDv7 observation identities while referencing the same immutable tree.

## M3 run-root provenance

The first M3 execution-provenance slice gives each successful fresh `invoke` a durable `GraphInstance`, one root `ExecutionContinuation`, and a durable `Activation` for every scheduler visit. The root pins the exact loaded `DefinitionText`, the normalized fault-overlay and run-metadata identities, effective entry selection and versioned non-secret execution-resource defaults, the start/executor/version facts, and the admission Capture observation/tree. A consumer-declared (0.6) instance is marked `"surface": "consumer_declared"` and records no normalized Ritual or elaborated graph member: the 0.6 surface defines no elaborated graph, and its normalized-definition identity is derived from the pinned `DefinitionText` when a revision association is checked. Its Capture authority says `InstanceAdmission`; the typed link from GraphInstance to Capture is evidentiary and does not assert that Capture caused the execution.

The causal path is explicit rather than reconstructed from timestamps, UUID order, or scheduler arrival order:

```text
GraphInstance -> root ExecutionContinuation -> Activation
                                      Activation -> existing Waking/result facts
```

An entry Activation records whether it was selected and whether selection was explicit or the automatic sole-entry rule. Every other Activation names the `AdmissionDecision` that admitted it: the matched admission alternative, its anchor facts, the evaluated facts it read, and the `ResolvedInputSet` pinned at admission, including explicit absences. A Summon that is never admitted has no Activation; no synthetic `skipped` Activation is recorded. `why graph-instance` answers from those admitted records and retained CAS bytes, not from the current Ritual file.

**Configuration schema 3.** A composed run's `EffectiveConfiguration` is schema 2 plus `composition = { flattened_definition, fills: [{ alcove, definition_text }] }`, sorted by Alcove; plain and standalone runs keep their exact schema 2 bytes. It carries no locator — no alias, path or Grimoire — so renaming or rebinding a fill changes no identity. Admission rebuilds the snapshot through its one constructor, checks each fill text against its digest, and recomposes the texts to the pinned flattened-definition identity. That identity is not a revision association: it names the flattened graph, and no RitualRevision or CAS object holds it.

Source origin remains distinct from definition identity. A project-relative locator carries its typed path and the exact relation between the loaded bytes and the admission Capture tree, when represented there. An external source carries an `ExternalLocalPath` value: a lossless typed spelling of the caller-supplied machine-local path. That path is not in `EffectiveConfiguration`, does not make the revision association into origin/authorship, and is not a cross-machine locator. If an external path contains non-UTF-8 OS bytes, `why` renders the canonical `%HH` path spelling used by the record codec; literal percent signs are escaped as `%25`.

When the project binds a Grimoire for the source path, GIWRI compares the full normalized authored-domain tuple against that verified history. A unique match is linked automatically; a unique configured Bloodline Scion may disambiguate equivalent matches. Otherwise the operator chooses a matching revision or an unlinked run, or cancels. A missing binding or no semantic match asks whether to proceed unlinked; invalid bound history fails closed. This reference is only a semantic definition association. It does not assert byte origin, authorship, or ancestry, and execution never creates revisions or advances Bloodlines. In headless use, automatic matches still link without prompting; unresolved cases require `--history-revision` or `--unlinked` as appropriate.

## M3 static-traversal resume

`giwri resume <execution_continuation:UUID>` continues one explicitly selected leaf of the same pinned GraphInstance. A child continuation freezes the selected parent's exact direct segment from one complete registry snapshot; ancestry is composed through immutable parent cuts, never inferred from a global “latest” frontier. Settled Activations and their outputs are replayed without repeating their effects. An unresolved Activation keeps its identity and origin; retry resumes the recorded input set and retry coordinate. Newly reached Activations belong to the child. A terminal branch returns no-work without admitting another child.

Resume reads the DefinitionText and versioned effective non-secret configuration from CAS and checks the GraphInstance linkage. It does not replace them from the current Ritual file. Secret values remain unrecorded and must be selected again when still required. Capture Summons use the admission Capture's recorded relative grant, re-anchored at the currently verified project root; they never inherit a widened grant from a changed live `giwri.toml`. An unresolved Publish is refused before a child is admitted because its prior crossing may already have changed the project; explicit reconciliation is not yet part of this slice.

`giwri why graph-instance` now validates the full continuation tree and shows each leaf's composed Activation state separately, along with parent links, frozen cuts, and per-segment Activation/Waking ownership. Sibling outcomes are not merged into one apparent scheduler history. The resumable V1 slice is static: mapped expansion/Gather, branch reconciliation, cross-replica merge validation beyond record-identity behavior, recomputable analytics/telemetry, reclamation safety work, and the remaining Publish modes remain separately scoped.

The persistence model need not assign durable identity to ephemeral internal work that never becomes an authoritative historical fact. The precise record/crash boundary that determines when an attempted operation must already have authoritative durable identity is specified by the record/result lifecycle semantics rather than by inventing a third identity class.

## Run fingerprint

GIWRI should separately retain a deterministic fingerprint over the semantic context relevant to comparison.

Conceptually it may include identities such as:

```text
exact workflow-definition revision
normalized definition identity
input/content identities
normalized effective non-secret configuration
execution/reuse/retry/resource policy
the pinned Runtime definition's content-derived identity
runtime/tool/model identities where declared
coarse environment profile where analytically relevant
fault/treatment overlay
schema/fingerprint version
```

The exact fields remain open and should be versioned so later GIWRI releases can refine what counts as comparable without rewriting historical identity.

The pinned Runtime *definition* belongs on that list because it is a property of the run: it is authored, deterministic, and identical for every Waking of the instance. The realization identity deliberately does not, because it is not a run-level fact at all — different Wakings of one graph instance may truthfully have obtained different userspace wherever the pinned definition names a mutable source. It belongs to the per-Waking execution envelope, where the fault locus and later reuse reasoning read it, and hoisting it to run level would either be a lie about instances whose Wakings differed or would fragment every mutable-source instance into its own cohort. Cohorting across realizations is therefore a query over retained per-Waking evidence rather than a field of this fingerprint.

**[Stated 2026-09-05]** Exact-reuse substitution does not perturb any of that, and the one thing that could be mistaken for an anomaly is worth naming. Because the reuse key contains the strong realization identity, planning cannot run until the provider has answered — so an Activation resolved **by substitution** still records a `RuntimeResolution` and its `RuntimeResolutionResult`, with no `Waking` beside them. Those are ordinary cohort facts and honest ones: real provider work happened under its own durable authority, and recording it is the same law that governs an attempt that went on to launch. A reader counting Wakings and provider operations should expect them to differ for exactly this reason.

Resource policy has the complementary split. The graph instance pins the effective non-secret **resource policy/default context** from which omitted command-Summon ceilings are resolved. Each physical Waking retains its exact **`EffectiveResourceCeilings`** as execution provenance within the broader effective Waking execution envelope. Retry/reuse/fault reasoning reads those per-Waking ceilings, while comparison of policies across runs may use the pinned policy context. A resume on another executor therefore does not silently adopt that executor's current local resource defaults. See [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md).

Start time, random/unique graph-instance identity, and other facts whose only purpose is to distinguish independent observations should **not** normally be part of the comparability fingerprint. Including them would make every independent run a unique cohort by construction.

The fingerprint is therefore an analytical/provenance dimension, not the authoritative identity of the run.

## Immutable run metadata

A graph instance should still preserve ordinary immutable facts such as:

- initial creation/start timestamp;
- exact pinned definition text and its normalized definition identity;
- effective configuration and policies;
- workload/input identity;
- execution treatment/fault campaign;
- executor/machine identity and coarse profile;
- GIWRI/runtime version;
- completion/interruption state and subsequent execution history.

These facts can later be selected as analysis dimensions without contaminating the run's globally unique identity.

## Executor identity

### Payload-visible credentials

Effective numeric uid/gid are per-Waking execution provenance, distinct from executor identity and its coarse profile. A kernel-sandboxed Waking records `1000:1000` by default or `0:0` when its command Summon expressly declares `identity = "root"`; the latter is confined to the payload's nested user namespace. Unsandboxed execution records the invoking host uid/gid. User names, group names, and supplementary-group inventories are not retained.

Longitudinal analysis often needs to distinguish observations such as:

- runs from one developer's laptop;
- runs from a remote cluster;
- runs produced by another collaborator's experiments;
- runs from a particular executor pool before and after an upgrade.

GIWRI should support this without collecting unnecessary identifying hardware/network data.

The default model uses a **stable UUIDv7 executor identity** generated by the GIWRI installation or execution environment, for example:

```text
ExecutorInstanceId = UUIDv7 generated once for the executor identity
```

This identity is pseudonymous. It need not encode IP address, MAC address, motherboard serial number, disk serial, hostname, user account, or other real-world identifier.

Because project state is decentralized and copyable, executor identity should not simply live inside cloneable project state in a way that causes a copied project to make two machines appear to be the same executor. It belongs to machine/executor-local GIWRI state and is referenced by project observations.

A user- or administrator-provided human-readable label may coexist with the opaque identity, for example `alex-laptop`, `render-cluster`, or `jim-workstation`, but such labels are metadata rather than identity and may change.

## Coarse environment profile

The executor identity says *which pseudonymous executor produced the observation*. A separate coarse profile says *what kind of execution environment it was*.

Useful fields may include, where available and relevant:

- operating-system family and coarse version;
- CPU architecture;
- CPU model or performance class at an appropriate granularity;
- accelerator/GPU model and count;
- memory capacity bucket rather than exact DIMM/serial inventory;
- container/VM/native execution class;
- scheduler/executor class for clusters;
- GIWRI version and relevant runtime/tool versions.

The goal is enough context for debugging and performance cohorting without building a hardware inventory or surveillance identifier.

GIWRI should not retain by default:

- IP addresses;
- MAC addresses;
- hardware serial numbers;
- disk serial numbers;
- motherboard serial numbers;
- raw machine IDs;
- unrelated usernames, hostnames, or network topology.

### The coarse profile is not the payload's process environment

Two things called "environment" meet here and must not be conflated. The coarse profile above describes *the executor*: what kind of machine and installation produced an observation, retained as an analysis dimension at deliberately blunt granularity.

A Waking's **effective process environment** is a different fact and belongs to the execution envelope rather than to cohorting. It is explicitly constructed rather than inherited: the payload receives what the pinned Runtime definition's `env` and the provider's own contribution compose to, and nothing more. Its non-secret values are already durable in those two places, so what only the live executor knew is *which source supplied each name* — and that, per-name, is what the Waking body retains.

Values are deliberately absent from that provenance, which is the same rule this document has always applied to the host side, arriving at it from the other direction: a retained plaintext environment value might carry a credential, and an indiscriminate environment dump is exactly the surveillance-shaped capture the coarse profile exists to avoid. A secret's *identity* and *delivery form* are provenance; a secret's value is never retained anywhere.

## Hardware-derived continuity is opt-in

A plain one-way hash of a motherboard serial or similar identifier is not a strong privacy boundary. Hardware identifiers may come from small or structured spaces, and an unsalted hash also becomes a stable cross-project tracking identifier.

If a user or organization has a real need to recognize the same physical machine across reinstallations, GIWRI may later support an **explicit opt-in scoped fingerprint**, preferably derived with a keyed construction such as HMAC and scoped to a project or organization.

The raw hardware identifier must not be persisted in project history merely to support this feature.

This is distinct from the default executor identity and should not be required for ordinary performance analysis.

## Cluster and ephemeral executors

A remote cluster should not necessarily create one stable identity per physical node forever. Depending on the analysis goal, useful identities may include:

- executor installation identity;
- logical pool/partition identity;
- ephemeral worker identity;
- coarse node profile;
- scheduler/job context.

GIWRI should preserve these as separate dimensions where supplied rather than forcing one overloaded `host_id` to mean machine, worker process, cluster, and ownership simultaneously.

This also lets analysts ask either:

```text
stats for this specific executor
stats for this cluster/pool
stats for all machines with this hardware profile
stats for Jim's experiment cohort
```

without encoding those concepts into the graph-instance UUID.

## Stable mnemonic renderings for author-facing identities

Opaque UUIDs and content hashes are excellent canonical identities and poor things for humans to compare repeatedly. GIWRI should provide deterministic human-facing mnemonic renderings for appropriate IDs and hash prefixes while keeping the underlying opaque identity authoritative.

A suitable default shape is a three-word phrase with deliberately necromantic/goblin vocabulary and a consistent grammatical form, for example:

```text
levitating-badger-mausoleum
binding-goblin-femur
haunting-servitor-ossuary
raising-raven-reliquary
```

The tentative grammar is:

```text
verb-agentic_entity-object
```

The vocabulary should be funny enough to be memorable but constrained enough that phrases remain easy to read aloud, search, and compare in logs. The exact word lists are an interface detail rather than execution semantics.

### Mnemonics are renderings, not identities

The phrase must be derived deterministically from the canonical identity and must never replace it in persisted references.

Conceptually:

```text
canonical identity
    -> versioned deterministic mnemonic renderer
    -> levitating-badger-mausoleum
```

For a UUID such as `GraphInstanceId`, the renderer should mix/hash the complete UUID with a domain separator before selecting words rather than naively consuming only the UUID's leading bits. UUIDv7 deliberately places time information at the front; directly mapping that prefix would cause runs created near one another to receive unnecessarily correlated mnemonic names.

For content hashes or other already-uniform digests, selected digest bits may be mapped directly provided the mapping is domain-separated where different identity namespaces could otherwise be confused.

### Stable dictionaries are part of the display contract

Word dictionaries and their indexing order must be versioned and effectively immutable once released. Adding or reordering words in an existing dictionary version must not rename historical objects.

A future vocabulary can introduce a new renderer version while old phrases remain reproducible from their original version.

The mnemonic representation should therefore carry or imply a renderer version when persisted outside ephemeral terminal output.

### Collision handling

Three words are a mnemonic prefix, not a proof of uniqueness. With three independent 1,024-entry dictionaries, the display space contains roughly one billion combinations (30 bits), which is useful for human comparison but not sufficient to replace a globally unique ID at large scale.

GIWRI should resolve ambiguity contextually rather than pretending the phrase is collision-free. For example:

```text
levitating-badger-mausoleum
levitating-badger-mausoleum-7c4e
```

or expand the mnemonic with another deterministic word when a selected scope contains a collision.

Commands should always accept the canonical opaque ID and may accept an unambiguous mnemonic within a well-defined scope. Error messages should surface the canonical prefix when ambiguity matters.

### Appropriate uses

Mnemonic renderings are especially useful for:

- executor/machine fingerprints;
- graph-instance IDs in interactive inspection;
- definition revision or content-hash prefixes;
- experiment/treatment IDs;
- branch or temporary comparison labels where the canonical identity is still retained.

A machine could therefore be represented in ordinary output as:

```text
executor: levitating-badger-mausoleum (0199...)
```

while raw JSON/NDJSON and stored provenance continue to carry the canonical identity.

The design goal is the same as a short hash prefix: reduce human comparison errors without creating a second identity system.

> **The bones keep their numbers. Humans get memorable epitaphs.**

## Decentralized merge invariant

Graph-instance and observation identities must remain unchanged when project histories are copied or merged.

A copied run is the same run. An independently started run is a different run, even when its fingerprint is identical.

Therefore:

```text
same GraphInstanceId observed on two replicas
    -> replicated history; merge idempotently

different GraphInstanceIds + same run fingerprint
    -> independent comparable observations
```

This is the basis for merging long-term statistics across machines without double-counting copied evidence.

Time-sortable IDs may make large merges more efficient by improving ordered-index locality and narrowing candidate ranges, but merge correctness still comes from stable identity and set-union semantics. A high-water mark or time range alone must never be treated as proof that all older objects are already shared between replicas.

## Design posture

The durable model should preserve three independent questions:

1. **Identity:** which exact execution was this?
2. **Comparability:** which semantic workflow/input/policy context did it use?
3. **Environment/cohort:** where and under what coarse execution conditions did it run?

Keeping those orthogonal avoids turning a single opaque hash into an overloaded identity, cache key, machine fingerprint, statistical cohort, and provenance record.

> **Unique runs should be easy to distinguish. Comparable runs should be easy to group. Machines should be distinguishable without being needlessly identifiable.**

# GIWRI Implementation Roadmap

This is copied from Section 21 of the canonical Draft 0.9 technical specification.

## 21. Implementation roadmap and release boundaries

The roadmap distinguishes **semantic commitments that must be reserved early** from **features that must actually exist in minimal V1**. A later feature should not force a redesign of persisted identity, authority, storage, or lifecycle boundaries, but V1 should not become a miniature distributed agent platform merely to reserve those concepts.

### Minimal V1 release boundary

A minimal useful V1 proves the core thesis: **generic shell actions connected by a declared graph can execute incrementally against immutable/private state with inspectable causality and safe storage boundaries.**

V1 must include:

- static acyclic artifact graph and stable identities;
- generic local shell actions and a small set of deterministic convenience actions;
- `read` / `edit` / `output` / `scratch` / `effect` semantics;
- per-activation private execution views;
- immutable local CAS/Merkle directory representation with logical identity separated from physical representation;
- authoritative CAS/admin namespaces inaccessible and ungrantable to workflow actions;
- transactional successful output publication and safe interruption recovery;
- exact-reuse semantics for controlled actions plus explicit `reuse=never`;
- deterministic plan/provenance/event records and `--why` explanations;
- basic resource/concurrency ceilings;
- basic dedicated reclamation commands (`plan`, cache eviction, unreachable collection) separated from workflows;
- schema/record fields that can later describe cleanup residue, richer resources, gates/escalation, attention, and storage representations without redefining core identities.

V1 explicitly does **not** require cyclic workflow control, graph composition, human gates, escalation, Bell Tower external delivery, a daemon, core-dump capture, sophisticated residue enforcement, large-object content-defined chunking, remote CAS, lineage-aware statistical analysis, Woundkeeping decay scheduling, or Necropolis-specific workflow roles.

### Milestone 0: skeleton, identities, and reserved authority boundaries

- Create workspace and crates.
- Implement canonical ID/path types and serialization.
- Reserve graph-definition, graph-instance, activation, gate/attention, and storage identity namespaces where needed without implementing all later features.
- Define engine-private versus delegable authority classes.
- Reject workflow bindings into CAS/admin/provenance/reclamation namespaces.
- Add structured errors and deterministic machine envelopes.

### Milestone 1: static graph and canonical identity

- Implement artifact/task model, validation, artifact-derived edges, and order-only edges.
- Implement canonical graph/config hashing and deterministic planning.
- Add output conflict and chant-circle diagnostics.
- Implement `validate`, `inspect`, and `scheme --why`.

### Milestone 2: V1 transactional shell execution and private state

- Freeze/import source state as immutable trees rather than mutating the live checkout by default.
- Implement the first execution-view backend and `read` / `edit` / `output` / `scratch` / `effect` bindings.
- Ensure sibling edits from one parent use isolated descendants.
- Implement generic shell actions with `reuse=never` safe default.
- Implement task attempts, scratch cleanup, transactional publication, and interruption recovery.
- Record basic cleanup outcome fields even before rich residue enforcement exists.
- Add JSON/NDJSON output and `awaken`.

### Milestone 3: V1 content-addressed reuse, provenance, and basic reclamation

- Add local CAS and Merkle-style directory/state trees.
- Keep logical content identity independent of whole-file/chunk physical representation.
- Implement exact reuse for controlled contracts and committed task records.
- Add deterministic event log and typed provenance.
- Add storage telemetry for logical versus physical bytes.
- Implement `giwri reclaim plan`, simple cache eviction, and unreachable-object collection through engine-only administrative APIs.
- Ensure `stash` inspection cannot mutate historical retention.
- Add differential clean/incremental and reclamation-root safety fixtures.

**A release after Milestone 3 is the minimal V1 target.** Everything below is valuable, but should not block proving the core architecture.

### Milestone 4: fault engine

- Implement fault registry/manifests and fixture-safe fault families.
- Add inject/revert/campaign commands.
- Test blast-radius controls, reversion, and reproducibility.
- Keep invalidation, reclamation, and destructive fault authority separate.

### Milestone 5: large-object/storage hardening and substantial workloads

- Add whole-file/chunk storage descriptors if not already active.
- Implement and benchmark content-defined large-object chunking before high-volume 3D/simulation adoption.
- Add compression/storage-tier experiments and remote-CAS interface work as justified.
- Exercise the system on substantial deterministic and 3D/asset-generation workloads.
- Begin cohort-aware historical duration/resource/reuse telemetry.

### Milestone 6: lifecycle hardening

- Add activation resource/residue ledgers and stronger quiescence checks.
- Add process-group/cgroup/Job-Object cleanup where practical.
- Add configurable crash-evidence capture with core dumps disabled by default.
- Add quarantine/revocation/tombstone semantics where operational evidence justifies them.
- Add richer reclamation/eviction policy using observed recomputation/storage economics.

### Milestone 7: graph/loop control, composition, and human gates

- Add declarative workflow-control graph above the artifact DAG.
- Add conditional edges, bounded revenance, stop predicates, and hard budgets.
- Add fan-out/gather/reduce and reusable graph components while retaining global scheduler/provenance visibility.
- Add durable manual gates/Vigils, `pending`, `review`, and `resume`.
- Add capability attenuation across nested scopes.
- Add the generic escalation-request primitive; escalation requests may route to gates but never grant themselves authority.

### Milestone 8: Bell Tower attention and optional daemon infrastructure

- Add durable attention-event/outbox model distinct from event history and gate state.
- Add deduplication/correlation/severity policy and terminal inspection first.
- Define a tiny pluggable delivery-sink interface with idempotent retries.
- Add external adapters only when maintainable; no adapter is required for correctness.
- Experiment with an optional daemon for outbox delivery/waiting/scheduled work without moving semantic ownership out of the core library.

### Milestone 9: Necropolis workflows and self-hosting integration

- Implement the generic capabilities needed by Necropolis workflows; do not add Necropolis-specific node roles to GIWRI.
- Let the Necropolis repository define reconstruction, scoring/evaluation, Woundkeeping, selection, review, and treatment/control graph definitions from ordinary primitives.
- Run GIWRI control and treatment histories through those external workflow definitions.
- Preserve generic lineage/provenance sufficient for Necropolis to perform lineage-aware statistics and decay-aware Woundkeeping analysis.

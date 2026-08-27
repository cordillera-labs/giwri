# Deferred Work

Tracks explicitly deferred implementation and surface work. Accepted architecture belongs in the normative documents; this file should not preserve superseded design questions as if they were still open.

<!-- Format:
## [Short description]
- **Deferred from:** [source document or PR]
- **What remains:** [implementation or surface work]
- **Why deferred:** [reason]
- **Status:** Pending | Completed | Cancelled
-->

## Declared opt-in for order-sensitive expansion populations (2026-08-25)
- **Deferred from:** `docs/gather-population-record-encoding.md` item 7.
- **What remains:** If a real workflow requires order itself to be semantic population content, add an explicit authored opt-in such as `ordered: true` and version the population encoding accordingly. V1 keeps source ordinal out of ordinary population identity; authors can carry an index inside the mapped item when order matters.
- **Why deferred:** No concrete workflow currently requires a dedicated order-sensitive population mode.
- **Status:** Pending

## History authority implementation migration (2026-08-25; reconciled 2026-08-27)
- **Deferred from:** PR #16 and the accepted history documents, especially `docs/history-identity-vocabulary.md`, `docs/history-authority-record-shape-sketch.md`, and `docs/history-persistence-freeze-reconciliation.md`.
- **Architecture decision:** The durable Ritual-history model is settled around `Grimoire`, `RitualRevision`, `TetherResolution`, `Bloodline`, `BloodlineAdvance`, and `GrimoireDerivation`. Scion is derived from Bloodline advancement history rather than stored as a mutable head. Canonical immutable record bodies live in the logical CAS; authoritative `RecordId -> ContentDigest` admission belongs to `RecordRegistry`.
- **What remains:** Replace the transitional M1 history implementation without changing the accepted model:
  - `WorkflowLineageId` -> `GrimoireId`;
  - `DefinitionRevision` / `DefinitionRevisionId` -> `RitualRevision` / `RitualRevisionId`;
  - remove `RegisteredRitual.head` as an authority mechanism rather than renaming it to Scion;
  - replace `BindingStatus::Bound/Unbound` with the accepted `Root | Parents | Unresolved` ancestry representation plus additive `TetherResolution` observations;
  - persist Bloodlines and sparse `BloodlineAdvance` observations;
  - persist `GrimoireDerivation` for the V1 cross-Grimoire fork case;
  - enforce strict intra-Grimoire RitualRevision ancestry through the shared trusted validation path;
  - bind projects through authoritative `GrimoireId` / default `BloodlineId` references in ordinary project configuration;
  - move canonical history record bodies into the ordinary logical CAS and register them through the backend-neutral `RecordRegistry`.
- **CLI/API surface:** The current `giwri ritual {track,status,record,snapshot,import,verify}` surface remains transitional. Exact Grimoire/Bloodline-oriented CLI spelling should be decided after the accepted authority split is implemented and exercised.
- **Why deferred:** PR #16 intentionally proved the M1 history invariants with a smaller file-backed substrate before the final authority and storage seams were settled.
- **Completed by:** M2 slice S7. `giwri-lore` is now a domain facade over `giwri-history`; every listed item above landed, `RegisteredRitual.head` and the store-wide `mutation.lock` are gone, the `.giwri/lore/` JSON topology survives only as the one-way `legacy_import`, and `WorkflowLineageId` / `DefinitionRevisionId` were removed from `giwri-core`. The `TetherResolution` authoring surface and the cross-Grimoire fork operation remain deferred under their own entries below: S7 implements and exercises their storage, validation, and derived queries, but adds no CLI or facade operation that records one.
- **Status:** Completed

## Removal of the retired M1 layout importer (2026-08-27)
- **Deferred from:** M2 slice S7; plan in `agent-plans/2026-08-27-m2-s7-lore-history-migration.md`.
- **Architecture decision:** `.giwri/lore/{revisions,rituals,snapshots}` is not part of durable semantic identity. Nothing writes it. `crates/giwri-lore/src/legacy_import.rs` reads it once and records an equivalent history through the ordinary substrate, deriving every identity it creates from the retired layout so two replicas importing one past converge instead of minting two histories for it.
- **What remains:** Delete `legacy_import.rs`, the `giwri ritual migrate` command, and the legacy branches of `LoreErrorKind` (`LegacyStoreAbsent`, `UnreadableLegacyStore`, `UnexpectedLegacyEntry`, `MalformedLegacyRecord`, `LegacyStorageKeyMismatch`, `MissingLegacyDefinition`, `LegacyDefinitionDigestMismatch`).
- **Trigger:** No pre-M2 project state remains in use. Until then the importer is the only way a project created before M2 keeps its history, and deleting it would strand that history rather than migrating it.
- **Known unrepresentable case:** a retired revision recorded `unbound` while naming parents has no faithful expression. The accepted `Unresolved` ancestry carries no partial parent set by construction, so the importer refuses such a record rather than truncating its parentage into a claim the old record never made. No M1 authoring path produced that shape; only a hand-built or absorbed record could.
- **Status:** Pending

## RecordRegistry and CAS durability conformance (2026-08-27)
- **Deferred from:** `docs/record-registry-semantics.md` and `docs/crash-and-power-loss-durability-contract.md`.
- **Architecture decision:** GIWRI has one logical CAS for immutable content. `RecordRegistry` provides transactional authoritative admission from stable record identity to canonical record-body digest and is not a second immutable byte store. Preserve must become durable before Record may name the preserved content.
- **What remains:** Implement the first portable/local CAS and RecordRegistry adapters and prove the accepted durability behavior with failpoints, abrupt-process termination tests, restart verification, and a reset/power-loss-capable backend validation strategy. Recovery must accept unreachable preserved residue, reject registered authority whose required CAS content is unavailable, and preserve the explicitly defined atomic record groups.
- **Why deferred:** The semantic contract was frozen during PR #16 review; backend implementation and conformance belong to Milestone 2.
- **Completed by:** M2 slices S1, S2, S4, and S5. `giwri-store` carries the logical CAS with a local loose-object adapter and an in-memory adapter behind one `PhysicalObjectStore` conformance suite, the `RecordRegistry` with a durable adapter and an in-memory adapter behind one registry conformance suite, and the failpoint, process-death, and restart-verification matrices. Preserve-before-Record is structural rather than conventional: admission consumes a `Preserved` token constructible nowhere but a completed durable preserve. Recovery accepts unreachable preserved residue and rejects admitted authority whose body is unavailable. The one part not discharged here is device-level power-loss validation of the write barrier itself, which is now its own entry below rather than an unstated gap in this one.
- **Status:** Completed

## Lightweight execution sandboxing (2026-08-26)
- **Deferred from:** Architectural discussion during M1 PR #16 review.
- **Architecture decision:** Workflow execution receives a private materialized execution view and no ambient access to engine-private authority/storage state. GIWRI does not claim to sandbox hostile arbitrary code, but execution-view isolation must mechanically preserve the declared filesystem/effect boundary.
- **What remains:** Implement the initial Linux execution isolation layer for Milestone 2. Candidate primitives already evaluated include Linux namespaces through `nix`, Landlock filesystem restrictions, seccomp filtering, resource limits/cgroup v2, and die-with-parent process behavior. The integration must keep `.giwri` and physical CAS/RecordRegistry administration outside workflow-visible paths, preserve read-only inputs, provide private writable scopes, and make network/effect authority explicit.
- **Why deferred:** M1 had no executable shell/script path. This becomes load-bearing when `giwri-exec` begins running Ritual work.
- **Completed by:** M2 slices S11 (bounded mechanism spike) and S12 (`crates/giwri-sandbox`). The composition is user, mount, PID, IPC, and UTS namespaces, an empty network namespace when authority is denied, a pivoted private root over a tmpfs, an explicit read-only remount pass, `/proc` mounted before the pivot, a minimal `/dev`, a Landlock ruleset at ABI V5, `PR_SET_PDEATHSIG` in both helper stages, and `setrlimit` — all through safe wrappers, with the workspace-wide `unsafe_code = "forbid"` intact. Unavailability is refusal: the startup probe launches a real payload-less sandbox, classifies the failing setup step, and the engine reports `sandbox_unavailable` with the remedy rather than degrading. Three residues are tracked as their own entries below — seccomp and cgroup v2 hardening, the graduated network grant, and the AppArmor host profile — and the unpopulated `setrlimit` ceilings are recorded in `docs/execution-sandbox-isolation.md` under frozen behaviour 7.
- **Status:** Completed

## Intra-Grimoire ancestry verification implementation (2026-08-25; reconciled 2026-08-27)
- **Deferred from:** PR #16 storage-validation review.
- **Architecture decision:** RitualRevision parentage is strictly intra-Grimoire. Cross-Grimoire derivation never appears in `RitualRevision.parents`.
- **What remains:** Enforce the invariant through the same trusted validation primitives used by ordinary access, absorption/replication, and exhaustive verification once explicit `GrimoireId` ownership replaces the transitional lineage representation. A forged cross-Grimoire parent relation must fail closed.
- **Why deferred:** This belongs in the bounded history-model migration rather than as another special case in the transitional M1 file layout.
- **Completed by:** M2 slices S6 and S7. `HistoryClosure::check_asserted_parents` is the single implementation, reached by ordinary recording, by the one-way legacy import, and by exhaustive verification alike; a forged cross-Grimoire parent fails closed through each door.
- **Status:** Completed

## RitualRevision tether-resolution implementation (2026-08-26; reconciled 2026-08-27)
- **Deferred from:** `docs/ritual-revision-tethering-semantics.md` and `docs/history-authority-record-shape-sketch.md`.
- **Architecture decision:** Additive ancestry repair uses `TetherResolution { id, subject, parents, authority }`. It applies only to a RitualRevision intrinsically recorded with unresolved ancestry. Effective parents are the union of intrinsic parents and lawful tether assertions; candidate evidence alone creates no ancestry edge. Same-Grimoire and acyclicity rules apply. No separate tether-reconciliation family is required.
- **Partly landed by:** M2 slices S6 and S7. Storage, validation, the derived tethered/untethered and effective-parent queries, and verification all exist in `crates/giwri-history` (`tether.rs`, `history_validation.rs`, `history_query.rs`) and are exercised through the same trusted path ordinary reads use.
- **What remains:** The **authoring and reconciliation surface** only. No facade or CLI operation records a `TetherResolution` today: the substrate can hold and check one, and nothing can create one. The blocker is the same one holding the history CLI vocabulary — `giwri ritual …` still spells the transitional M1 surface, and adding a tether-authoring verb in the older spelling would double what a later rename has to move.
- **Why deferred:** The record shape and composition law were settled during PR #16; implementation belongs to the history migration, and S7 deliberately drew its boundary at storage rather than authoring.
- **Status:** Pending

## Cross-Grimoire fork and derivation implementation (2026-08-26; reconciled 2026-08-27)
- **Deferred from:** `docs/history-identity-vocabulary.md` and `docs/history-authority-record-shape-sketch.md`.
- **Architecture decision:** V1 cross-Grimoire fork provenance uses `GrimoireDerivation` linking a source RitualRevision to a destination Root RitualRevision. The source and destination belong to different Grimoires. The destination root has no cross-Grimoire parent edge.
- **Partly landed by:** M2 slice S6. The `GrimoireDerivation` record family, its validation, and its derived queries exist in `crates/giwri-history/src/derivation.rs` and are reached by ordinary recording, by the one-way legacy import, and by exhaustive verification alike.
- **What remains:** The **fork operation** and user-facing inspection. Nothing authors a `GrimoireDerivation`, so the cross-Grimoire fork case is representable and unreachable. Exact CLI spelling and richer future derivation/correspondence families remain deferred until usage requires them, and the spelling waits on the same history-vocabulary decision as the tether surface above.
- **Why deferred:** The semantic boundary is settled; the M1 store could not represent it, and S6 landed representation without inventing the operation.
- **Status:** Pending

## Principal and invocation provenance integration (2026-08-26; reconciled 2026-08-27)
- **Deferred from:** `docs/principal-and-invocation-provenance.md`, `docs/observation-timing-semantics.md`, and `docs/history-authority-record-shape-sketch.md`.
- **Architecture decision:** Principal, invocation cause, executor, authorship/source provenance, timing, and optional operation message are independent dimensions. Authority-bearing observations use the accepted common authority context; human-versus-agent identity is never inferred from TTY/process heuristics. Principal selection remains explicit invocation -> session context -> configured default -> unknown.
- **What remains:** Implement stable local principal profiles, invocation/session transport, the accepted authority context on concrete record families, and timing capture. Exact CLI/configuration spelling, stronger authentication mechanisms, and physical index decomposition remain implementation or surface choices rather than architecture blockers.
- **Why deferred:** The semantic model was settled before the final record families existed in code.
- **Status:** Pending

## Operation-message surface integration (2026-08-26)
- **Deferred from:** `docs/operation-message-semantics.md`.
- **Architecture decision:** Authority-bearing observations/effects may carry an optional immutable explanatory message. Messages are annotations on the observation, not semantic mode/policy fields and not part of preserved value identity. Generated messages use ordinary immutable text dataflow and do not ambiently cascade through descendants.
- **What remains:** Choose CLI/API affordances, reasonable UTF-8/size handling, Ritual literal/binding syntax, rendering, and the migration path from transitional M1 `--note` / `provenance_note` fields where appropriate.
- **Why deferred:** These are surface and integration details that do not block the accepted authority model.
- **Status:** Pending

## Shared-machine storage mode (2026-08-27)
- **Deferred from:** `docs/history-authority-record-shape-sketch.md` and `docs/history-persistence-freeze-reconciliation.md`.
- **Architecture decision:** V1 is portable/local. A later optional machine-shared replica/cache may synchronize participating projects and deduplicate physical storage without changing Grimoire identity, RecordRegistry semantics, CAS identity, or project portability.
- **What remains:** Design the machine-local service/database topology, admission and synchronization protocol, shared indexes/cache behavior, and export/materialization boundaries only after the portable/local implementation is working and measured.
- **Why deferred:** It is a deployment optimization, not a V1 semantic requirement.
- **Status:** Pending

## Device-level power-loss durability validation (2026-08-27)
- **Deferred from:** M2 slice S5; full context in `agent-plans/2026-08-27-m2-durability-conformance-report.md` §4.
- **Architecture decision:** `docs/crash-and-power-loss-durability-contract.md` §10 requires process-crash testing *and* a separate conformance strategy capable of validating the durable-write boundary under machine/VM reset or filesystem crash simulation. The two are distinct claims, and the second is not implied by the first.
- **What remains:** Execute tier 3 against both landed adapters on ext4 and btrfs — the `dm-log-writes` replay-and-check procedure, the `dm-flakey` barrier-dropping procedure, and the VM hard-reset sanity check — reusing `CrashProject::recover`, `recovery::verify`, and `RecoveryState::of` unchanged as the per-replay checker. The exact procedure and pass criterion are written out in the report's runbook. Also close the two weak points the fsync analysis names: the unbarriered shard directory created by `create_dir_all`, and the unexamined second `fsync` error return.
- **Why deferred:** Every mechanism capable of dropping or reordering un-flushed writes requires root and a spare block or loop device. The host available for S5 had neither, and no unprivileged substitute produces evidence about power loss rather than the appearance of it.
- **Required environment:** A Linux host with root, `dmsetup`, a spare block device or loop-device backing files, `log-writes`/`replay-log` tooling, and both ext4 and btrfs available; or a VM whose virtual disk can be hard-reset with host-side write caching and no flush passthrough.
- **Until then:** The in-process failpoint matrix and the process-death tests establish crash semantics only. They must never be cited as power-loss evidence: killing a process leaves the page cache intact, so a backend that never issued a barrier would pass every case currently green.
- **Status:** Pending

## Seccomp allowlists and cgroup v2 accounting for Waking isolation (2026-08-27)
- **Deferred from:** M2 slice S12; mechanism evidence in `agent-plans/2026-08-27-m2-sandbox-spike-report.md` §"Does not implement", plan in `agent-plans/2026-08-27-m2-s12-sandbox-implementation.md`.
- **Architecture decision:** `docs/execution-sandbox-isolation.md` names seccomp BPF and cgroup v2 as components of the isolation composition. S12 landed namespaces, the pivoted private root, the read-only remount pass, Landlock, `PR_SET_PDEATHSIG`, and `setrlimit` ceilings. Seccomp and cgroups are optional hardening on top of that contract rather than parts of it: nothing in the execution-view, effect-authority, or storage-integrity guarantees depends on them.
- **What remains:** Choose and land a syscall allowlist posture (deny-by-default, determined empirically as the document already says), and per-Waking cgroup v2 accounting for tighter CPU/memory/IO limits than `setrlimit` can express. Before adopting any seccomp crate, verify its API surface is safe-only at the pinned version by reading the crate source, on the same standard S11 applied to `nix` and `landlock` — the workspace-wide `unsafe_code = "forbid"` must survive.
- **Why deferred:** Both were explicitly out of scope for the S11 spike, so neither has mechanism evidence. Landing them speculatively would add attack-surface policy nobody has measured against real Ritual workloads, and cgroup v2 delegation is a deployment question (systemd scope versus direct cgroupfs) that the engine has no deployment story for yet.
- **Status:** Pending

## Graduated network grant for declared external-effect authority (2026-08-27)
- **Deferred from:** M2 slice S12; measured caveat in `agent-plans/2026-08-27-m2-sandbox-spike-report.md` §5 criterion 5 and §6.5.
- **Architecture decision:** `docs/execution-sandbox-isolation.md` promises network access "only to the extent declared". V1 implements the deny half fully and soundly — denial is an empty network namespace, in which even loopback is unreachable and the failure is an immediate `ENETUNREACH` rather than a timeout — and implements the grant half coarsely: a granted Waking keeps the engine's own network namespace. That is all-or-nothing and does **not** meet the "only to the extent declared" contract. The gap is recorded in the document rather than papered over.
- **What remains:** Design and land a graduated grant. `slirp4netns` or `pasta` attached to a `tuntap` device inside the namespace is the likely mechanism, since it requires no privilege and is the usual choice for unprivileged sandboxes. The alternatives evaluated are a `veth` pair into a filtered bridge, which needs privilege on the host side of the pair or a pre-provisioned bridge, and socket-level filtering once seccomp lands. Whichever is chosen, the declared extent has to become part of the recorded effective execution envelope, not merely an engine-side configuration.
- **Why deferred:** The spike validated the deny half only, and a graduated grant is a separate design item with its own dependency and deployment questions. Shipping a coarse grant that the document described as fine-grained would have been the quiet contract break; naming it is not.
- **Status:** Pending

## GIWRI AppArmor profile for Ubuntu-family hosts (2026-08-27)
- **Deferred from:** M2 slice S12; measured host restriction and profile sketch in `agent-plans/2026-08-27-m2-sandbox-spike-report.md` §§3–4.
- **Architecture decision:** Unavailability is refusal, never degradation, so a host that cannot create an unprivileged user namespace must be diagnosed rather than worked around. `giwri-sandbox` diagnoses it: the probe classifies the failure as `userns_denied` and carries the remedy. Ubuntu 24.04 and later ship `kernel.apparmor_restrict_unprivileged_userns=1`, under which `unshare(CLONE_NEWUSER)` succeeds, AppArmor transitions the caller into the stock `unprivileged_userns` profile that denies every capability, and the identity-map write then fails with `EPERM`. Relaxing the sysctl host-wide is acceptable for a CI runner image and wrong for a workstation, because it lifts the restriction for every process on the machine to benefit one binary.
- **What remains:** Ship and validate a per-binary AppArmor profile attached to the installed `giwri-sandbox-helper` path, modeled on Ubuntu's `bwrap-userns-restrict`, granting `userns`, `capability`, `mount`, `umount`, and `pivot_root`. Two requirements are easy to get wrong and must be validated on a real host with root, neither of which S11 or S12 could do: the profile must grant `ix` on the helper's **own** path, because stage 1 re-executes the same binary and a `bwrap`-style `pix` rule stacking children into a capability-stripped subprofile would break stage 2 at its first `mount`; and the payload must still be stacked into a stripped subprofile so the helper cannot become a general user-namespace-restriction bypass. This also makes the helper's installation path a packaging constraint: AppArmor attaches profiles by path, so a helper resolved out of a build directory or `~/.cargo/bin` cannot be confined.
- **Why deferred:** Loading an AppArmor profile requires root on the host, which neither the S11 spike nor the S12 implementation had. An unvalidated profile shipped as if it were tested would be worse than none, and the sketch is derived from measured `bwrap` behaviour rather than from a profile anybody has loaded.
- **Until then:** On an affected host the engine refuses to run Wakings and reports the remedy; `crates/giwri-sandbox/tests/kernel_isolation.rs` skips the kernel-behaviour criteria with that reason printed and asserts the fail-closed classification instead.
- **Status:** Pending

## Merge and force Publish, and the built-in Publish node (2026-08-27)
- **Deferred from:** M2 slice S17; full context in `agent-plans/2026-08-27-m2-s17-safe-publish.md`.
- **Architecture decision:** `docs/state-transition-and-dataflow-semantics.md` §13 freezes three publication modes. S17 landed §13.1 safe/create-only Publish, which is the one mode that displaces nothing: it creates absent paths, refuses every collision before it writes, and never overwrites or deletes. §13.2 merge and §13.3 force both displace existing destination state and therefore inherit §15's preservation-first obligation — "GIWRI must not irreversibly unlink or overwrite mutable state under its control until the exact displaced state is recoverable through recorded immutable GIWRI content". §17 additionally requires Publish to exist as a dedicated built-in graph node, not only as a standalone operation.
- **What remains:** Three separable pieces. (1) Force Publish: Capture and preserve the destination pre-state, then apply the selected tree over conflicting *managed* paths only — §14 is explicit that destination-only disjoint files outside the managed transition set survive, so Publish must not acquire clean/prune authority implicitly. Reversal by publishing the preserved pre-force tree is part of the contract, not a nicety. (2) Merge Publish: Capture the destination, three-way merge against the expected common base, preserve the merged result and record it *before* any external mutation, and on conflict preserve all three operands while leaving the destination untouched. The file-level merge implementation is deliberately unfrozen and may delegate to mature tooling. (3) The built-in Publish node, which needs the effect-attempt/idempotency/retry state model §18 says this case should inform, rather than a Publish-shaped exception to it. `PublicationMode` in `crates/giwri-exec/src/publish.rs` names only `Safe` today, so each mode arrives as a new variant with its own machinery rather than as a spelling the existing path already accepts.
- **Why deferred:** Displacement is the whole difficulty. Safe Publish needs no preservation staging, no managed-transition set, no base-state selection, and no merge algorithm, which is exactly why it can be one bounded slice; the other two need all four, plus a durable answer to *which* base a destination is expected to be at. Landing them together would have meant designing project-state transition selection inside a slice whose objective was giving M2 a consumable output. The built-in node additionally waits on the graph execution surface it would be a node in.
- **Until then:** `publish_safe` is the only egress path, and it cannot lose data by construction: every creation is exclusive, and a refusal or a lost race is recorded as `refused_collision` or `partial` rather than resolved into a false success. A user who wants a preserved tree over existing files has to move those files themselves, which is the honest state of affairs rather than a silent half-implementation of force.
- **Status:** Pending

## Payload stream capture as retained Waking evidence (2026-08-27)
- **Deferred from:** M2 slice S13; the Waking lifecycle in `crates/giwri-exec/src/waking.rs`.
- **Architecture decision:** `crates/giwri-sandbox/src/spec.rs` states why inheriting the engine's own streams is not offered: "A Waking's output is evidence and has to be captured somewhere an engine can read it back, and an inherited descriptor is additionally an unaudited channel out of the sandbox that no mount topology or Landlock rule governs." `OutputRouting::File` exists for exactly that, and `docs/control-execution-semantics.md` lists "retained failure evidence" among what a `WakingResult` carries.
- **What remains:** Route both payload streams into engine-owned files for each attempt, preserve them as immutable values under terminal persistence policy, and reference them from the `WakingResult`. Two decisions are open and neither should be taken by default: a size ceiling and what happens at it (truncate and say so, or refuse), and whether stream evidence follows the same `EvidenceRetention` seam as harvested filesystem state or a separate one — a failing Waking's diagnostics are the case where retention matters most, and the two are not obviously the same policy.
- **Why deferred:** S13's invariants and tests name slot observation, harvest eligibility, and the atomic terminal group; stream capture is none of those, and adding a retention policy nobody has specified in order to have somewhere to put the bytes would be inventing surface. Both streams are currently `OutputRouting::Discard`, which is honest rather than lossy: nothing claims the output was retained.
- **Until then:** A Waking's terminal evidence is its declared slot candidates and its harvested `edit`/`create` differences. Diagnosing a failure whose only signal was written to stderr requires the workflow to declare a slot for it.
- **Status:** Pending

## Operator reconciliation surface for unsafe-blocked Activations (2026-08-27)
- **Deferred from:** M2 slice S15; plan in `agent-plans/2026-08-27-recovery-and-effective-ambiguous-retry.md`.
- **Architecture decision:** `docs/effect-ambiguity-and-retry-semantics.md` §2 says that when the effective `ambiguous_retry` is `unsafe`, "the Activation remains unresolved until explicit recovery/reconciliation policy or operator action determines how to proceed". S15 landed the recovery half in full: a Waking with no `WakingResult` recovers as `FrontierState::Ambiguous`, the recorded policy decides, `unsafe` refuses automatic replay, and `ExecutionFrontier::blocked` lists every Activation waiting on a person with the provenance of the refusal beside it. What it deliberately did not land is the other half — the operation by which that person decides.
- **What remains:** A surface through which an operator states one of three things about a blocked Activation, each of which is a durable fact rather than a flag: *the prior process did not take effect, replay it* — which authorizes a successor Waking naming the fenced attempt; *the prior process did take effect, treat the Activation as terminal* — which records a terminal disposition with a principal and a cause behind it; or *reconcile against external reality first*, which is an external observation GIWRI can record but not perform. Three things must be settled before any of it is built. (1) The record shape: an operator decision is an attributed historical fact, so it needs `docs/principal-and-invocation-provenance.md`'s principal identity and attribution strength, not an anonymous state change. (2) Whether the existing `DetailCode::AmbiguousRetryUnsafe` — already registered, already mapping to `abandoned` — is what an operator's *give up* decision records, or whether operator abandonment is a distinct code; today nothing writes it, and S15 deliberately did not start. (3) Whether the decision generalizes to the other thing that leaves an Activation waiting on a person, which is a retry budget that has run out.
- **Why deferred:** The decision surface is an authored/operator interface with its own provenance and attribution obligations, and S15's objective was making restart truthful — reading recorded facts and refusing to invent them. Inventing a decision record so that the refusal had somewhere to go would have been exactly the speculative schema the slice's non-goals excluded, and would have frozen the attribution question by accident. Retry budgets and cross-replica reconciliation, which the same surface will have to serve, are separately deferred.
- **Until then:** A blocked Activation is visible, explained, and inert. `ExecutionFrontier::blocked` names it, `ReplayDecision`'s diagnostic states which Waking became ambiguous and that the recorded policy is `unsafe`, and `FrontierState::authorizes_attempt` answers `false` so no scheduler picks it up. Nothing is lost and nothing is decided; an operator who wants to proceed today has no in-engine way to say so.
- **Status:** Pending

## History-domain `why` questions (2026-08-27)
- **Deferred from:** M2 slice S16b; `crates/giwri-cli/src/why_execution_command.rs`.
- **Architecture decision:** S16b landed `why` over recorded *execution* facts — one Waking, one Activation's place on the reconstructed frontier, one input contradiction's whole witness. The history domain has its own equally answerable questions: why one Grimoire's Bloodline selects the revision it does, why a Scion is placed where `docs/ritual-revision-tethering-semantics.md` places it, and why a Chronicle entry attributes an operation to the principal it names.
- **What remains:** The same shape as this slice, over `giwri-history`/`giwri-lore` records: a question per identity, answered from decoded record bodies and the history validation those bodies already support, rendered in the same located-error and `--json` envelope discipline. Nothing about the records blocks it.
- **Why deferred:** The history half of this CLI is mid-revocabulary — `docs/history-identity-vocabulary.md`'s Grimoire/Bloodline/Scion/Chronicle/Quill/Strand names are settled, and the `ritual` command group still spells its surface in the older terms. Adding a second question family in the older spelling would double the surface that later has to be renamed, and choosing the new spelling here alone would leave one binary answering the same domain two ways.
- **Until then:** `giwri ritual status` and `giwri ritual verify` report what the store holds and whether it is sound; neither explains *why* one history fact follows from another.
- **Status:** Pending

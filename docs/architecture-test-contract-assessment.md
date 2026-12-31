# Architecture-test contract assessment

**Status:** current architecture-evidence assessment; not a competing semantic specification  
**Date:** 2026-09-05  
**Purpose:** map GIWRI's load-bearing architecture claims to the kind of executable evidence required to support them, distinguish existing evidence from proxies and gaps, and carry the Reference Ritual architecture-test backlog forward as implementation evolves  
**Normative ownership:** specialist semantic documents continue to define behavior; this document indexes proof obligations and evidence quality

GIWRI already uses **architecture test** in a stronger sense than a static repository lint. The architecture-freeze synthesis says the Reference Ritual fixtures should become executable architecture tests. The fault-injection conformance document likewise treats a not-yet-implemented case as an architecture test when an implementation design that cannot represent the expected behavior would fail the specification.

The repository historically called `scripts/architecture-check.sh` an architecture check even though it enforces a narrow set of mechanically recognizable source/repository rules. That script is renamed to `scripts/rules-check.sh` by the same change that introduces this assessment.

> **Rules mechanically reject forbidden repository shapes. Architecture tests demonstrate that an implementation satisfies architectural behavior.**

---

## 1. Vocabulary

A **repository rule** rejects a mechanically recognizable source/repository shape without interpreting runtime behavior. Examples include forbidden generic module names and prohibited GIWRI persistence terminology. Repository rules are run through `scripts/rules-check.sh` today and are intended to live behind `giwri-dev rules check` later.

A **rule challenge test** proves that a repository rule still recognizes representative valid and forbidden fixtures and emits the expected diagnosis. This is anti-vacuity evidence for the rule. It does not prove a runtime architecture property.

An **architecture claim** is a load-bearing behavior or invariant owned by a normative semantic document. "Contract" in this document means the proof obligation created by that claim; it does not create a second source of semantic truth.

An **architecture conformance test** is executable evidence that an implementation satisfies an architecture claim at the layer where that claim is made. The mechanism depends on the claim.

A **conformance fixture** is one concrete executable scenario that realizes an architecture-test obligation. **Specimen** is preferred where the environment itself is part of the evidence, such as a real Linux kernel, a Nix host, or reset/power-loss-capable storage.

---

## 2. Core proof rule: exercise the layer of the claim

> **An architecture test must exercise the layer at which the architectural claim is made.**

A lower-level proxy may be useful evidence, but it does not discharge a stronger claim merely because both mention the same configuration.

| Architecture claim | Useful proxy | Evidence that actually discharges the claim |
| --- | --- | --- |
| a Waking is bounded by a resource ceiling | the ceiling parses/serializes; `SandboxSpec` contains it | a real payload/process tree is constrained by the actual enforcement mechanism, and retained provenance matches the envelope used |
| Preserve-before-Record survives power loss | process-death failpoint test | reset/power-loss-capable backend validation at the durable-write boundary |
| provider-neutral Runtime semantics | a source scan keeps provider names out of generic APIs | materially different provider shapes satisfy the same generic execution contract |
| mapped membership survives interruption | expansion syntax parses | membership is authoritative before child eligibility and restart reconstructs the same finite population |
| STDIO is immutable-value-only dataflow | output capture code writes bytes | interruption cannot turn partial stream state into workflow state, and downstream input crosses only through finalized immutable values |

Proxy evidence should be recorded as **partial**, not rounded up into conformance.

---

## 3. Evidence classes

The assessment uses evidence classes rather than forcing every claim into one test harness.

| Evidence class | What it proves | Typical mechanism |
| --- | --- | --- |
| **static repository rule** | forbidden source/repository shape is absent and mechanically rejected | `rules-check.sh`, typed lint, challenge fixtures |
| **pure/unit/encoding conformance** | closed vocabulary, deterministic transformation, canonical bytes, local invariant | unit tests, whole-set tests, pinned-byte fixtures |
| **behavioral execution fixture** | runtime behavior for a completed execution path | ordinary Rust integration/conformance tests |
| **restart/recovery/failpoint fixture** | durable facts reconstruct intended state after interruption | failpoints, abrupt process termination, reopen/recovery |
| **real-kernel/mechanism specimen** | an OS-level claim is enforced by the actual kernel mechanism | namespace/Landlock/rlimit/cgroup specimens |
| **cross-adapter/provider conformance** | a generic contract is not secretly one implementation's shape | shared suite over multiple adapters/providers |
| **replica/history divergence fixture** | mergeable/decentralized history semantics survive independent actors | copied histories, sibling continuations, merge/reconciliation scenarios |
| **external-system/durability validation** | a claim depends on reality outside one process/kernel abstraction | reset/power-loss-capable storage, clean-host packaging/security validation |
| **external conformance oracle** | an engine-constructed surface behaves as the standard it claims to present, or withstands the attacks the field already catalogues, judged by a suite this repository did not write | POSIX filesystem suites (pjdfstest, fsstress, fsx), syscall suites (gVisor `test/syscalls`, LTP), introspection probes (amicontained, OCI `runtimetest`), escape catalogues (deepce, CDK, BOtB), and stressors (stress-ng), each run as a payload inside a real Waking; kernel kselftests to qualify the host |
| **representability-only obligation** | not-yet-implemented architecture can express the required outcome without contradiction | executable model/spec fixture where possible; otherwise explicit tracked obligation |

An architecture claim may require more than one class.

---

## 4. Evidence status vocabulary

This assessment separates "a test exists" from "the architecture claim is established."

- **specified** — normative behavior is clear enough to state a proof obligation.
- **representable** — current design/data model can express the required case, but executable implementation may not exist.
- **executable-partial** — executable evidence exists, but it is proxy-only, lacks a required environment, or covers only part of the claim.
- **executable-conforming** — appropriate executable evidence exercises the claim at its stated layer for the supported environment.
- **environment-qualified** — conformance is established only on a named host/backend/environment; that qualification is part of the evidence.
- **open-gap** — required evidence is known to be missing.

These are assessment terms, not a persisted product enum.

---

## 5. Traced architecture-claim inventory

The first version of this document carried an untraced matrix and said so. This
section replaces it with the A0 inventory: every claim now names the normative
section that owns it, the executable evidence that exists today, whether that
evidence exercises the claim's own layer, what challenges it, and what is still
missing.

### 5.1 Index format

The index is deliberately documentation-first. No machine-readable schema, no
generated report, and no aggregate score: the evidence classes below are
heterogeneous on purpose, and a format that could total them would have to
flatten the differences that make them worth distinguishing.

Each entry carries the same seven fields:

```text
Owner        the normative section(s) that define the expected behavior
Evidence     concrete file paths and test names that exist today
Class        evidence class(es) from section 3
Layer        direct  — exercises the layer at which the claim is made
             proxy   — supporting evidence only
Environment  host/backend qualification, or "portable"
Challenge    the anti-vacuity evidence: negative fixture, defect injection,
             alternate adapter, failpoint, or kernel challenge
Gap          what remains unproven, stated rather than rounded away
Status       section 4 vocabulary
Cadence      section 8 policy
```

Test names below are the `fn` names as written; they are the maintained
reference, and a rename that orphans an entry here is a documentation defect.

### 5.2 Semantic opacity of node purpose

- **Owner:** `technical-spec.md` (graph model); `control-execution-semantics.md`.
- **Evidence:** `crates/giwri-engine/src/runtime_realization.rs` —
  `provider_ecosystem_vocabulary_stays_out_of_the_generic_executor`,
  `one_root_filesystem_is_not_the_sandboxs_vocabulary_either`,
  `a_weak_identity_never_establishes_that_two_realizations_are_one`;
  `crates/giwri-engine/src/provider_neutrality_conformance.rs` —
  `equivalent_workloads_run_the_identical_generic_lifecycle_under_both_providers`.
- **Class:** static repository rule (in-crate identifier scan) + behavioral execution fixture.
- **Layer:** direct for the executor's provider vocabulary; proxy for node *purpose*.
- **Environment:** Linux for the behavioral half; portable for the scans.
- **Challenge:** the identifier scans fail on an added provider-ecosystem name;
  `no_layer_infers_that_an_image_and_a_closure_are_one_environment` is the negative.
- **Gap:** no fixture varies authored node *purpose* while holding the engine
  path fixed, because V1 has one executable Summon kind. The claim is
  structurally true and not yet demonstrated by variation.
- **Status:** executable-partial.
- **Cadence:** every PR.

### 5.3 Immutable-value graph dataflow

- **Owner:** `state-transition-and-dataflow-semantics.md`;
  `control-execution-semantics.md` (Activation input resolution).
- **Evidence:** `crates/giwri-engine/src/input_resolution.rs` —
  `disjoint_projections_become_one_resolved_input_set`,
  `overlapping_targets_never_produce_a_resolved_input_set`,
  `a_retry_executes_against_the_recorded_set_not_a_fresh_resolution`,
  `a_binding_only_accepts_the_value_it_declares`,
  `a_value_must_arrive_through_the_source_class_that_can_supply_it`,
  `a_resolved_input_set_body_is_pinned_to_exactly_these_bytes`;
  `crates/giwri-ritual/src/admission_conformance/refused_rituals.rs` —
  `two_inputs_may_not_share_or_nest_a_target`,
  `overlap_is_refused_whatever_alternative_or_optionality_selects`;
  `crates/giwri-engine/src/slot_observation.rs` —
  `a_file_slot_resolves_to_the_canonical_value_of_its_bytes`,
  `a_collection_slot_resolves_to_the_canonical_array_rather_than_its_bytes`;
  `crates/giwri-engine/src/waking.rs` —
  `a_zero_exit_with_an_unsatisfied_slot_is_not_a_resolved_activation`.
- **Class:** behavioral execution fixture + pure/encoding conformance.
- **Layer:** direct.
- **Environment:** Linux for the Waking-side entries; portable for resolution and encoding.
- **Challenge:** the contradiction and witness tests are negatives; the pinned-byte
  tests fail on any silent encoding drift.
- **Gap:** none for command Summons; mapped delivery is covered by 5.11.
- **Status:** executable-conforming, mapped dataflow included.
- **Cadence:** every PR.

### 5.4 Observation is not authority

- **Owner:** `state-transition-and-dataflow-semantics.md` §"Observation is not
  authority"; `technical-spec.md`; `persistence-schema-freeze-requirements.md`.
- **Evidence:** `crates/giwri-engine/src/observation_authority_conformance.rs` (the
  cross-cutting fixture, backlog item 22); and the per-domain evidence it
  composes rather than replaces —
  `crates/giwri-engine/src/slot_observation.rs`
  (`an_unreadable_declared_path_is_infrastructure_rather_than_a_contract_outcome`),
  `crates/giwri-engine/src/waking.rs`
  (`a_real_unreadable_slot_after_a_real_process_is_unobserved_not_invented`,
  `a_real_unreadable_harvest_candidate_after_a_real_process_is_unobserved_not_invented`),
  `crates/giwri-engine/src/harvest.rs` (`scratch_contributes_nothing_however_much_is_written_to_it`),
  `crates/giwri-engine/src/instance_recovery.rs`
  (`a_terminal_disposition_without_a_resolution_has_no_semantic_value`,
  `an_acknowledged_value_that_disappeared_fails_closed`,
  `a_waking_result_that_only_projects_is_refused_rather_than_recovered`),
  `crates/giwri-engine/src/capture.rs` and `crates/giwri-engine/src/publish.rs`
  (`an_interrupted_capture_leaves_residue_rather_than_unsupported_authority`,
  `an_interrupted_publish_leaves_residue_rather_than_unsupported_authority`).
- **Class:** behavioral execution fixture + restart/recovery fixture.
- **Layer:** direct.
- **Environment:** Linux.
- **Challenge:** every entry is a negative: preserved bytes are placed in the
  store and the fixture then requires that no authority follows from them.
- **Gap:** telemetry has no durable family in V1, so the telemetry clause of the
  law is vacuous rather than proven; and resource-limit cause awaits
  `EffectiveResourceCeilings` (5.16).
- **Status:** executable-conforming for preserved bytes, candidate observations,
  and boundary residue; specified for telemetry.
- **Cadence:** every PR.

### 5.5 Launch-phase taxonomy

- **Owner:** `control-execution-semantics.md` §"Launch-phase taxonomy" and
  §"Known non-launch, and why it is not a spawn failure".
- **Evidence:** `crates/giwri-engine/src/launch_taxonomy_conformance.rs` (the
  canonical four-state fixture, backlog item 21); and the per-state evidence it
  composes — `crates/giwri-engine/src/waking.rs`
  (`no_user_process_is_started_when_the_waking_cannot_be_made_authoritative`,
  `a_view_that_cannot_be_staged_produces_no_waking_and_no_process`,
  `an_unresolvable_secret_is_a_known_never_launched_result_with_no_invented_evidence`,
  `a_waking_the_engine_cannot_observe_is_left_ambiguous_rather_than_failed`,
  `every_terminal_class_is_reached_through_a_real_process`),
  `crates/giwri-engine/src/instance_recovery.rs`
  (`an_activation_with_no_waking_and_no_disposition_has_authorized_no_attempt`,
  `a_waking_with_no_result_is_ambiguous_rather_than_failed`),
  `crates/giwri-engine/src/terminal.rs`
  (`a_pre_launch_secret_refusal_records_only_its_closed_reason`).
- **Class:** behavioral execution fixture + restart/recovery fixture.
- **Layer:** direct.
- **Environment:** Linux.
- **Challenge:** the fixture asserts the three states a given case is *not*, so a
  collapse of any two spellings fails it.
- **Gap:** none known for the command-Summon path.
- **Status:** executable-conforming.
- **Cadence:** every PR.

### 5.6 Summon / Activation / Waking separation; retry is not revenance

- **Owner:** `control-execution-semantics.md`; `execution-identity-and-environment.md`.
- **Evidence:** `crates/giwri-engine/src/activation.rs` —
  `each_attempt_mints_its_own_durable_identity`,
  `attempt_coordinates_record_the_relationship_rather_than_a_budget`,
  `a_plan_derives_its_envelope_from_the_pinned_summon`;
  `crates/giwri-engine/src/waking.rs` —
  `two_wakings_of_one_instance_may_name_different_strong_realization_results`,
  `every_attempt_names_the_runtime_resolution_result_it_actually_used`;
  `crates/giwri-engine/src/ambiguous.rs` — `the_successor_follows_the_recorded_attempt_ordinal`;
  `crates/giwri-engine/src/input_resolution.rs` —
  `a_retry_executes_against_the_recorded_set_not_a_fresh_resolution`.
- **Class:** behavioral execution fixture.
- **Layer:** direct for the retry half.
- **Environment:** Linux.
- **Challenge:** identity-collision negatives in `crates/giwri-domain/src/observation.rs`
  (`independent_generation_never_collides`).
- **Additional evidence:** `crates/giwri-cli/tests/boundary_summon_execution.rs` —
  `the_real_binary_runs_bounded_fanout_join_state_and_terminal_accounting`;
  `crates/giwri-engine/src/consumer_admission/tests.rs`,
  `crates/giwri-cli/tests/bounded_review_execution.rs`,
  `crates/giwri-cli/tests/feature_loop_execution.rs`, and
  `crates/giwri-engine/src/instance_recovery/tests.rs` cover consumer-declared
  visit admission, exhaustion, and recurrence lineage across resume.
  **[2026-11-27]** The producer-routed scheduler tests formerly cited here were
  removed with the 0.5.1 surface; see
  [`../agent-plans/2026-11-07-consumer-declared-admission.md`](../agent-plans/2026-11-07-consumer-declared-admission.md) §8.
- **Gap:** none known. Freeze fixture 11, a map inside a loop, is covered by
  `crates/giwri-cli/src/awaken_command/consumer/mapped_tests.rs` —
  `every_visit_has_its_own_membership`.
- **Status:** executable-conforming, mapped recurrence included.
- **Cadence:** every PR.

### 5.7 Exact reuse is substitution, not retry

- **Owner:** `control-execution-semantics.md` (reuse planning);
  `state-transition-and-dataflow-semantics.md`.
- **Evidence:** `crates/giwri-engine/src/waking.rs` —
  `an_eligible_source_resolves_the_activation_without_any_attempt`;
  `crates/giwri-engine/src/reuse_lookup.rs` — eligibility and exact-value
  projection tests;
  `crates/giwri-grammar/src/ritual/tests.rs` —
  `an_explicit_never_reuse_is_preserved_rather_than_collapsed`,
  `a_capture_summon_has_no_authored_way_to_reuse_an_earlier_observation`.
- **Class:** behavioral execution fixture (negative) + authored-surface conformance.
- **Layer:** direct for exact lookup and substitution; composed
  collection reuse is shown with a hit answered through a test hook (5.11).
- **Environment:** Linux.
- **Challenge:** preserve the distinction between substitution and physical
  retry: an exact hit records a `ReuseDecision` and resolves without a `Waking`.
- **Gap:** the standalone exact-hit behavior is implemented and tested. Freeze
  fixtures 8 and 10 are reconciled in §6.1; fixture 9 lacks a composed rerun of
  a stochastic producer.
- **Status:** executable for exact substitution and its mapped composition.
- **Cadence:** every PR.

### 5.8 Preserve-before-Record

- **Owner:** `crash-and-power-loss-durability-contract.md`;
  `storage-and-execution-view-semantics.md`.
- **Evidence:** `crates/giwri-store/src/durability.rs` —
  `boundaries_are_ordered_and_named`, `an_unobserved_store_proceeds_through_every_boundary`,
  `barriers_report_the_place_they_could_not_make_durable`;
  `crates/giwri-store/src/crash_conformance.rs` —
  `every_named_boundary_leaves_a_state_the_contract_permits`,
  `the_matrix_covers_every_boundary_the_contract_names`;
  `crates/giwri-store/tests/process_death.rs` —
  `an_insertion_killed_at_any_boundary_recovers_into_a_valid_state`,
  `a_transaction_killed_at_any_boundary_recovers_whole_or_not_at_all`,
  `a_group_killed_after_its_barrier_survives_and_a_retry_converges`;
  `crates/giwri-store/src/conformance.rs` (the adapter suite and its own
  anti-vacuity cases).
- **Class:** restart/recovery/failpoint fixture + cross-adapter conformance.
- **Layer:** direct for process death; proxy for power loss.
- **Environment:** Linux; the process-death suite re-executes itself as a child
  process and kills it at a named boundary.
- **Challenge:** `crates/giwri-store/src/crash_conformance.rs`'s
  `a_case_that_recovers_the_wrong_state_is_reported_as_a_failure` and
  `crates/giwri-store/src/conformance.rs`'s
  `an_adapter_that_forgets_what_it_acknowledged_fails_the_durability_case` and
  `an_adapter_that_claims_what_it_does_not_do_fails_every_case_it_broke` are
  defect injections against the harness itself.
- **Gap:** device-level power-loss validation. Process termination does not
  exercise the device write cache, and this document does not treat it as if it did.
- **Status:** executable-partial; the device tier is open-gap.
- **Cadence:** every PR for process death; dedicated hardware for power loss.

### 5.9 Runtime provider neutrality

- **Owner:** `runtime-environment-and-secret-semantics.md`.
- **Evidence:** `crates/giwri-engine/src/provider_neutrality_conformance.rs` — all
  four laws, driven through one generic `drive` monomorphized over both adapters;
  `crates/giwri-engine/src/hermetic_conformance.rs` and
  `crates/giwri-engine/src/hermetic_store_conformance.rs` (the two ecosystems'
  own realization suites); `crates/giwri-engine/src/runtime_realization.rs`
  (identifier scans).
- **Class:** cross-adapter/provider conformance + static repository rule.
- **Layer:** direct.
- **Environment:** Linux; both suites run against in-repository hermetic
  fixtures rather than a network registry or a real store daemon.
- **Challenge:** the generic driver contains no provider branch, so a divergence
  between the two shapes makes it fail to compile rather than fail an assertion;
  `the_two_providers_differ_in_exactly_the_provider_native_facts` is the negative.
- **Gap:** two providers is not "any provider". The claim is established against
  the two materially unlike shapes that exist.
- **Status:** environment-qualified executable-conforming.
- **Cadence:** every PR.

### 5.10 Sandbox authority and isolation

- **Owner:** `execution-sandbox-isolation.md`; `waking-host-filesystem-boundary.md`.
- **Evidence:** `crates/giwri-sandbox/tests/kernel_isolation.rs` — criteria 1
  through 10 plus the projection specimens;
  `crates/giwri-sandbox/tests/least_authority_conformance.rs`;
  `crates/giwri-sandbox/tests/network_conformance.rs`;
  `crates/giwri-sandbox/tests/packaged_helper.rs` —
  `a_packaged_installation_isolates_a_real_payload`.
- **Class:** real-kernel/mechanism specimen + external-system validation.
- **Layer:** direct.
- **Environment:** Linux with unprivileged user namespaces, Landlock, and
  seccomp. Criteria that need a kernel probe the host first and print a skip.
- **Challenge:** `kernel_isolation.rs`'s
  `criterion_2_unavailability_is_refusal_rather_than_degradation` and
  `network_conformance.rs`'s
  `denied_networking_cannot_reach_the_endpoint_granted_networking_reached`
  are paired positive/negative specimens; the network suite asserts the
  conformance authority is not trusted by the host, so a leak of host trust fails it.
- **Gap:** SHI-S2 — the real-helper pathname/symlink TOCTOU measurement and its
  descriptor-anchored regression. See backlog item 23. Separately, the skip path
  means an unsupported host reports green for the kernel criteria; section 7
  states why that is a reporting defect rather than evidence. The private
  root's *POSIX* behaviour — what a payload observes of `rename`, `link`,
  `open` flags, and errnos across the tmpfs, read-only, and read-write binds
  under Landlock — has no external conformance oracle; the repository's own
  specimens assert the composition, not the standard. Backlog item 25. Nor
  is the effective syscall and capability surface pinned by anything outside
  this repository, and no catalogue of known container escapes has been run
  against the private root as negative evidence. Backlog items 26 and 27.
- **Status:** environment-qualified executable-conforming, with one open hardening gap and three unmeasured external surfaces.
- **Cadence:** every PR on a capable runner; the packaged-helper specimen needs a clean host.

### 5.11 Mapped membership authoritative before children; Gather completeness

- **Owner:** `control-execution-semantics.md`;
  `gather-population-record-encoding.md`;
  `gather-projection-and-materialization-semantics.md`.
- **Evidence:** the 0.6 validator's Expansion/Gather checks;
  `crates/giwri-engine/src/gather_population/tests.rs` (both worked examples
  byte for byte, and every refusal);
  `crates/giwri-engine/src/mapped_membership.rs` (limit, invalid and repeated
  keys); `crates/giwri-engine/src/consumer_admission/tests/expansion.rs`
  (membership before members, zero members, a Gather after its last member);
  `crates/giwri-cli/src/awaken_command/consumer/mapped_tests.rs` (delivery,
  a failed site, an interruption at every transaction, fail-fast, a site inside
  a loop, replicas resumed apart, per-member reuse, a contradictory record refused);
  `crates/giwri-cli/tests/mapped_expansion_execution.rs` (the real binary).
- **Class:** pure/encoding conformance + behavioral execution fixture + crash injection.
- **Layer:** the claimed layer. The driver, scheduler, and store are the real ones.
- **Environment:** portable for the encoding; Linux for execution.
- **Challenge:** the interruption test cuts the run before every store
  transaction in turn, so a member admitted before its membership, or a
  membership rebuilt from the collection, would differ from the uncut run. Its cut before the Gather rebuilds the same
  population from recorded facts alone, which is the reproducibility the
  population's one-way provenance reference requires.
- **Gap:** payloads in these fixtures run unsandboxed, and an exact-reuse hit is
  answered through a test hook because the bootstrap Runtime never hits by
  itself. Nested expansion is refused.
- **Status:** executable-conforming.
- **Cadence:** every PR.

### 5.12 Ambiguous external effect recovery

- **Owner:** `effect-ambiguity-and-retry-semantics.md`; `effect-authority-semantics.md`.
- **Evidence:** `crates/giwri-engine/src/instance_recovery.rs` — `ar_01` through
  `ar_06`, `the_effective_policy_is_the_recorded_one_and_not_a_recomputed_one`,
  `every_execution_failpoint_leaves_a_frontier_that_agrees_with_the_executor`,
  `provider_ambiguity_is_recovered_separately_from_waking_ambiguity`;
  `crates/giwri-engine/src/ambiguous.rs` —
  `safe_fences_the_ambiguous_attempt_and_names_it_from_the_successor`,
  `unsafe_blocks_automatic_replay_and_says_why`.
- **Class:** restart/recovery fixture + behavioral execution fixture.
- **Layer:** direct.
- **Environment:** Linux.
- **Challenge:** `instance_recovery.rs`'s
  `ar_06_a_missing_result_is_never_converted_into_a_known_failure`
  is the load-bearing negative; the effective-policy test defeats a recomputation
  that would let a definition change rewrite an old attempt's policy.
- **Gap:** no fixture performs a genuinely irreversible external effect, so the
  policy is proven and the consequence is modeled. Freeze fixtures 12 and 13
  additionally need an authored idempotency key, which V1 does not have.
- **Status:** executable-conforming for the policy and recovery layer.
- **Cadence:** every PR.

### 5.13 Divergent continuation; copied versus independent observation identity

- **Owner:** `execution-identity-and-environment.md`; `decentralized-project-state.md`;
  `causal-history-and-convergence-semantics.md`.
- **Evidence:** `crates/giwri-engine/src/instance_recovery.rs` —
  `concurrent_resumes_of_one_frontier_create_sibling_continuations`,
  `truthful_partial_completion_is_preserved_rather_than_rolled_back`;
  `crates/giwri-domain/src/observation.rs` —
  `copied_observations_retain_identity_exactly`,
  `independent_generation_never_collides`,
  `every_reserved_observation_namespace_generates_version_7`;
  `crates/giwri-store/src/record_registry.rs` —
  `identical_bodies_never_merge_two_independently_created_observations`.
- **Class:** replica/history divergence fixture + pure conformance.
- **Layer:** direct.
- **Environment:** Linux for the continuation fixture; portable for identity.
- **Challenge:** the registry test is the negative — two independently created
  observations with byte-identical bodies must stay two facts.
- **Gap:** freeze fixture 17's second half (an *independent comparable execution*
  compared against a copy) has no executable form, because comparison tooling
  across observations does not exist yet.
- **Status:** executable-conforming for the identity law; executable-partial for
  the comparison story.
- **Cadence:** every PR.

### 5.14 Causal partial order and compatible-history convergence

- **Owner:** `causal-history-and-convergence-semantics.md`.
- **Evidence:** `crates/giwri-history/src/history_validation.rs` —
  `one_identity_converges_with_its_own_body_and_refuses_another`,
  `assembly_defers_referents_rather_than_requiring_dependency_order`,
  `advancement_is_ancestry_monotonic_relative_to_its_observed_frontier`,
  `composed_tether_ancestry_stays_acyclic`,
  `direct_authoring_refuses_what_convergence_must_still_represent`,
  `three_replica_history_union_converges_without_inventing_causality`;
  `crates/giwri-history/src/history_query.rs` —
  `effective_parents_compose_every_tether_by_set_union`,
  `rival_advances_are_reported_as_claimants_rather_than_collapsed`;
  `crates/giwri-lore/src/lore_store.rs` —
  `records_reconverge_by_identity_and_refuse_a_divergent_body`,
  `three_copied_lore_replicas_admit_concurrent_descendants_and_reopen`.
- **Class:** replica/history divergence fixture + pure conformance.
- **Layer:** direct for each named property.
- **Environment:** portable.
- **Challenge:** the same-identity/different-body refusals are the integrity
  negative the semantics require.
- **Convergence fixture:** all six three-replica permutations under both binary
  groupings converge to one closure; repeated/reordered admission is idempotent;
  explicit causal descendants and rival claims survive; the same closure has a
  deterministic projection; timestamp and identity-order perturbations do not
  alter causal relationships; and same-identity/different-body input fails as
  `DivergentRecordBody`. The LoreStore fixture repeats copied and concurrent
  admission across isolated stores and verifies the joined destination after
  reopen.
- **Gap:** none for the compatible-history convergence algebra described here.
- **Status:** executable-conforming.
- **Cadence:** every PR.

### 5.15 STDIO crosses graph boundaries only through immutable values

- **Owner:** `state-transition-and-dataflow-semantics.md` §3.1;
  `control-execution-semantics.md`.
- **Evidence:** owned by the STDIO immutable-value plan
  (`agent-plans/2026-09-05-stdio-immutable-value-adapters.md`), which is
  implementing this row concurrently with this audit.
- **Class:** behavioral execution fixture + restart/recovery fixture.
- **Layer:** direct.
- **Environment:** Linux.
- **Challenge:** backlog item 18's negative architecture fixture — no live
  inter-Waking pipe or channel edge exists.
- **Gap:** tracked by that plan, not by this one.
- **Status:** open-gap at the time of this audit; see backlog item 18.
- **Cadence:** every PR once implemented.

### 5.16 Every Waking is bounded work

- **Owner:** `waking-resource-ceiling-semantics.md`; `control-execution-semantics.md`.
- **Evidence:** `crates/giwri-engine/src/activation.rs` —
  `an_undeclared_runtime_leaves_a_recorded_effective_ceiling_rather_than_none`
  (the finite default) and `a_plan_derives_its_envelope_from_the_pinned_summon`;
  `crates/giwri-sandbox/src/supervision.rs` —
  `a_ceiling_kills_the_whole_process_group_including_what_it_forked_away`,
  `a_child_that_starts_but_never_reads_is_bounded_by_its_ceiling`,
  `a_ceiling_preserves_whatever_was_captured_before_it`;
  `crates/giwri-sandbox/src/spec.rs` — `a_ceiling_that_cannot_be_enforced_is_refused`;
  `crates/giwri-sandbox/tests/kernel_isolation.rs` —
  `criterion_8_a_ceiling_is_reported_as_a_timeout_rather_than_a_signal`;
  `crates/giwri-sandbox/src/capture.rs` (the bounded reader that enforces each
  stream's ceiling); and the R0 mechanism suite
  `crates/giwri-sandbox/tests/resource_ceiling_mechanisms.rs` — thirteen cases
  measuring what each candidate ceiling bounds, its terminal behaviour, and its
  descendant reach, including
  `the_unsandboxed_backend_ignores_every_ceiling_it_is_given` and
  `wall_clock_on_the_group_backend_does_not_reach_a_session_escapee`.
  **[Added 2026-09-06]** `crates/giwri-engine/src/resource_ceilings.rs` — the
  closed vocabulary as one value with one encoder, its whole-set test, its
  closed member-name assertion, and the backend conversion carrying exactly the
  one admitted `setrlimit` slot; `crates/giwri-engine/src/waking.rs` —
  `two_wakings_of_one_activation_carry_byte_identical_effective_ceilings`
  (retry, and reconstruction from the record rather than from this build's
  constants), `the_specification_carries_exactly_the_ceilings_the_envelope_records`
  and `a_configured_ceiling_an_observed_use_and_the_payloads_prose_stay_three_things`;
  `crates/giwri-engine/src/reuse_key.rs` — `every_envelope_member_moves_the_key`,
  per dimension, and `a_constant_engine_ceiling_costs_no_substitution`;
  `crates/giwri-engine/src/reuse_lookup.rs` —
  `an_unsandboxed_consumer_shares_no_contract_with_a_sandboxed_source`;
  `crates/giwri-engine/src/terminal.rs` —
  `a_typed_resource_limit_code_exists_only_where_the_backend_can_establish_the_cause`
  and `a_refusal_to_establish_a_ceiling_is_not_a_payload_failure`;
  `crates/giwri-grammar/src/ritual/tests.rs` —
  `the_authored_surface_admits_no_resource_table_beyond_timeout_and_the_slot_limit`;
  and `crates/giwri-sandbox/tests/kernel_isolation.rs` —
  `criterion_4_the_engine_provided_scratch_surface_is_the_named_directory`
  and `criterion_4_the_engine_policy_hardening_is_what_the_payload_observes`;
  and `crates/giwri-engine/tests/disk_backed_scratch.rs` (the scratch
  watchdog, end to end, since 2026-12-03).
- **Class:** real-kernel/mechanism specimen + behavioral execution fixture.
- **Layer:** direct for wall clock, for engine-owned STDIO capture, and for the
  R0 mechanism measurements.
- **Environment:** Linux; per dimension, section 7.
- **Challenge:** `spec.rs`'s `a_ceiling_that_cannot_be_enforced_is_refused` is
  the fail-closed negative; the process-group test defeats an implementation that
  bounds only the direct child; and the R0 suite is adversarial by construction —
  each case is written to defeat the *stronger* claim its dimension invites, so a
  per-process mechanism cannot pass as a per-Waking one.
- **Gap:** **[Narrowed 2026-09-06]** `EffectiveResourceCeilings` now exists as
  one value with one encoder on the Waking's envelope, carrying the whole closed
  vocabulary; the engine-provided scratch surface is bounded by mount options
  the helper verifies and refuses on. Two writable surfaces remain unbounded and
  are named rather than counted as discharged: a host-backed writable scope is a
  bind mount onto a real filesystem and takes no mount option, and the
  engine-owned capture spill is bounded per Waking only by the two stream
  ceilings, whose `ByteLimit` has no upper bound until an operator maximum
  exists. Whether a footprint breach is attributable to the ceiling is
  unmeasured, so it carries no typed detail. And layer 2 of
  `waking-resource-ceiling-semantics.md` §4 — the finite default an omitted
  authoring resolves from — is still a build constant rather than a pinned
  execution policy: `DEFAULT_CEILING`, `DEFAULT_CAPTURE_LIMIT`, and the
  writable-scratch pair `DEFAULT_SCRATCH_BYTES`/`DEFAULT_SCRATCH_ENTRIES`, and
  since 2026-12-31 the `DEFAULT_SHARED_MEMORY_BYTES`/`DEFAULT_SHARED_MEMORY_ENTRIES`
  pair, all behind the one resolver seam in `crates/giwri-engine/src/resource_ceilings.rs`.
  The effective value each produces is recorded on every envelope, so no later
  binary's constants are needed to explain a history; what stays open is §11
  item 3, that the default come from a pinned policy an executor cannot
  silently re-supply on resume. That is
  `agent-plans/2026-09-06-pinned-execution-resource-policy.md`, Not Started,
  split out of the ceilings plan and sequenced behind the instance-level record
  and resume path it needs. Section 6.3 records the A5 review.
  Every ceiling specimen so far uses a cooperative payload; none has been held
  against a hostile one. Backlog item 28.
- **Status:** executable-partial.
- **Cadence:** every PR for wall clock, engine-owned STDIO capture, the recorded
  ceilings and their reuse-key consequences, and the R0 mechanism suite's
  unprivileged cases; the bounded-scratch and `/dev`-narrowing specimens on a
  host that grants namespaces (section 7).

### 5.17 Boundary Capture/Publish operations do not mint Wakings

- **Owner:** `boundary-summon-semantics.md`;
  `boundary-summon-expansion-template-decision.md`.
- **Evidence:** `crates/giwri-engine/src/capture.rs` (23 cases, including
  `a_standalone_capture_preserves_its_content_and_records_one_observation`,
  `an_interrupted_capture_leaves_residue_rather_than_unsupported_authority`,
  `a_refined_capture_whose_root_pathname_was_swapped_is_refused_rather_than_recorded`);
  `crates/giwri-engine/src/publish.rs` (the safe, displacing, merge, and settlement
  families, including `only_an_invoked_publish_creates_a_publish_attempt`,
  `a_refusal_after_the_first_creation_is_a_truthful_partial`,
  `force_preserves_the_whole_destination_before_it_replaces_anything`);
  `crates/giwri-engine/src/boundary_failure.rs` (the recorded-crossing vocabulary
  and its refusals); `crates/giwri-engine/src/instance_recovery.rs` —
  `a_completed_boundary_capture_is_resolved_by_its_own_observation`,
  `every_unresolved_boundary_terminal_round_trips_without_a_waking`,
  `a_capture_with_no_boundary_cause_belongs_to_no_activation`; and the
  end-to-end `crates/giwri-cli/tests/boundary_summon_execution.rs` —
  `the_boundary_example_runs_admission_capture_reobserve_vigil_and_publish`.
- **Class:** behavioral execution fixture + restart/recovery fixture.
- **Layer:** direct.
- **Environment:** Linux; the publish family exercises real filesystem races
  and ownership, and skips the cases the host cannot stage.
- **Challenge:** the pathname-swap and descent-race cases are adversarial
  injections; `instance_recovery.rs`'s
  `every_unresolved_boundary_terminal_round_trips_without_a_waking`
  is the no-Waking negative.
- **Gap:** an ambiguous Publish that the host leaves genuinely undecidable is
  modeled through the recorded residue rather than produced by a real
  power interruption.
- **Status:** executable-conforming. This supersedes the first version's
  "representable / planned" label, which predated the boundary execution work landing.
- **Cadence:** every PR.

### 5.18 Composition is flattening (DB-04, DB-INV-05)

- **Owner:** `definition-bundling-and-continuation-semantics.md` (DB-INV-05,
  DB-04); `ritual-composition-and-alcoves.md`.
- **Evidence:** `crates/giwri-ritual/src/composition/tests.rs` —
  `the_composed_example_flattens_to_its_inline_twin` (the regression oracle);
  `crates/giwri-cli/tests/composed_feature_loop_execution.rs` —
  `the_composed_run_records_schema_three_and_the_inline_twins_trace` (the
  independent evidence: the composed parent and its hand-written inline twin
  record the same visits) and the `a_resume_continues_under_the_pinned_texts_*`
  family; `crates/giwri-engine/src/local_cas_reclamation/tests.rs` —
  `a_composed_configuration_keeps_its_pinned_fill_texts_reachable`.
- **Class:** behavioral execution fixture + restart/recovery fixture.
- **Layer:** direct.
- **Environment:** Linux, the local Runtime, unsandboxed.
- **Challenge:** resume after the fill file is edited, deleted, or rebound.
- **Gap:** the oracle encodes the composer's spelling choices; only the trace
  equivalence is independent of them.
- **Status:** executable-conforming.
- **Cadence:** every PR.

---

## 6. Reference Ritual fixture reconciliation

The architecture-freeze synthesis named 17 fixtures. This section is the A1
reconciliation: the original numbering is preserved as provenance, each fixture
is mapped to the normative document that now owns its expected outcome, and each
is marked as already-satisfied under another name, genuinely missing, or
superseded by a later normative decision. The freeze artifact itself is left
alone; nothing here rewrites it.

### 6.1 The 17 freeze fixtures

| # | Fixture | Owner today | Reconciliation |
| --- | --- | --- | --- |
| 1 | adaptive finite map from runtime collection | `control-execution-semantics.md`, `gather-projection-and-materialization-semantics.md` | **satisfied under another name** — `crates/giwri-cli/tests/mapped_expansion_execution.rs`'s `a_population_is_fanned_out_gathered_and_triaged` |
| 2 | stable-key map with reorder and duplicate content | `gather-population-record-encoding.md` | **satisfied under another name** — `crates/giwri-engine/src/gather_population/tests.rs` fixes order independence and keeps equal items under different keys apart, and `crates/giwri-engine/src/mapped_membership.rs`'s `every_element_is_one_member_in_source_order` fixes the membership |
| 3 | hybrid semantic + deterministic decomposition | `control-execution-semantics.md` | **missing** — the runtime maps any preserved collection, whoever produced it, but no fixture composes a hybrid producer |
| 4 | scoped visibility miss | `state-transition-and-dataflow-semantics.md`, `waking-host-filesystem-boundary.md` | **satisfied under another name** — `crates/giwri-engine/src/harvest.rs`'s `a_nested_read_subpath_is_not_observed_as_a_product` and `crates/giwri-sandbox/tests/kernel_isolation.rs`'s `criterion_3_the_payload_sees_only_its_execution_view` |
| 5 | partial mapped contract failure | `control-execution-semantics.md` | **satisfied under another name** — `crates/giwri-cli/src/awaken_command/consumer/mapped_tests.rs`'s `a_population_is_expanded_run_gathered_and_delivered`, whose population holds a failed member |
| 6 | map + interruption + resume | `control-execution-semantics.md` | **satisfied under another name** — `mapped_tests.rs`'s `every_cut_resumes_to_the_same_population` |
| 7 | expansion crash matrix around collection and membership record | `control-execution-semantics.md`, `gather-population-record-encoding.md` | **satisfied under another name** — `mapped_tests.rs`'s `every_cut_resumes_to_the_same_population`, which cuts before every store transaction, the membership's included |
| 8 | deterministic collection producer exact reuse | `control-execution-semantics.md` | **satisfied through a test hook** — `mapped_tests.rs`'s `a_producer_and_one_member_are_reused_beside_a_member_that_runs`; the hit itself is covered by `waking.rs::an_eligible_source_resolves_the_activation_without_any_attempt` |
| 9 | stochastic collection producer fresh rerun | `control-execution-semantics.md` | **partly satisfied** — `mapped_tests.rs`'s `every_visit_has_its_own_membership` gives each run of a producer its own membership; no fixture composes a stochastic rerun |
| 10 | mixed per-item child reuse | `control-execution-semantics.md` | **satisfied through a test hook** — the same test as 8 |
| 11 | map inside bounded recurrence | `control-execution-semantics.md` | **satisfied under another name** — `mapped_tests.rs`'s `every_visit_has_its_own_membership` |
| 12 | ambiguous external effect with automatic retry forbidden | `effect-ambiguity-and-retry-semantics.md` | **satisfied under another name** — `crates/giwri-engine/src/instance_recovery.rs`'s `ar_02_an_effectful_ambiguous_attempt_defaults_to_unsafe_and_blocks_replay` and `ar_04_an_explicit_unsafe_override_blocks_replay_without_any_effects` |
| 13 | explicit idempotency key permitting effect retry | `effect-ambiguity-and-retry-semantics.md` | **premise superseded in part** — the authored surface has no idempotency key; the same permission is expressed by an explicit `safe` declaration, proven by `ar_03_an_explicit_safe_override_authorizes_replay_and_is_recorded`. The keyed form remains a later authored-surface question rather than an unmet obligation of the current surface |
| 14 | activation publication crash after CAS durability but before authoritative metadata record | `crash-and-power-loss-durability-contract.md` | **satisfied under another name** — `crates/giwri-store/tests/process_death.rs`'s `a_group_killed_after_its_barrier_survives_and_a_retry_converges` and `crates/giwri-store/src/crash_conformance.rs`'s `every_named_boundary_leaves_a_state_the_contract_permits`; the device tier stays open (5.8) |
| 15 | definition migration with partially completed expansion | `definition-revision-store.md`, `workflow-definition-lineage.md` | **missing** — the migration half no longer applies: the one-way importer `crates/giwri-lore/src/legacy_import.rs` that satisfied it is deleted (`agent-plans/2026-09-09-project-identity.md`), and no migration path exists any longer; the expansion half has nothing to migrate |
| 16 | divergent continuation from the same unfinished graph frontier | `execution-identity-and-environment.md`, `decentralized-project-state.md` | **satisfied under another name** — `crates/giwri-engine/src/instance_recovery.rs`'s `concurrent_resumes_of_one_frontier_create_sibling_continuations` |
| 17 | copied observation identity versus independent comparable execution | `execution-identity-and-environment.md` | **partly satisfied** — `crates/giwri-domain/src/observation.rs`'s `copied_observations_retain_identity_exactly` and `crates/giwri-store/src/record_registry.rs`'s `identical_bodies_never_merge_two_independently_created_observations` own the identity half; the comparison half has no executable form (5.13) |

The original blocker count is stale: exact reuse, bounded recurrence, and mapped
expansion all have runtime implementations and direct tests. Fixtures 3, 9, and
15 stay open for the parts named above.

### 6.2 Post-freeze obligations

These stand beside the seventeen rather than renumbering them.

18. **STDIO immutable-value boundary:** successful complete capture becomes a
    declared immutable value; semantic capture overflow terminalizes as
    `execution_failed/stdio_capture_limit_exceeded` rather than truncating into
    success; diagnostic-only overflow may retain explicitly truncated evidence;
    interruption leaves partial bytes non-authoritative; a later retry restarts
    from immutable inputs rather than stream or process state; and a negative
    architecture fixture shows no live inter-Waking pipe edge exists.
    *Owned by `agent-plans/2026-09-05-stdio-immutable-value-adapters.md`.*
    **[Partly discharged 2026-09-05.]** The boundary is implemented in both
    directions — a `stdin` declaration materializing one immutable file value,
    and stream slots adapting `stdout`/`stderr` into declared values — with
    per-layer tests covering the authored surface, the enforced-ceiling
    transport, empty and overflowing captures, the derived diagnostic-retention
    policy, and the diagnostic-only `StdioFragment` an unobserved Waking
    records. What the Reference Ritual fixture still owes is the *composed*
    specimen: one Ritual carrying all of it through a real crash-and-restart,
    proving in one history that partial bytes were never authoritative and that
    the retry started from immutable inputs.
19. **Bounded Waking resource ceilings:** every launched Waking has finite
    recorded `EffectiveResourceCeilings` as part of its existing effective
    execution envelope; retry preserves them; a real mechanism enforces each
    claimed dimension or launch refuses; aggregate writable filesystem growth
    and enabled engine-owned STDIO capture are demonstrably finite. This fixture
    does not test or define execution-machine concurrent admission.
    *Owned by `agent-plans/2026-09-03-waking-resource-ceiling-plan.md`; reviewed in 6.3.*
    **[STDIO clause discharged 2026-09-05.]** Engine-owned STDIO capture is now
    finite by mechanism rather than by promise: the engine creates the endpoint,
    holds the read end, and drains it with a reader bounded at `limit + 1`
    bytes, so the ceiling is enforced while the payload runs; a transport that
    cannot be established refuses before launch with `capture_unenforceable`;
    and each stream's effective ceiling is recorded on the Waking's envelope and
    preserved across retry. **[2026-09-06]** The remaining clauses are
    discharged for the vocabulary R0 closed: `EffectiveResourceCeilings` is one
    recorded value on the envelope, retry preserves it byte-identically, each
    admitted dimension has a measured mechanism or a pre-launch refusal, and the
    explicitly unsandboxed backend records its two engine-policy dimensions as
    not established rather than claiming them. What the Reference Ritual still
    owes under this item is the aggregate writable-filesystem clause for the two
    surfaces this work does not bound: host-backed writable scopes, and
    engine-owned spill under an author-chosen `ByteLimit`.
20. **Boundary Capture/Publish execution:** a boundary Activation performs the
    trusted operation without minting a Waking, records authority and
    provenance, and recovery preserves resolved, failed, and ambiguous outcomes
    without replaying an ambiguous Publish. **Satisfied** — see 5.17.
21. **Launch-phase taxonomy:** separately exercise pre-Waking refusal,
    authorized known-never-launched, authorized/no-result ambiguity, and
    authorized terminal-result history; no fixture may infer process launch
    merely from missing or present incidental observations. **Satisfied** by
    `crates/giwri-engine/src/launch_taxonomy_conformance.rs` — see 5.5.
22. **Observation is not authority:** preserve capture candidate bytes,
    telemetry, and other observations without the owning authority record and
    prove they cannot become semantic outputs, successful results,
    resource-limit causes, or effect conclusions. **Satisfied for the three
    families that exist** by
    `crates/giwri-engine/src/observation_authority_conformance.rs`; the telemetry
    clause has no durable family to exercise — see 5.4.
23. **Sandbox scope-binding TOCTOU:** first measure the unmodified helper
    against a real-kernel pathname/symlink race and retain the exploit witness
    or environment-qualified negative result; then force the
    inspect/swap/bind interleaving deterministically and require
    descriptor-anchored hardening to fail closed. The synthetic challenge does
    not substitute for the real-helper measurement. *Owned by
    `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`.*
24. **Causal history and convergence algebra:** construct three independently
    advancing replicas containing copied observations, distinct concurrent
    observations, causal descendants, and rival lineage claims; merge every
    order and grouping and require the same authoritative fact closure,
    idempotent duplicate import, preserved concurrency, deterministic
    projections for the same closure, and no causal change from timestamp,
    identifier, or order perturbation. A same-identity/different-body specimen
    must fail as integrity error rather than become a rival fact. **Satisfied**
    by `history_validation.rs::three_replica_history_union_converges_without_inventing_causality`
    and `lore_store.rs::three_copied_lore_replicas_admit_concurrent_descendants_and_reopen` — see 5.14.
25. **POSIX conformance of the Waking's private root:** run pjdfstest as a
    payload inside a real Waking against the scratch surface and a read-write
    output bind, and fsstress/fsx against the bounded scratch tmpfs up to and
    across its byte and entry ceilings. Retain the skip list as the recorded
    delta between POSIX and what a Waking is given — every skip must name the
    sandbox rule that forbids it (`chown`, setuid bits, device nodes) or is a
    defect — and require the ceiling breach to surface as `ENOSPC` with a
    truthful ceiling record rather than a partial write or a wedged mount.
    Privileged validation lane, not the quality gate. **Open** — see 5.10 and
    `DEFERRED.md`.
26. **The pinned process-visible surface:** run amicontained and the OCI
    runtime-tools `runtimetest` inside-view checks as a payload inside a real
    Waking and pin their output — detected runtime, user-namespace state,
    capability set, seccomp mode, the enumerated blocked-syscall list, masked
    and read-only paths, rlimits — as a fixture. A diff is a sandbox-contract
    change and must be accompanied by a change to
    `execution-sandbox-isolation.md`. Later, gVisor's `test/syscalls` or LTP's
    syscall and `containers/` cases, run inside the Waking, to find calls the
    seccomp filter and Landlock rules *break* rather than *deny*. **Open** —
    see 5.10 and `DEFERRED.md`.
27. **Known escapes fail:** run the field's escape catalogues — deepce, CDK,
    BOtB — as a payload inside a real Waking and require every enumerated
    vector (cgroup `release_agent`, a mounted container socket,
    `CAP_SYS_ADMIN`/`CAP_SYS_PTRACE`/`CAP_DAC_READ_SEARCH` abuse, writable
    `/proc/sys`, host device nodes, module loading) to report not exploitable.
    This is the negative-specimen class 5.10 already uses for networking,
    extended to the catalogue nobody here wrote. A newly listed vector that
    succeeds is a defect, not a skip. Privileged lane. **Open** — see 5.10.
28. **Ceilings against a hostile payload:** hold every `EffectiveResourceCeilings`
    dimension against stress-ng — fork storms, memory growth, descriptor
    exhaustion, CPU pinning, `--temp-path` fill of the scratch surface — and
    require the recorded outcome to be the ceiling's refusal with a truthful
    record, never a wedged supervisor, a partial capture the record calls
    whole, or an escape of the process group. **Open** — see 5.16.
29. **Host qualification before measurement:** run the kernel's `landlock/`
    and `seccomp/` kselftests on a runner before the kernel specimens, so a
    criterion is skipped because the *host* was measured unsupported rather
    than because a probe said so; the honest half of the section-7 reporting
    defect. **Open** — see 7 and `DEFERRED.md`, "A kernel-specimen suite that
    reports its unmeasured criteria".

### 6.3 A5 review: the bounded-Waking resource plan's specified tests

This plan reviews the resource plan rather than duplicating its implementation.
`agent-plans/2026-09-03-waking-resource-ceiling-plan.md` was Not Started at the
time of this review, so the review was of its specified test obligations. The
findings below carry a **[2026-09-06]** note where the plan's R1-R7 have since
discharged them.

| A5 obligation | Review finding |
| --- | --- |
| R0 specimens exercise real kernel/process behavior | **satisfied, and executed 2026-09-05** — the plan's first step truth-tested the existing `setrlimit` mechanisms before freezing public resource names, which was the right order and the right answer: five of the six bound one process rather than one Waking, and the vocabulary closed without them (`waking-resource-ceiling-semantics.md` §8). Naming a dimension the kernel does not enforce at the claimed scope is the defect this obligation exists to prevent, and populating the enum would have been that defect |
| every authorized Waking has fully resolved finite ceilings | **satisfied by design** — the plan generalizes the existing finite wall-clock default rather than adding an optional field, so "unresolved" has no representation |
| retry preserves identical ceilings across one Activation's Wakings | **[2026-09-06] discharged** — `two_wakings_of_one_activation_carry_byte_identical_effective_ceilings` asserts the equality over the canonical envelope bytes rather than inferring it from provenance retention, and reconstructs the authored 90s and 4KiB from the record to show a reader that had re-defaulted would say something else |
| recorded ceilings equal enforced ceilings end to end | **satisfied by design** — the plan requires provable limit-hit evidence, which is the only form of this obligation that is not self-confirming |
| unsupported enforcement refuses before launch | **already true for wall clock** — `crates/giwri-sandbox/src/spec.rs`'s `a_ceiling_that_cannot_be_enforced_is_refused` is the existing precedent the generalization must preserve per dimension |
| resource-limit cause is typed only where backend evidence establishes it | **[2026-09-06] discharged, by adding no code** — `a_typed_resource_limit_code_exists_only_where_the_backend_can_establish_the_cause` pins that the registry's only resource-caused codes are the engine's own bounded reader's, and that no footprint, CPU or memory code exists. A footprint breach's attributability is unmeasured, so it keeps ordinary signal and exit classification |
| aggregate writable-storage specimens | **[2026-09-06] partly discharged, and the remainder named** — R0's `file_size_bounds_one_file_and_not_the_footprint` demonstrated the bypass: 512 individually legal files under a per-file ceiling. R5 built the answer for the engine-provided scratch surface, and `criterion_4_the_engine_provided_scratch_surface_is_bounded_in_bytes_and_entries` measured it on a host that grants namespaces — the byte half held at exactly the mount's bound and the entry half stopped a payload no per-file ceiling could. **[Revised 2026-12-03]** The surface is now a disk directory under the engine's watchdog: `disk_backed_scratch.rs`'s `a_payload_writing_past_the_scratch_bound_is_stopped_by_the_watchdog` stops a payload at the entry half with `scratch_limit_exceeded`, and the byte half's overshoot is measured in `waking-resource-ceiling-semantics.md` §8. A host-backed writable scope takes no mount option and stays open; so does the engine-owned spill, bounded by author choice alone until an operator maximum exists |
| enabled STDIO capture is finitely bounded | **closed 2026-09-05** — the STDIO slice landed the bound as an engine-side reader that stops at `limit + 1` bytes, so the ceiling is enforced by the transport rather than measured afterwards; the terminal spelling `stdio_capture_limit_exceeded` and the pre-launch `capture_unenforceable` refusal are both registered in `crates/giwri-engine/src/terminal.rs`, and the two plans agreed on the ceiling plan owning the refusal |
| no machine-concurrency assertions | **respected** — the plan's non-goals exclude admission, scheduling, and aggregate capacity explicitly |

**What this table does not review, and why it is still open.** The obligations
above are the ceilings plan's own R0-R7. Where an omitted authoring's finite
default *comes from* is not among them: it was R2, and the sixth review split it
into `agent-plans/2026-09-06-pinned-execution-resource-policy.md` before this
review ran. So no row here speaks to it, and its absence from the table is a
scope boundary rather than a discharge. It remains open as
`waking-resource-ceiling-semantics.md` §11 item 3 — layer 2 is a build constant
until that plan lands — and 5.16's Gap bullet is where this document carries it.

---

## 7. Environment-qualified evidence

Some evidence cannot honestly be universal. For each family below the
distinction is the same: an unsupported host must produce an explicit skip,
refusal, or qualification; a host that was never measured is an open gap; and a
result measured on a named environment is evidence about that environment.

> **"Could not run here" is never "passed."**

| Family | Evidence | Qualification | Present handling |
| --- | --- | --- | --- |
| Linux namespace/Landlock isolation | `crates/giwri-sandbox/tests/kernel_isolation.rs` | unprivileged user namespaces, Landlock, seccomp | probes the host and prints a skip; `criterion_2_availability_is_established_by_launching_a_real_sandbox` always asserts, so the suite cannot be entirely vacuous — but see the reporting defect below |
| provider-specific realization | `crates/giwri-engine/src/hermetic_conformance.rs`, `crates/giwri-engine/src/hermetic_store_conformance.rs` | Linux, in-repository hermetic fixtures | the cases outside the measured library suite are `#[ignore]`d and print why |
| packaging and host integration | `crates/giwri-sandbox/tests/packaged_helper.rs` | a clean host with the installed profile | needs an ephemeral runner; a developer host cannot establish it |
| durability at the device tier | none | reset- or power-loss-capable storage | **open gap.** Process death is not power loss and this document does not let it stand in |
| cgroup-v2 enforcement and accounting | none | a host with a delegated cgroup tree | **open gap**, and the prerequisite for the two dimensions R0 measured and refused: `cpu.max` and `memory.max` bound the whole Waking's process tree, which `RLIMIT_CPU` and `RLIMIT_AS` cannot |
| per-Waking ceiling mechanisms — CPU time, address space, single-file size, open files, process count, core file, descendant inheritance | `crates/giwri-sandbox/tests/resource_ceiling_mechanisms.rs` | ordinary Linux: `setrlimit` on the calling process needs no privilege | **measured**, on x86-64 Ubuntu, kernel 6.8.0-138-generic, four cores, 2026-09-05. Each case asserts as well as prints, so a mechanism that changes underneath the table turns the suite red |
| per-Waking ceiling mechanisms — Landlock rule anchored on a node | same suite, `a_landlock_rule_on_a_node_narrows_rather_than_degrades` | `landlock` present in `/sys/kernel/security/lsm` | **measured** on the same host, at kernel 6.8 against the ABI V5 the helper asks for — where even the present directory rule reports `PartiallyEnforced`. The result on a kernel at or above the asked-for ABI is a separate, unmeasured environment |
| per-Waking ceiling mechanisms — whole-Waking writable footprint (`size=`, `nr_inodes=`) | same suite, `a_tmpfs_size_bound_needs_mount_authority` | mount authority: root, or `CAP_SYS_ADMIN` in a user namespace the host permits | **measured** 2026-09-06 on zebes (x86-64, kernel 7.0.0-29-generic, unprivileged user namespaces permitted): `size=1m,nr_inodes=16` accepted 1 048 576 bytes then `ENOSPC`, 14 further names then `ENOSPC`, no signal either time. The R0 host still skips with its sysctl printed; the case asserts on any host that grants the namespace |
| per-Waking ceiling mechanisms — the namespace backend's wall-clock reach over a session escapee | same suite, `wall_clock_on_the_namespace_backend_reaches_a_session_escapee` | a host that will build the sandbox | **measured** 2026-09-06 on zebes: the namespace backend's ceiling reached a `setsid` descendant (its file stopped growing at 18 bytes). The group backend's half of that pair is measured as unenforced: the same descendant outlived the ceiling |
| bounded writable-scratch surface, end to end through the helper (**[Revised 2026-12-03]** now `kernel_isolation.rs`'s `criterion_4_the_engine_provided_scratch_surface_is_the_named_directory` for the surface and `crates/giwri-engine/tests/disk_backed_scratch.rs` for the watchdog's bound, measured on 2026-12-03 on an ext4 development host that grants namespaces; the row's evidence is the tmpfs mechanism it replaced) | `crates/giwri-sandbox/tests/kernel_isolation.rs`, `criterion_4_the_engine_provided_scratch_surface_is_bounded_in_bytes_and_entries` (retired) | a host that grants unprivileged user namespaces, so the helper can build a mount namespace and mount `/tmp` | **measured 2026-09-06 on zebes** (x86-64, kernel 7.0.0-29-generic, `kernel.apparmor_restrict_unprivileged_userns=0`): under `size=1MiB,nr_inodes=32` a payload's `dd` held exactly 1 048 576 bytes and its name loop stopped at 30 further entries, both `ENOSPC` and neither a signal, so the payload exited zero of its own accord. The developer host refuses namespaces and the case skips with the probe's own diagnosis printed |
| engine-policy hardening as the payload observes it — `RLIMIT_CORE` at zero, and the per-node `/dev` grant | same suite, `criterion_4_the_engine_policy_hardening_is_what_the_payload_observes` | the same host qualification | **measured 2026-09-06 on zebes**: the payload read `ulimit -c` as `0`, wrote through a bound device node, and was denied creating a sibling beside it — which is what keeps the fixed root-tmpfs bound from being spent through `/dev`. Skips with a printed reason elsewhere |
| private `/dev/shm`: usable by a real process pool, bounded in both halves, private to one Waking, and opening nothing else in `/dev` | same suite, `a_payload_opens_named_semaphores_and_shared_memory` and the five `shared_memory` specimens beside it | the same host qualification, and a host `python3` | **measured 2026-12-31**: `multiprocessing.Pool`, `ThreadPool`, `Lock` and `SharedMemory` ran; a 1 MiB bound held 1 048 576 bytes; a mapped page past it raised `SIGBUS`; namespace root could not remount it larger. Skips with a printed reason elsewhere |
| POSIX conformance of the private root | none | a capable Linux host with the sandbox helper and a C toolchain for the suites | **open gap**; backlog item 25 |
| pinned process-visible surface and syscall conformance | none | the same host; gVisor's suite needs Bazel, LTP autotools | **open gap**; backlog item 26 |
| known-escape catalogue | none | the same host, privileged lane | **open gap**; backlog item 27 |
| ceilings under a hostile payload | none | the same host with stress-ng; cgroup dimensions need the delegated tree above | **open gap**; backlog item 28 |
| host kernel qualification | none | the kernel's kselftests built for the running kernel | **open gap**; backlog item 29, the measured half of the reporting defect below |

**Reporting defect, recorded rather than fixed here.** A host without the
required kernel features runs the sandbox suite to a green result with skip
messages that only `--nocapture` shows. The suite is honest in its own output
and dishonest in its exit status. Fixing that means a summary that fails, or at
least reports, when a named criterion was not measured — a tooling change this
audit deliberately does not smuggle in. It is recorded in `DEFERRED.md`.
---

## 8. Merge gating is separate from required architecture evidence

A required architecture proof is not automatically required on every PR.

Some evidence is cheap and deterministic enough to gate merges continuously:
pure semantics, canonical encodings, ordinary execution behavior, repository
rules. Other evidence is host- or mechanism-qualified: kernel namespace
behavior, provider availability, packaging validation, reset/power-loss storage
validation. Those can be periodic, environment-qualified, or run on dedicated
infrastructure.

> **If required evidence cannot run in the ordinary merge gate, the
> qualification remains explicit; it does not become green by omission.**

### 8.1 Cadence assignments

Cadence follows cost and environment, not naming. The `Cadence` field of each
section 5 entry is the assignment; this is the summary and the policy behind it.

| Cadence | Obligations | Why |
| --- | --- | --- |
| every PR | 5.2, 5.3, 5.4, 5.5, 5.6 (retry half), 5.8 (process-death tier), 5.9, 5.12, 5.13, 5.14, 5.16 (wall clock, engine-owned STDIO capture, and the R0 mechanism suite's unprivileged cases), 5.17 | deterministic, in-process or in-repository, and cheap enough that a regression should never reach a second change. The R0 suite qualifies despite being a kernel measurement: `setrlimit` on the calling process needs no privilege, so its cases run wherever the workspace's tests do, and the two that need mount authority or a usable sandbox skip with their reason printed |
| every PR on a capable runner | 5.10 kernel criteria | the mechanism is the evidence, so a runner without the kernel features produces a qualification rather than a result |
| dedicated or clean host | 5.10 packaged-helper specimen | an installed profile cannot be established on a shared developer host |
| dedicated hardware | 5.8 device-level power loss | needs storage that can be cut, not a process that can be killed |
| not applicable yet | 5.7, 5.11, 5.6 (revenance half), and backlog items 1, 3, 5, 6, 7, 8, 9, 10, 11, 15 | the construct does not exist; a cadence for an absent implementation would be a false reassurance |

Nothing in the third, fourth, or fifth row may be read as satisfied. Absence
from the ordinary CI matrix is recorded in section 5 as a gap, in `DEFERRED.md`
where it has a prerequisite, and nowhere as a pass.

---

## 9. No universal architecture-test harness is frozen

The assessment deliberately does not require one `architecture-tests/`
directory, one runner, or one test framework.

Forcing canonical-byte tests, process-death fixtures, kernel isolation
specimens, provider conformance, and external durability validation through one
abstraction would erase useful differences in what those tests prove.

```text
repository/source rules
    scripts/rules-check.sh
    scripts/rules-check.test.sh
        -> giwri-dev rules check/challenge/report

architecture contracts
    normative semantic docs
        -> behavior/restart/kernel/provider/history/external conformance
```

### 9.1 Tooling decisions from this audit

- `giwri-dev rules check`, `rules challenge`, and `rules report` stay scoped to
  repository rules and their witness ledger. The audit found no reason to widen them.
- `giwri-dev check` should keep running the merge-gated subset without
  announcing itself as architecture-conformance coverage. What it runs is
  whatever CI runs; what CI runs is section 8's first two rows, and the rest of
  the inventory is not reachable from a developer laptop by definition.
- **No architecture-evidence report command is added.** The inventory is
  sixteen entries maintained by hand beside the documents that own the claims. A
  command that read it back would either duplicate the file or need a
  machine-readable form of it, and section 5.1 states why that trade is not
  worth taking at this size. If the inventory outgrows hand maintenance, the
  surface to add is a distinct one — not a widening of `rules`.
- CI step naming is already correct: the workflow's rules step is named
  "Repository rules", and "architecture conformance" is reserved for behavioral
  proof. `docs/developer-tooling.md` states the same separation.

---

## 10. Anti-vacuity requirements for architecture tests

Architecture tests should preserve evidence that they can fail for the
architecture defect they claim to detect.

At minimum:

- state the normative claim and source document;
- identify the layer exercised;
- establish relevant preconditions before asserting an absence;
- prefer a defect injection, negative fixture, alternate implementation shape,
  or mechanism challenge where practical;
- distinguish synthetic challenge evidence from field failures;
- do not allow one mock or stub to restate the same assumption the test claims
  to verify;
- record environment qualifications where the result depends on kernel,
  provider, or backend behavior.

Rule Witness Analysis applies directly to repository rules. The same
anti-vacuity principle applies more broadly to architecture tests even when the
mechanism is not a repository rule. Every section 5 entry carries a
**Challenge** field for this reason, and an entry that cannot fill it honestly
should say so rather than leave the field decorative.

---

## 11. Next work

The audit and gap-closing sequence is tracked in
[`../agent-plans/2026-09-03-architecture-test-contract-plan.md`](../agent-plans/2026-09-03-architecture-test-contract-plan.md).

What remains after this audit is implementation, not inventory: the device-durability and cgroup tiers need
environments the project does not yet have; backlog items 18, 19, 23, and 24
have named owners; items 25 through 29 are the external oracles, and all but
26's probe pinning and 28's stress-ng wait on the sandbox freeze. Section 5 is the maintained index — an entry that stops
matching its evidence is a defect in this document.

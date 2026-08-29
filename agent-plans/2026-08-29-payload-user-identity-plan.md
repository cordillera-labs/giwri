# Plan: payload user identity — portable non-root by default, visible root by declaration

**Date:** 2026-08-29
**Status:** Not Started
**Scope:** Give sandboxed payloads an authored user identity on the named Runtime definition with a closed two-value vocabulary: `user = "unprivileged"` (the default — a portable fixed non-root inner identity for sandboxed execution) or `user = "root"` (an explicit payload-visible uid/gid 0 identity). Sandbox-construction privilege is a separate engine mechanism and must not leak into payload authority. Ordinary payloads in both modes must begin execution with no effective namespace capabilities; `root` means visible root identity, not namespace-administrator authority. The declaration lives exclusively on the Runtime, joins Runtime-definition identity, and does not widen external-effect authority.
**Consumes:** the landed M2.1/M2.2 Runtime surface (`giwri_schema = "0.2.3"`, capabilities-on-Runtime law, `EffectiveRuntime` identity with the exhaustive-destructure gate), the v2 helper protocol and build-fingerprint refusal property, the two-stage sandbox helper, the kernel conformance suites, and the observed composite-agent finding that the helper currently maps `0 <uid> 1` unconditionally so every payload sees uid 0 and may regain namespace capabilities at exec.
**Unblocks:** agent payloads that pass ordinary tool root-checks without product-specific escape hatches; a portable least-authority payload identity whose numeric uid/gid do not vary with the host account database; explicit compatibility with software that genuinely requires `geteuid() == 0` without silently granting namespace-administrator authority.
**Does not implement:** an `"invoker"` identity tier; multi-uid maps (`newuidmap`/subuid ranges); supplementary-group mirroring; arbitrary authored numeric uid/gid values; setuid transitions among several mapped payload users; per-Summon user overrides; payload namespace-administrator capabilities; privileged rootfs/image assembly; any change to the unsandboxed path's actual host identity; or Claude-/codex-specific accommodations beyond removing the accidental-root condition that made them necessary.

## 1. Why

The helper currently writes `uid_map = "0 <invoking-uid> 1"` before re-executing itself as the process that constructs the sandbox. That mapping is useful to the **construction mechanism**: stage 2 must retain the user-namespace capabilities needed for mounts, Runtime projection, `pivot_root`, and the rest of root construction. It was never intended to define the **payload's identity**.

The current implementation nevertheless lets the construction identity leak through to the user command. That has three observed costs:

1. tools whose safety policy treats uid 0 specially see every sandboxed payload as root;
2. an exec of uid 0 may regain namespace capabilities that the Runtime never declared;
3. the payload-visible identity is an implementation accident rather than part of the execution contract.

The correction is therefore not "change the stage-1 uid map." Construction and payload identity are different jobs:

```text
engine / helper construction identity
    uid 0 in construction user namespace
    setup capabilities needed to build the sandbox
            |
            v
complete private root + Runtime projection + scopes + facilities
            |
            v
payload identity transition
    unprivileged -> fixed non-root uid/gid
    root         -> visible uid/gid 0
    effective namespace capabilities -> zero in both ordinary modes
            |
            v
exec payload
```

That separation is load-bearing. The existing two-stage re-exec depends on stage 2 retaining setup capabilities; mapping stage 1 directly to a nonzero inner uid and otherwise keeping the sequence unchanged would cause those capabilities to disappear at re-exec and make stage-2 mount/pivot setup fail.

### Why there is no `"invoker"` tier

A user namespace already provides the useful part of "run as the invoker" without exposing host-specific numeric identity to the computation. A sandboxed fixed inner uid can map through the namespace to the invoking outer uid, so host-side ownership and permission checks on bound writable scopes still resolve through the invoker while the process observes one portable inner identity.

An explicit `"invoker"` tier would therefore add host-dependent execution semantics without a demonstrated workload need:

- uid 501 and uid 1000 would become different payload-visible environments for otherwise equivalent execution;
- the actual uid/gid would have to become another fault/reuse provenance dimension;
- it would still not reproduce the invoker's complete credential set because supplementary groups and other host credentials are not mirrored;
- root invocation would collapse `"invoker"` into visible root and require another exceptional rule.

If a concrete future workflow genuinely requires host numeric uid parity, add it from evidence rather than reserving it now.

### Why `"root"` does not mean "privileged payload"

Visible uid 0 is a real compatibility property: software may select paths, ownership behavior, or refusal policy based on `geteuid()`. It is not the same thing as authorizing the payload to administer its namespaces.

The packaged Ubuntu path already makes this distinction explicit: the helper receives the capability grant needed to construct the sandbox, while arbitrary payloads transition into the `giwri_payload` AppArmor profile whose purpose is to strip that grant. The portable contract should match that architecture rather than make privilege depend on host policy.

Therefore V1 `user = "root"` means:

> **The payload observes uid/gid 0, but ordinary payload execution starts with no effective namespace capabilities.**

Future workflows that need mounts, multi-owner rootfs construction, ownership-faithful archives, `mknod`, or other namespace-/host-privileged behavior require a separate authority design. They are not smuggled into this identity key.

## 2. Authored surface

```toml
[ritual.runtime.agent]
user = "unprivileged"   # optional; this is the default

[ritual.runtime.root-compatible]
user = "root"
```

- **Home:** the Runtime definition, exclusively. Payload identity changes the reusable execution environment the process observes and may change filesystem/permission behavior. A Summon that needs a different identity selects another Runtime rather than narrowing or extending one at the call site.
- **Vocabulary:** closed set `"unprivileged" | "root"`. Unknown values are located validation errors.
- **`"unprivileged"` semantics:** for sandboxed execution, one engine-defined fixed non-root uid/gid pair (working candidate `1000:1000`, named once in code), independent of the host's uid/gid numbering. The namespace mapping must still make writes to host-backed writable scopes belong to the invoking outer identity. The payload begins with zero effective namespace capabilities.
- **`"root"` semantics:** sandboxed payload-visible uid/gid `0:0`, also beginning with zero effective namespace capabilities. It is an identity compatibility mode, not a capability grant.
- **Default:** omission means `"unprivileged"`.
- **Schema:** authored addition moves `giwri_schema` `0.2.3 -> 0.2.4`, with one append-only `SCHEMA_TABLE` row moving only the Ritual domain. The default deliberately changes the behavior of new-schema documents that omit the key: sandboxed payloads become non-root by default. Prior-schema documents are refused outright under the ordinary strict-version law, so the two regimes can never be confused in one document.
- **Identity:** `user` is execution-relevant and non-secret, so it joins `runtime_definition_record` and the exhaustive destructure in `runtime_definition_identity`. Omission and explicit `user = "unprivileged"` are one normalized Runtime contract.
- **External-effect derivation:** `user` does not join `ambiguous_retry`. Neither visible uid tier grants host-network or host-effect authority; those remain declared by existing Runtime capabilities/effect bindings.

## 3. Realization and provenance semantics

### 3.1 Construction identity is not payload identity

The construction helper may remain uid 0 with setup capabilities in the construction user namespace for as long as root construction requires them. The implementation must introduce a later payload-identity boundary rather than changing the map that stage 2 relies on and hoping setup still works.

The preferred candidate to measure is a later helper/launcher stage after the private root has been constructed and pivoted, using a nested payload user namespace or another safe-Rust mechanism that can provide the requested inner identity while preserving the outer invoking ownership mapping. The plan deliberately does **not** freeze that mechanism before U1 measures it.

Any accepted mechanism must preserve all of the following:

1. stage 2 retains the capability set required for root construction until construction is complete;
2. an `"unprivileged"` payload observes the fixed inner uid/gid;
3. files written through writable host-backed scopes remain owned by the invoking outer uid/gid, not by an unrelated host account;
4. secret files/facilities remain readable only by the payload identity they are delivered to;
5. ordinary payload exec starts with `CapEff = 0` in both identity modes on a generic supported Linux host, not only when AppArmor happens to deny capability use;
6. the packaged AppArmor path continues to strip the helper's construction grant from arbitrary payload code;
7. stage/report/output-routing semantics remain truthful and do not require reintroducing `unsafe`, `fork`, or `pre_exec`.

### 3.2 Unsandboxed execution

The unsandboxed path cannot synthesize a portable inner identity; it executes as the invoking host user.

V1 therefore treats authored user identity as a grantability condition on that path rather than pretending the host process was transformed:

- `user = "unprivileged"` may run unsandboxed only when the invoking effective uid is nonzero. The actual payload-visible uid/gid are the host values and the realization remains weak; no cross-Waking identity equivalence is claimed.
- `user = "unprivileged"` under a root invoker is refused before payload launch.
- `user = "root"` is refused on the unsandboxed path even under a root invoker. Host root has materially broader authority than sandbox-visible uid 0 with no effective namespace capabilities, so treating the two as one Runtime envelope would be false.

These are known pre-launch refusals, not ambiguous Wakings.

### 3.3 Recorded envelope

The authored tier alone is not enough provenance. The Waking execution envelope records the payload identity actually presented:

```text
requested_user = unprivileged | root
effective_uid  = <numeric uid visible to payload>
effective_gid  = <numeric gid visible to payload>
```

For sandboxed execution these are deterministic under the selected tier (`<fixed>:<fixed>` or `0:0`). For the weak unsandboxed `unprivileged` case they truthfully record the host-visible numeric identity without upgrading it into a strong realization claim.

The effective payload identity participates in the canonical Waking execution envelope used by later fault-locus/reuse reasoning because it is process-visible and can affect permission behavior. `why waking` renders the requested tier and effective uid/gid beside the sandbox and Runtime provenance.

The implementation should not retain usernames or unrelated account-database data merely to explain the numeric process identity.

### 3.4 Helper protocol

The selected identity must cross the existing helper boundary explicitly. A new request field and, if the measured mechanism requires it, a new internal helper stage may remain under protocol v2 provided transport/header/escaping semantics are unchanged. The existing build fingerprint makes a pre-change packaged helper incompatible and fail-closed even when the integer protocol version remains 2.

An older helper must never ignore an identity field and run the payload under the old accidental-root semantics.

## 4. Implementation sequence

### U1 — mechanism spike: separate construction from payload identity

- [ ] **Write failing kernel tests first** around the behavior this milestone actually needs: today a sandboxed payload observes uid 0; the target `"unprivileged"` specimen must observe the fixed non-root uid/gid, write successfully to a declared writable scope whose host-side owner remains the invoking uid/gid, read its delivered secret file, and report `CapEff: 0000000000000000`; the target `"root"` specimen must observe `0:0` while likewise reporting zero effective capabilities. The secret-readability assertion is the invariant most likely to bite during the spike: today the facility files are created by construction-root and read by a payload that *was* root, so under a fixed non-root identity, delivery must create them owned by — or readable to — the payload identity, without loosening §8.0's owner-only modes.
- [ ] Add a setup-regression specimen proving the helper still completes Runtime projection, tmpfs/facility creation, `/proc`, `pivot_root`, and Landlock before the payload identity boundary; this must fail if stage-2 setup capabilities are accidentally lost at re-exec.
- [ ] Measure the preferred mechanism: keep the existing construction user namespace for stages 1/2, then introduce the payload identity transition after root construction (candidate: a same-binary launcher stage and nested payload user namespace). Verify that it can map the fixed inner identity back through construction uid 0 to the invoking outer uid without subuid ranges.
- [ ] Measure how the launcher preserves the existing private report channel, payload stdout/stderr routing, timeout supervision, PID-namespace init/reaping, and `unsafe_code = "forbid"`. Do not accept a mechanism that moves secrets back into argv, requires `pre_exec`, or makes setup failures indistinguishable from user-code failure.
- [ ] Measure a portable capability-zero mechanism for visible-root exec on a non-AppArmor host as well as the packaged AppArmor path. Candidate mechanisms may include securebits/capability clearing through safe Rust APIs; AppArmor denial alone is not sufficient evidence because it is host policy rather than the cross-host payload contract.
- [ ] Exercise root-invoker/container cases explicitly. Mapping or nested-userns restrictions that the kernel refuses (including capability requirements around maps involving parent uid 0) must become truthful sandbox unavailability/refusal, not a claimed universal mapping law.
- [ ] Record the measured mechanism and rejected alternatives in `agent-plans/2026-08-29-payload-user-identity-spike-report.md`. Update this plan's implementation details to the measured mechanism before beginning U2. If no mechanism satisfies the invariants without broadening the security model, stop rather than freezing the authored surface around an unimplementable promise.
- [ ] Run the slice quality gate.

### U2 — authored surface, schema, and Runtime identity

- [ ] Write failing parser/validation tests first: `user` parses only on `[ritual.runtime.<name>]`; accepted values are exactly `"unprivileged"` and `"root"`; omission means `"unprivileged"`; unknown values are located errors; the key is refused on a Summon; prior-schema (`0.2.3`) documents are refused under the ordinary schema-version law.
- [ ] Write failing identity tests: definitions differing only in `user` differ in Runtime-definition identity; omission and explicit `user = "unprivileged"` normalize to one contract.
- [ ] Write failing schema-table/fixture tests for `0.2.4` with byte-identical unmoved domains.
- [ ] Implement the key, schema bump, normalization/default, Runtime-definition identity inclusion through the exhaustive destructure, and regenerate canonical fixtures.
- [ ] Reconcile `docs/authored-surface-schema.md` with the two-value vocabulary, default, Runtime-home rationale, and explicit statement that `root` is visible identity rather than namespace-admin authority — including the deliberate consequence that a `root` payload's privileged operations (`mount`, `mknod`, arbitrary `chown`) fail with `EPERM` by contract, so the half-satisfied case reads as documented behavior rather than a defect.
- [ ] Run the slice quality gate.

### U3 — helper protocol and payload-identity transition

- [ ] Write failing protocol round-trip tests first for the measured design: the requested payload user encodes/decodes; malformed/unknown values refuse; pre-change helpers cannot silently accept a request carrying the new field; any new helper-stage value round-trips and unknown stage values refuse.
- [ ] Write failing `SandboxSpec` construction tests proving the effective Runtime's user tier reaches the sandbox request without provider-specific branches.
- [ ] Implement the measured U1 mechanism while keeping construction identity private to the helper. Name the fixed sandboxed uid/gid constants once; do not derive them from the host account database.
- [ ] Extend `kernel_isolation.rs` under the existing skip convention: default/unprivileged reports the fixed uid/gid and zero capabilities; root reports `0:0` and zero capabilities; both retain scope access, secret access, timeout/reaping behavior, network semantics, and Runtime projection behavior.
- [ ] Add a host-side ownership assertion proving an unprivileged sandbox write to a writable bound scope is still owned by the invoking outer uid/gid.
- [ ] Run the slice quality gate.

### U4 — executor wiring, unsandboxed refusal, and Waking envelope

- [ ] Write failing executor tests first: sandboxed execution threads the selected Runtime user into `SandboxSpec`; unsandboxed `unprivileged` succeeds only for non-root invokers and records the actual host-visible uid/gid; unsandboxed `unprivileged` under root refuses before launch; unsandboxed `root` always refuses; all refusals are known pre-launch outcomes with diagnostics naming the authored declaration and the honest remedy.
- [ ] Write failing provenance/fault-envelope tests: requested tier plus effective uid/gid are retained and rendered; changing effective numeric identity changes the canonical Waking execution envelope/fault locus where that representation is derived; unrelated observation UUIDs still do not perturb it.
- [ ] Implement wiring, pre-launch grantability checks, durable envelope fields, and `why waking` rendering.
- [ ] Re-pin Waking canonical fixtures if the new envelope members move body bytes; assert the UUIDv7 observation-identity law alongside, per precedent.
- [ ] Run the slice quality gate.

### U5 — conformance, examples, and documentation

- [ ] Extend the least-authority conformance suite: a default sandboxed payload inside a projected Runtime reports the fixed non-root uid/gid and `CapEff` zero; a root-declared payload reports `0:0` and `CapEff` zero; neither can perform a namespace-admin operation merely because of its user tier. Use the established skip convention on hosts that refuse user namespaces.
- [ ] Add a packaged-policy specimen or CI assertion proving the AppArmor helper still inherits its construction grant while arbitrary payload execution enters the stripped payload profile; the identity feature must not turn the packaged helper into a userns-restriction bypass.
- [ ] Update shipped examples and the agent-loop recipe so ordinary agent Runtimes rely on the default `"unprivileged"` identity and drop `IS_SANDBOX=1` where it existed only to bypass accidental-root checks.
- [ ] Reconcile `docs/execution-sandbox-isolation.md` (construction identity vs payload identity, mapping/launcher mechanism, zero-capability contract, protocol/stage note), `docs/runtime-environment-and-secret-semantics.md` (Runtime user field and effective Waking envelope), `docs/fault-injection-semantics-and-conformance.md` (effective payload uid/gid in the envelope), `docs/execution-identity-and-environment.md` (payload-visible numeric identity as Waking provenance, not executor identity), and `docs/packaging-and-host-integration.md` (helper fingerprint/stage and AppArmor consequences).
- [ ] Run the full validation gate: `scripts/architecture-check.sh` and `.test.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the complete workspace test suite, and `scripts/coverage.sh`.

## 5. Non-goals and future boundary

- **No `"invoker"` tier.** Add host numeric identity parity only after a concrete workload proves the fixed mapped identity insufficient.
- **No uid/gid ranges or arbitrary ownership model.** One portable payload identity is enough for this milestone. Multi-user rootfs/image construction needs subordinate-ID/range design and is separate work.
- **No namespace-administrator payload mode.** `user = "root"` means visible root identity with zero effective namespace capabilities. Mounts, `mknod`, arbitrary `chown`, ownership-faithful image assembly, and similar privileged workload semantics require a separate explicit authority feature.
- **No per-Summon override.** A Summon selects a Runtime; it does not narrow or extend the Runtime's user identity.
- **No supplementary-group mirroring.** The portable sandbox identity is intentionally not a reconstruction of the host account credential set.
- **No change to unsandboxed host identity.** The engine may only accept/refuse whether that existing identity truthfully satisfies the authored tier.
- **No secret/network policy change.** The identity field changes who the payload sees itself as, not which external effects it may perform.

## 6. Completion boundary

Complete when all of the following are true:

- a Ritual authoring no `user` runs sandboxed payloads under one fixed non-root inner uid/gid rather than accidental uid 0;
- that portable inner identity maps writes on host-backed writable scopes back to the invoking outer uid/gid;
- default payloads and `user = "root"` payloads both begin ordinary execution with zero effective namespace capabilities;
- `user = "root"` exposes uid/gid `0:0` only by explicit declaration and makes no namespace-admin claim;
- construction-stage uid 0/capabilities remain engine-private mechanism and still suffice for every existing sandbox setup operation;
- ungrantable unsandboxed combinations refuse before launch rather than approximating the requested identity;
- the Waking records and explains requested user tier plus effective payload uid/gid;
- the effective identity participates in execution-envelope/fault-locus reasoning where it can affect behavior;
- the packaged AppArmor path remains non-transitive and strips arbitrary payload code of the helper's construction grant; and
- the composite agent workflow no longer needs `IS_SANDBOX=1` merely because GIWRI made every payload look like root.

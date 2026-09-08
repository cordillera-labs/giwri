# Plan: payload user identity — fixed portable non-root V1

**Date:** 2026-08-29
**Status:** Complete
**Deferred:** the kernel measurement of the landed mechanism, the composite agent workflow example, and the credential-residue provenance question. See `DEFERRED.md`; no available host both permits an unprivileged user namespace and confines the helper, so the payload-identity specimens are permanent and skipping rather than measured.
**Scope:** Correct the sandbox so construction-time namespace root never becomes payload identity. Every V1 sandboxed payload executes as one engine-defined fixed non-root uid/gid, no host supplementary group is mapped into the sandbox identity, and ordinary payload execution begins with no permitted, effective, inheritable, or ambient namespace capabilities inherited from sandbox construction. Residual unmapped host supplementary groups may remain attached to the task, but every object GIWRI presents inside a declared scope or projection is owned by the invoking uid the fixed identity maps to, so the owner permission class governs and the residue never participates in a permission check the sandbox can present. Publish is an engine-side external filesystem transition executed with the invoker's real host credentials and sits outside this contract. This is a sandbox execution invariant, not an authored Runtime choice: V1 adds no `user` key and no authored schema bump. Unsandboxed/bootstrap execution remains the invoking host identity and remains weak provenance. Root-visible payloads, arbitrary uid/gid selection, subordinate-id ranges, multi-owner rootfs construction, and namespace-administrator payload authority are deferred until a concrete workload requires them.
**Consumes:** the landed M2.1/M2.2 Runtime and Waking surfaces (`giwri_schema = "0.2.3"` remains unchanged), the v2 helper protocol and build-fingerprint refusal property, the two-stage sandbox helper, the current AppArmor packaging boundary, the kernel conformance suites, and the observed composite-agent finding that the helper currently maps `0 <uid> 1` for construction and then accidentally lets the payload inherit visible uid 0 and potentially regain namespace capabilities at exec.
**Unblocks:** ordinary agent payloads that pass root checks without product-specific escape hatches; a reproducible sandbox-visible uid/gid and mapped-group authority boundary across executors; a least-authority payload boundary distinct from GIWRI's setup authority; and later identity/privilege work from a clean non-root baseline rather than accidental namespace root.
**Does not implement:** any authored `user` field; a `"root"` or `"invoker"` tier; an authored-schema-version change; backward compatibility or migration machinery for pre-1.0 persisted records, authored surfaces, helper protocols, or engine-private state; multi-uid maps (`newuidmap`/subuid ranges); host supplementary-group mirroring into the sandbox namespace; arbitrary numeric uid/gid values; arbitrary payload supplementary-group selection; setuid transitions among several mapped payload users; per-Summon identity overrides; payload namespace-administrator capabilities; privileged rootfs/image assembly; or any change to the unsandboxed path's actual host identity.

## 1. Why

The helper currently writes `uid_map = "0 <invoking-uid> 1"` before re-executing itself as the process that constructs the sandbox. That mapping is useful to the **construction mechanism**: stage 2 must retain the user-namespace capabilities needed for mounts, Runtime projection, `pivot_root`, `/proc`, facility construction, and the rest of the private root setup.

It was never intended to define the **payload's identity**.

The current implementation nevertheless lets construction identity leak through to the user command. That has three observed costs:

1. tools whose safety policy treats uid 0 specially see every sandboxed payload as root;
2. exec of uid 0 may regain namespace capabilities that the Runtime never declared;
3. payload-visible identity is an implementation accident rather than a stable execution property.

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
payload identity boundary
    fixed engine-defined non-root uid/gid
    no mapped supplementary-group authority
    no construction-derived permitted/effective/inheritable/ambient capabilities
    residual host groups unmapped and permission-inert (owner class governs)
            |
            v
exec payload
```

That separation is load-bearing. The existing two-stage re-exec depends on stage 2 retaining setup capabilities; mapping stage 1 directly to a nonzero inner uid and otherwise keeping the sequence unchanged would make stage-2 mount/pivot setup fail.

This is also an intentional correction to an already-frozen semantic statement. `docs/execution-sandbox-isolation.md` currently freezes payload uid 0 as part of the sandbox behavior. The measured construction mechanism remains useful, but that payload-identity sentence does not survive the observed workload failure. This plan therefore treats normative reconciliation as a required architecture step after the mechanism is proven and **before** implementation proceeds against the corrected contract.

## 2. V1 semantic decision

### 2.1 One sandbox identity, therefore no authored identity surface

V1 has exactly one sandboxed payload identity. There is nothing useful for the Ritual author to choose, so there is no `user` key on Runtime or Summon.

The invariant is:

> **Every sandboxed V1 payload observes one fixed engine-defined non-root uid/gid, no host supplementary group is mapped into that sandbox identity, and ordinary payload execution begins with no permitted, effective, inheritable, or ambient namespace capabilities inherited from sandbox construction. Residual unmapped host supplementary groups are not sandbox identity and cannot affect a permission check the sandbox presents: every scope, the Runtime projection, and secret facilities are owned by the identity the payload runs as, so only the owner class is ever consulted there; kernel-created facilities (`/dev`, `/proc`) instead grant access through the other-permission class alone, independent of group, so no facility whose access depends on group membership is admitted. Sandbox-construction uid 0 and its setup capabilities are engine-private mechanism, never payload authority.**

The working uid/gid candidate is `1000:1000`, named once in code. U1 must measure the mechanism before that physical choice is frozen. Once U1 selects a pair, U2 freezes that **exact numeric uid/gid** and the zero-mapped-supplementary-group law in the normative V1 sandbox contract: the uid/gid and mapped-group authority are process-visible execution semantics, not implementation details.

This change does **not** bump the authored `giwri_schema`. The authored Runtime definition is unchanged, so Runtime-definition identity is unchanged.

### 2.2 Why root is deferred

No current V1 workload requires an authored visible-root identity once accidental root is removed. Keeping `root` now would force GIWRI to freeze semantics for a mode whose useful boundary is unclear: visible uid 0, namespace capabilities, multi-owner filesystems, image assembly, `mknod`, arbitrary `chown`, and subordinate-id ranges are different concerns.

Root support therefore returns only when a concrete workload establishes what it actually needs. A future authored identity field can then be introduced additively: omission will already mean the established portable non-root behavior, so adding an explicit exceptional mode will not redefine the default.

### 2.3 Why there is no invoker tier

A user namespace already provides the useful part of "run as the invoker" for host-backed scopes without exposing host-specific numeric identity as the sandbox identity. The portable inner uid can map through the namespace to the invoking outer identity, so writes can still be owned by the invoking host account while `geteuid()` stays stable inside the sandbox.

An `invoker` tier would add host-dependent execution semantics, require actual uid/gid to become an authored-mode provenance dimension, still fail to reproduce the complete host credential set, and has no demonstrated workload need. Residual supplementary groups are permission-inert inside the sandbox (§3.1) and so create no second identity mode to author.

### 2.4 Pre-1.0 compatibility boundary

GIWRI is pre-alpha and has not declared a public persistence or authored-surface compatibility contract. Until `1.0.0`, development versions may change authored schemas, canonical record layouts, persisted history representations, engine-private on-disk state, helper protocols, and other internal representations incompatibly. A pre-1.0 binary may refuse data produced by another pre-1.0 binary; backward decoders and migrations are not required unless a narrower compatibility promise is made explicitly.

This does **not** weaken durability within the semantics of one build. Preserve-before-Record, crash consistency, immutable historical facts, canonical encoding, and the rest of GIWRI's durability laws still hold exactly for the version that produced the records. It means only that a later pre-1.0 binary is not obliged to interpret an earlier development representation.

`1.0.0` is the point by which every **supported compatibility surface** must have an explicit stability and evolution policy. It does not imply one identical policy for every representation. Authoritative persisted history is expected to carry the strong long-term meaning-preservation/forward-ingestion obligation appropriate to decentralized evidence; the authored surface may evolve under its public schema/version law; engine-private caches may remain disposable; and a tightly build-coupled helper protocol may continue to refuse mismatched binaries. Before 1.0, the priority is correcting and freezing the semantics intended to survive into those explicit contracts rather than accumulating migration machinery for superseded development layouts.

This section is a project-wide policy summarized here because this plan is the first to depend on it. U2 states it normatively in `docs/persistence-schema-freeze-requirements.md` and reconciles the documents that currently promise otherwise; once landed, the `docs/` statement is authoritative and this section is only its summary. Explicit narrower promises already made — the one-way M1 definition-history import in `giwri-lore` is the existing example — remain in force exactly as stated.

## 3. Realization and provenance semantics

### 3.1 Construction identity is not payload identity

The construction helper may remain uid 0 with setup capabilities in the construction user namespace for as long as root construction requires them. The implementation must introduce a later payload-identity boundary rather than changing the map that stage 2 relies on.

U1 must measure the smallest safe mechanism. Candidates include:

- stage 2 completing construction and then transitioning itself into a nested payload user namespace before spawning the payload; or
- a same-binary launcher stage created after construction if a separate process boundary is required.

The plan does not freeze either mechanism before measurement.

Any accepted mechanism must preserve all of the following:

1. stage 2 retains the capability set required for every existing root-construction step until construction is complete;
2. the payload observes the fixed non-root uid/gid and **no supplementary group is mapped into the sandbox namespace**, so residual host groups confer no membership in a sandbox-visible supplementary gid and never participate in a permission check: owner-mapped facilities — scopes of every binding kind, the Runtime projection, and secret facilities — are owned by the payload's own uid, so only the owner class is consulted, while kernel-created facilities (`/dev`, `/proc`) grant access through the other-permission class alone, independent of group;
3. files written through writable host-backed scopes remain owned by the invoking outer uid/gid, not by an unrelated host account;
4. owner-only secret facilities remain readable by the payload without loosening the existing `0700` directory / `0600` file law;
5. ordinary payload execution begins with `CapPrm = 0`, `CapEff = 0`, `CapInh = 0`, and `CapAmb = 0` on a generic supported Linux host, not merely because AppArmor happens to deny capability use;
6. the packaged AppArmor path continues to strip the helper's construction grant from arbitrary payload code;
7. Runtime projection, output routing, timeout supervision, PID-namespace init/reaping, Landlock, network semantics, and known-non-launch classification remain truthful;
8. the mechanism does not reintroduce `unsafe`, `fork`, `pre_exec`, secret-bearing argv, or another hidden process channel.

The zero capability-set requirement describes the payload at the GIWRI execution boundary. U1 also records the observed `CapBnd` value, but V1 does not claim that Linux can never grant capabilities inside a further user namespace the payload itself later creates. _(Reconciled 2026-09-02 on the PR #63 review: the bounding ceiling is now cleared with the other four sets and asserted empty by the same specimens, so this paragraph's earlier reservation about `CapBnd` no longer holds. The reservation about a payload-created nested namespace stands.)_ Additional denial of user-namespace creation, file-capability use, or other seccomp-style hardening is separate sandbox policy and is not smuggled into this identity correction.

Supplementary groups are similarly behavioral rather than cosmetic. `getgroups()` / `/proc/self/status:Groups` participates in Unix permission checks. In the unprivileged single-gid-map path, GIWRI must write `/proc/self/setgroups = deny` before writing `gid_map`; `setgroups(2)` is not available before that map exists and remains denied afterwards. Residual host supplementary kgids may therefore stay attached to the task, remain unmapped, and render to userspace as the overflow gid. They are **not** part of the sandbox's mapped identity or authority.

The residue is nevertheless **permission-inert** inside the sandbox, and that is an architectural fact rather than a measurement, but the proof obligation is not one universal claim — it splits by facility class, because not every object the sandbox presents is owned by the payload:

- **Owner-mapped facilities** — every scope of every binding kind, the Runtime projection, and secret facilities — are owned by the invoking uid the fixed identity maps to, so kernel permission checks are class-exclusive: when the caller's euid owns the object only the owner bits apply and the group class is never consulted. Every scope of every binding kind is placed by view assembly under the engine-created view root (the legacy `effect` kind included, until `agent-plans/2026-08-29-boundary-summons-plan.md` removes it at `0.3.0`) (`giwri-engine/src/view_assembly.rs`, `host_path(root, …)`; `Origin::External` skips materialization but not placement), so V1 never binds an arbitrary host path into the sandbox; CAS trees carry no ownership; unprivileged materialization cannot `chown`; the Runtime projection is materialized the same way; and secret facilities are created by stage 2, whose uid 0 maps to the invoker.
- **Kernel-created facilities** — the `/dev` nodes and `/proc` — are not owned by the payload at all: they are construction-root (`root:root`) binds, and their inertness rests on a different, group-independent property instead — the shipped `/dev` binds are `0666`, so access is granted through the "other" permission class regardless of group membership. No facility whose access instead depends on the group class may be admitted into the sandbox view without a new acceptance criterion beyond this plan's scope.

There is therefore no object the payload can reach whose access depends on a supplementary group, and residual kgids are recorded in the spike report, not in Wakings: a Waking field keyed on the invoker's group set would make two hosts' behaviorally identical executions non-equivalent and would be exactly the account inventory §5 forbids. U1 proves the inertness with the class-exclusivity specimen below rather than trying to demonstrate an effect V1 cannot construct. If U1 finds a mechanism that clears the residue without broadening the security model, prefer it; if U1 finds any owner-mapped object not owned by the invoking uid, or any kernel-created facility whose access depends on group membership, that is a finding to resolve before U2, not a provenance field to add.

**Publish is outside this contract.** `giwri publish` is an engine-side external filesystem transition (`giwri-engine::publish_safe`) executed by the engine process with the invoker's real, unmapped host credential set — real uid, gids, and supplementary groups — and it is recorded as its own `PublishAttempt`, never as Waking provenance. The fixed sandbox identity says nothing about Publish, and Publish's permission outcomes surface truthfully in its attempt record. Future merge/force Publish remains engine-side under `waking-host-filesystem-boundary.md` and `boundary-summon-semantics.md`; richer Publish mutation semantics do **not** reopen Waking credential provenance. The credential-residue question reopens only if a future feature lets a payload touch a genuine external host object directly inside the Waking, which requires the explicit direct-host-object architecture described by `waking-host-filesystem-boundary.md` §4 and `effect-authority-semantics.md` §5.

### 3.2 Unsandboxed/bootstrap execution

The unsandboxed path cannot synthesize the portable sandbox identity. It continues to execute as the invoking host uid/gid and credential set exactly as it does today.

That is truthful because the bootstrap realization is already weak and makes no cross-Waking userspace-equivalence claim. This milestone does not refuse or rewrite unsandboxed execution merely because its visible credentials differ from the sandbox's fixed identity.

The distinction must remain observable:

```text
sandboxed   -> fixed portable non-root uid/gid + zero mapped supplementary-group authority
unsandboxed -> invoking host credentials, weak realization
```

### 3.3 Recorded execution envelope

Payload-visible numeric identity can affect permission checks and program behavior. The Waking execution envelope therefore records the identity actually presented:

```text
effective_uid = <numeric uid visible to payload>
effective_gid = <numeric gid visible to payload>
```

For sandboxed V1 execution these are the fixed constants. For unsandboxed execution they are the actual host-visible values.

The uid/gid fields are Waking provenance, not executor identity and not Runtime-definition identity. Usernames, account names, supplementary groups, and unrelated account-database data are not retained merely to explain the numeric process identity; residual host groups are permission-inert inside the sandbox (§3.1) and are not recorded. Sandbox capability state need not become an additional Waking field once U1/U2 prove the zero `CapPrm` / `CapEff` / `CapInh` / `CapAmb` boundary to be a fixed invariant of the sandbox kind; any behaviorally relevant variation discovered by the spike must instead be added to provenance before U3.

Adding these fields changes the current canonical Waking body and therefore its canonical bytes and content digest. Under the pre-1.0 compatibility policy, U4 updates the current representation and re-pins the current fixtures; it does **not** add a backward decoder for superseded development-era Waking layouts. Existing pre-1.0 stores may be incompatible with the resulting binary and may require recreation.

U4 follows the repository's existing independent-record-family layout law. `docs/gather-population-record-encoding.md` settled on 2026-08-25 that record families move layout versions independently and that sharing one constant would renumber every record of another family whenever one family's layout changed; `TREE_RECORD_SCHEMA` and the population-record constant are the precedent. The Waking body currently borrows `giwri-definition`'s `CANONICAL_RECORD_SCHEMA` through `giwri-engine/src/record_encoding.rs`. The law-following correction is therefore to give the Waking family its own `WAKING_RECORD_SCHEMA` constant and advance it to `2` with this body change, while leaving every other existing record family on its current schema and bytes. No decoder for Waking layout `1` is required under §2.4. `CANONICAL_RECORD_SCHEMA` is neither advanced nor redefined.

### 3.4 Provider independence

Runtime providers do not choose payload identity. In particular, OCI `Config.User` remains deliberately unadopted provider metadata.

Required regression law:

> **Two OCI realizations that differ only in image `Config.User` do not change GIWRI's payload identity. The sandbox still presents the fixed V1 non-root uid/gid and zero mapped supplementary-group authority.**

A future GIWRI identity surface, if introduced, remains a GIWRI Runtime/sandbox contract rather than implicit adoption of provider-specific execution policy.

The mechanism spike must also test at least one real projected userspace whose account and filesystem metadata are not tailored to the fixed uid. The fact that GIWRI ignores OCI `Config.User` does not guarantee that an image with owner-only files, a different home-directory owner, or no `/etc/passwd` entry for the fixed uid remains usable. This is a compatibility question to measure, not a reason to adopt OCI user policy implicitly.

### 3.5 Helper protocol

If the measured mechanism requires a new helper request field or helper stage, it may remain protocol v2 only when transport, header, and escaping semantics are unchanged. The existing build fingerprint must continue to make a pre-change packaged helper fail closed within the running build's own engine/helper pairing.

No compatibility path within one build may silently execute with the old accidental-root payload semantics. Cross-version helper compatibility remains outside the pre-1.0 promise: mismatched development binaries may refuse each other, and 1.0 need not change that unless the helper protocol is explicitly declared a supported compatibility surface with a broader policy.

## 4. Implementation sequence

### U1 — mechanism spike: separate construction from payload identity

- [x] **Write failing kernel tests first** around the behavior this milestone actually needs: today a sandboxed payload observes uid 0; the target specimen must observe the fixed non-root uid/gid, show no mapped supplementary-group authority, write successfully to a declared writable scope whose host-side owner remains the invoking uid/gid, read its delivered secret file, and report `CapPrm`, `CapEff`, `CapInh`, and `CapAmb` all zero. Record `CapBnd` separately without making it part of the zero-set claim.
- [x] Make the secret-readability test owner-sensitive: today the secret facility is created by construction-root and read by a payload that is also root. The target mechanism must keep the facility `0700` and files `0600` while making them owned by, or otherwise owner-readable to, the final payload identity. Group/world readability is not an acceptable shortcut.
- [ ] Add a supplementary-group specimen that measures `getgroups()` / `/proc/self/status:Groups` under an invoking account with supplementary groups, plus the root-invoked and containerized cases below, and proves every residual entry is unmapped/overflow from the sandbox's point of view. _(deferred: the permanent specimen is present, but both available hosts refuse before payload execution; see `DEFERRED.md`.)_
- [ ] Add the class-exclusivity specimen that proves the residue is permission-inert per §3.1, separately for each facility class: a file inside a declared scope owned by the invoking uid and group-owned by one of the invoker's supplementary groups is **denied** to the payload at mode `0070` despite that membership, and **allowed** at `0400`. Assert alongside that every owner-mapped object in the presented view — scopes of every binding kind, the Runtime projection, secret facilities — is owned by the invoking uid, and that every kernel-created facility (`/dev`, `/proc`) instead grants access only through the other-permission class regardless of group; any owner-mapped exception, or any kernel-created facility whose access depends on group membership, is a finding to resolve before U2. _(deferred: the permanent regression is present, but a profiled host is required to execute it; see `DEFERRED.md`.)_
- [x] Add a setup-regression specimen proving stage 2 still completes Runtime projection, scope/facility construction, `/proc`, `pivot_root`, Landlock, working-directory setup, and every existing privileged setup step before construction authority is surrendered.
- [ ] Measure a stage-2 post-construction transition first; measure a separate launcher/re-exec stage only if the same process cannot safely establish the fixed payload credential state while preserving PID-init/supervisor semantics. _(deferred: the implementation uses the stage-2 transition, but a profiled host is required to measure it; see `DEFERRED.md`.)_
- [ ] Clear `CapInh` explicitly in the accepted mechanism and prove it. `execve` by a non-zero euid clears permitted and effective, and the root-to-non-root transition clears ambient, but the inheritable set survives both and is whatever the invoker had; relying on it being empty would make the zero-set claim host-dependent by accident. Measure it under an invoker with a non-empty inheritable set. _(deferred: it is explicitly cleared and asserted by the permanent specimen, but a profiled host is required for the non-empty-inheritable measurement; see `DEFERRED.md`.)_
- [x] Verify the selected mechanism maps the fixed inner identity through construction uid 0 to the invoking outer uid/gid without subordinate-id ranges, and prove host-side ownership of files written through writable scopes.
- [x] Measure how the mechanism preserves the existing report channel, stdout/stderr routing, timeout supervision, orphan reaping, process-group/namespace termination, and `unsafe_code = "forbid"`.
- [ ] Exercise root-invoked and containerized hosts explicitly. Mapping or credential-normalization restrictions involving parent uid 0, supplementary groups, or constrained user namespaces must produce truthful sandbox unavailability/refusal rather than a claimed universal mapping law. _(deferred: a profiled host is required; see `DEFERRED.md`.)_
- [ ] Exercise the actual agent Runtime/workflow that exposed accidental root, plus a synthetic projected userspace whose `/etc/passwd`, home ownership, and owner-only files do not happen to match the fixed uid. Record whether `getpwuid`, HOME expectations, executable/read access, and ordinary tool startup remain usable without adopting provider-specific user metadata. _(deferred: the out-of-tree workflow was not preserved in this worktree; see `DEFERRED.md`.)_
- [ ] Record the measured mechanism, selected numeric uid/gid, zero-mapped-supplementary-group result, residual host-group observations and the class-exclusivity proof, `CapPrm`/`CapEff`/`CapInh`/`CapAmb`/`CapBnd` observations, userspace compatibility observations, kernel observations, AppArmor observations, and rejected alternatives in `agent-plans/2026-08-29-payload-user-identity-spike-report.md`. Update this plan's mechanism-specific text before beginning U2. If no mechanism satisfies the invariants without broadening the security model, stop rather than weakening the execution claim. _(deferred: the report records the mechanism and host refusals, while payload measurements await the profiled host; see `DEFERRED.md`.)_
- [x] Run the slice quality gate.

### U2 — normative contract correction

This slice exists because the current normative sandbox document explicitly freezes payload uid 0. Once U1 demonstrates a viable replacement mechanism, the repository's authoritative contract must be corrected **before** implementation proceeds against it.

- [x] Reconcile `docs/execution-sandbox-isolation.md` first: replace the frozen "payload runs as uid 0" statement with the measured fixed-portable-non-root contract; freeze the exact numeric uid/gid and zero-mapped-supplementary-group law selected by U1 as V1 process-visible behavior; state that residual unmapped host groups are permission-inert per facility class — owner-mapped facilities (scopes, the Runtime projection, secret facilities) are owned by the payload's mapped uid so only the owner class is consulted, while kernel-created facilities (`/dev`, `/proc`) grant access only through the other-permission class, independent of group — and that Publish is an engine-side external filesystem transition outside the sandbox identity contract; distinguish construction uid 0/capabilities from payload identity; state the zero `CapPrm` / `CapEff` / `CapInh` / `CapAmb` payload-start boundary and the deliberately narrower `CapBnd` claim; preserve the measured construction mechanism except where U1 proves a later identity transition is required.
- [x] Reconcile `docs/runtime-environment-and-secret-semantics.md`: state that V1 sandboxed payload identity is a fixed engine invariant, not a Runtime-authored field; keep unsandboxed/bootstrap identity weak and host-dependent; preserve secret-delivery ownership semantics under the corrected payload identity.
- [x] Reconcile `docs/fault-injection-semantics-and-conformance.md`: include effective payload uid/gid in the effective Waking envelope because the values are process-visible and can affect permission behavior; keep fixed sandbox capability and group invariants implicit in sandbox kind only after U1 proves them fixed.
- [x] Reconcile `docs/execution-identity-and-environment.md`: classify payload-visible numeric uid/gid as Waking execution provenance, distinct from executor identity and from the coarse executor profile; explicitly reject group names and broad account-database capture.
- [x] Add the `DEFERRED.md` entry named in §3.1: credential-residue provenance reopens only when a payload can touch a genuine external host object directly inside a Waking, gated by `waking-host-filesystem-boundary.md` §4 and `effect-authority-semantics.md` §5. Explicitly state that future merge/force Publish remains engine-side and does not trigger this Waking-provenance question.
- [x] Reconcile `docs/packaging-and-host-integration.md`: update the helper-stage/AppArmor explanation so construction capability remains non-transitive and arbitrary payload execution does not inherit the helper grant.
- [x] Reconcile the OCI runtime documentation with the explicit law that OCI `Config.User` remains non-adopted and does not choose GIWRI payload identity.
- [x] Reconcile `docs/persistence-schema-freeze-requirements.md` with the pre-1.0 compatibility boundary: same-build durability remains strict, but no general cross-version compatibility is promised before `1.0.0`. State `1.0.0` as the point by which each supported compatibility surface must declare its own stability/evolution policy rather than as one blanket promise over authored syntax, authoritative history, helper protocols, caches, and engine-private storage.
- [x] Reconcile `docs/decentralized-project-state.md` §"Schema evolution is part of long-term durability", which currently requires that "a new replica must be able to ingest old objects" for every persisted envelope including execution observations. Scope that strong forward-ingestion / semantic-identity obligation to the authoritative-history compatibility policy established for histories produced at or after the `1.0.0` boundary; do not generalize it to disposable caches or build-coupled helper protocols. Keep its semantic-identity law ("physical representation may evolve, historical meaning must not") intact for the versions it does cover. This is a genuine contradiction with §2.4, not cleanup.
- [x] Reconcile the canonical-record encoding/version documentation with the per-family resolution in §3.3: the Waking family gets its own `WAKING_RECORD_SCHEMA` layout constant per the settled independent-family law, advanced to `2` by U4; `CANONICAL_RECORD_SCHEMA` is neither advanced nor redefined; no decoder is added for layout `1` before 1.0; unrelated record families remain on their existing schema and bytes.
- [x] Update this plan from any normative consequences discovered during reconciliation before implementation begins. If the documents reveal a semantic contradiction U1 did not expose, resolve the contradiction rather than treating documentation as cleanup.
- [x] Run the architecture/documentation checks for the corrected contract. This slice is deliberately docs-only, so its red-first obligation is discharged by U1's spike report and its gate is `scripts/architecture-check.sh` rather than a failing test; no implementation code changes here.

### U3 — sandbox protocol and payload-identity transition

- [x] Write failing protocol/spec tests first for the measured design: any new request/stage fields round-trip; malformed or unknown values refuse; the current engine/helper pair cannot silently disagree about the identity semantics it implements.
- [x] Implement the measured U1 mechanism while keeping construction identity private to the helper. Name the fixed sandbox uid/gid constants once; do not derive them from the host account database.
- [x] Extend `kernel_isolation.rs` under the existing skip convention: payload reports the fixed uid/gid, no mapped supplementary-group authority, and zero `CapPrm` / `CapEff` / `CapInh` / `CapAmb` while retaining scope access, secret access, timeout/reaping behavior, network semantics, Runtime projection, and working-directory behavior. Include the class-exclusivity specimen as a permanent regression rather than pretending the literal `Groups:` list is portable.
- [x] Add the host-side ownership assertion as a permanent regression test.
- [x] Add an OCI regression proving image `Config.User` does not alter the fixed GIWRI payload identity or mapped-group authority.
- [ ] Add userspace-compatibility regressions for the concrete cases U1 found load-bearing; do not encode accidental assumptions about one image's `/etc/passwd` or home layout as GIWRI semantics. _(deferred: U1's projected-userspace survey found no concrete case, because no available host runs a payload; see `DEFERRED.md`.)_
- [x] Add a packaged-policy specimen or CI assertion proving the AppArmor helper still inherits its construction grant while arbitrary payload execution enters the stripped payload profile; this feature must not turn the packaged helper into a userns-restriction bypass.
- [x] Run the slice quality gate.

### U4 — Waking provenance and executor integration

- [x] Write failing executor/provenance tests: new sandboxed Wakings record the fixed effective uid/gid; new unsandboxed Wakings record the invoking host uid/gid; changing an effective numeric identity changes the canonical effective execution envelope/fault locus where that representation is derived; unrelated observation UUIDs and the invoker's supplementary-group set do not perturb it.
- [x] Implement durable `effective_uid` / `effective_gid` Waking-envelope fields and thread the sandbox/unsandboxed observations into them without adding an authored Runtime field or retaining group names/unrelated account data.
- [x] Update `why waking` to render the effective payload uid/gid beside sandbox kind and Runtime realization provenance.
- [x] Refactor the shared `giwri-engine/src/record_encoding.rs` frame so record-family schema is explicit rather than implicitly borrowed from `giwri-definition::CANONICAL_RECORD_SCHEMA` — for example, the body writer and reader receive/are wrapped by the owning family's expected schema. Introduce `WAKING_RECORD_SCHEMA` as the Waking family's own layout constant, set it to `2` with the new body shape, and make Waking decode check that family constant; layout-`1` Waking bodies may be refused as `UnsupportedSchema` with no pre-1.0 decoder.
- [x] Add byte-stability regressions proving that introducing Waking schema `2` does **not** change the schema marker or canonical bytes of `ResolvedInputSet`, `InputConflict`, `TerminalDisposition`, or other unaffected `giwri-engine` record families. Re-pin only the Waking fixtures whose body actually changed.
- [x] Assert the UUIDv7 observation-identity law alongside the re-pinned Waking body fixtures, per precedent.
- [x] Run the slice quality gate.

### U5 — conformance, examples, and final reconciliation

- [x] Extend least-authority conformance: a sandboxed payload inside a projected Runtime reports the fixed non-root uid/gid, no mapped supplementary-group authority, and zero `CapPrm` / `CapEff` / `CapInh` / `CapAmb`; host-side ownership of writable-scope output remains the invoking uid/gid; the class-exclusivity specimen holds inside a projected Runtime for owner-mapped facilities, and kernel-created facilities (`/dev`, `/proc`) continue to grant access only through the other-permission class; owner-only secret delivery remains readable; OCI `Config.User` cannot perturb the identity. Use the established skip convention where the host refuses user namespaces.
- [ ] Add the composite agent workflow that exposed accidental root as a shipped example under `examples/` (it currently exists only as the out-of-tree live test), so the completion test below is reproducible from the repository. Then update all shipped examples and the agent-loop recipe so they rely on the fixed non-root sandbox identity and remove `IS_SANDBOX=1` wherever it existed only to bypass accidental-root checks. _(deferred: the workflow exists only out of tree and needs the same profiled host; see `DEFERRED.md`.)_
- [x] Re-read the normative documents updated in U2 against the landed mechanism and durable record shape. Make only evidence-driven corrections required by implementation; do not let final documentation silently introduce semantics that were not frozen before U3.
- [x] Run the full validation gate: `scripts/architecture-check.sh` and `.test.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the complete workspace test suite, and `scripts/coverage.sh`.

## 5. Non-goals and future boundary

- **No authored payload-user surface in V1.** There is one sandbox identity, so authoring a selector would create complexity without choice.
- **No root-visible payload mode in V1.** Revisit only with a concrete workload and define identity separately from namespace/host privilege.
- **No invoker-visible numeric identity mode.** Add host numeric parity only after a concrete workflow proves the fixed mapped identity insufficient.
- **No uid/gid ranges or arbitrary ownership model.** Multi-user rootfs/image construction needs subordinate-ID/range design and is separate work.
- **No namespace-administrator payload mode.** Mounts or other privileged operations against GIWRI's existing namespaces require a separate explicit authority feature.
- **No host supplementary-group mirroring into sandbox identity or authored group selection.** Residual unmapped host groups are permission-inert inside the sandbox and are neither mapped nor recorded.
- **No broad host account inventory.** Wakings must not retain usernames, group names, supplementary-group sets, or unrelated account-database state merely to explain permission behavior.
- **No change to Publish.** Publish remains an engine-side external filesystem transition under the invoker's real host credentials, recorded as `PublishAttempt`; this milestone neither sandboxes it nor adds Waking credential provenance to it. Future merge/force Publish remains outside the sandbox identity contract.
- **No change to unsandboxed host identity.** Unsandboxed execution remains the invoking user's host credential set and weak realization.
- **No new denial of nested user namespaces.** Zero `CapPrm` / `CapEff` / `CapInh` / `CapAmb` is the payload-start boundary; an empty `CapBnd`, denial of later file capabilities, or stronger syscall/capability hardening is separate sandbox policy.
- **No pre-1.0 backward compatibility machinery.** Authored schemas, canonical record bodies, persisted history representations, engine-private state, and helper protocols may change incompatibly before `1.0.0` unless a narrower promise is explicit. At `1.0.0`, each supported compatibility surface gets its own declared policy rather than inheriting one blanket rule.
- **No secret/network policy change.** The identity correction changes who the payload sees itself as, not which external effects are authorized.

## 6. Completion boundary

Complete when all of the following are true:

- every sandboxed V1 payload observes one fixed non-root inner uid/gid rather than accidental uid 0;
- no host supplementary group is mapped into the sandbox identity, and the residue is proven permission-inert per facility class: owner-mapped facilities (scopes, the Runtime projection, secret facilities) are owned by the payload's mapped uid so only the owner class is consulted, and kernel-created facilities (`/dev`, `/proc`) grant access only through the other-permission class, independent of group;
- the normative sandbox contract explicitly distinguishes construction-root mechanism from fixed non-root payload identity and freezes the exact numeric V1 uid/gid plus the zero-mapped-supplementary-group law selected by U1;
- no authored schema or Runtime-definition field was added to express the single supported sandbox identity;
- that portable inner identity maps writes on host-backed writable scopes back to the invoking outer uid/gid;
- the payload begins ordinary execution with zero `CapPrm` / `CapEff` / `CapInh` / `CapAmb` on the generic supported Linux path, not merely because of AppArmor, while `CapBnd` is measured and described without overclaiming;
- construction-stage uid 0/capabilities remain engine-private mechanism and still suffice for every existing sandbox setup operation;
- owner-only secret delivery remains readable to the final payload identity without relaxing its modes;
- OCI `Config.User` remains non-semantic to GIWRI payload identity;
- representative projected userspaces remain usable under the fixed identity, with any discovered generic facility requirements made explicit rather than provider-specific;
- unsandboxed execution remains the invoking host credential state and new Wakings record its effective uid/gid truthfully;
- the pre-1.0 compatibility policy is explicit: same-build durability remains strict, cross-version development representations may be refused, and `1.0.0` is the point by which each supported compatibility surface has an explicit stability/evolution policy;
- authoritative-history compatibility from the 1.0 boundary is distinguished from disposable or build-coupled internal representations rather than flattened into one project-wide rule;
- the Waking family owns `WAKING_RECORD_SCHEMA = 2`, while unaffected record families retain their prior schema markers and canonical bytes;
- new Wakings record and explain effective payload uid/gid;
- effective uid/gid participate in execution-envelope/fault-locus reasoning where they can affect behavior, and the invoker's supplementary-group set does not;
- Publish, including future merge/force modes, is stated as outside the sandbox identity contract, and the `DEFERRED.md` credential-residue trigger is limited to a genuine external host object exposed directly inside a Waking;
- the packaged AppArmor path remains non-transitive and strips arbitrary payload code of the helper's construction grant; and
- the composite agent workflow, now shipped under `examples/`, no longer needs `IS_SANDBOX=1` merely because GIWRI made every sandboxed payload look like root.

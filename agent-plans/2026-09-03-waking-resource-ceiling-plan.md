# Plan: finite `EffectiveResourceCeilings` for every Waking

**Date:** 2026-09-03 (revised 2026-09-05 after review against the landed STDIO and exact-reuse slices; revised 2026-09-06 after second, third, and fourth reviews and owner direction on envelope placement)
**Status:** Not Started
**Scope:** Generalize GIWRI's already-mandatory finite wall-clock ceiling into `EffectiveResourceCeilings`, the generic machine-resource-ceiling sub-component of the already-established effective Waking execution envelope; truth-test the existing `setrlimit` mechanisms before freezing public resource names; pin finite execution-policy defaults; add authored command-Summon ceilings; enforce them on every Waking path; retain exact effective-ceiling provenance and provable limit-hit evidence. Execution-machine concurrent-admission limits and Servitor scheduling are a distinct later design and are not specified here.
**Consumes:** [`docs/architecture-test-contract-assessment.md`](../docs/architecture-test-contract-assessment.md); [`docs/waking-resource-ceiling-semantics.md`](../docs/waking-resource-ceiling-semantics.md); [`docs/control-execution-semantics.md`](../docs/control-execution-semantics.md); [`docs/execution-sandbox-isolation.md`](../docs/execution-sandbox-isolation.md); [`docs/authored-surface-schema.md`](../docs/authored-surface-schema.md); `crates/giwri-exec/src/{activation.rs,waking.rs,exec_records.rs,terminal.rs,reuse_key.rs}`; `crates/giwri-definition/src/{byte_limit.rs,authored_duration.rs}`; `crates/giwri-sandbox/src/{capture.rs,spec.rs,protocol.rs,supervision.rs,unsandboxed.rs,linux_namespaces.rs,bin/giwri-sandbox-helper.rs}`; `crates/giwri-definition/src/ritual.rs`.
**Unblocks:** the V1 per-Waking resource-ceiling commitment; truthful per-Waking resource provenance; stronger cgroup-v2 enforcement/accounting without changing GIWRI's resource ontology; only after this plan is complete, a separate design pass for execution-machine admission and Servitor scheduling.
**Does not implement:** execution-machine concurrent-admission limits or their Servitor/scheduler model; worker pools, scheduler packing, reservations, resource requests, aggregate capacity, queue limits, or mapped-work throttling; LLM/API token, request, turn, tool-call, credit, or dollar budgets; service-specific quota/rate-limit accounting; a dedicated API/agent harness; aggregate graph budgets; GPU-specific accounting; cgroup-v2 deployment itself; arbitrary resource adaptation between retries; ceilings on **provider acquisition** — runtime realization shells out under its own pair of build constants, `INVOCATION_CEILING` (3600 s) and `SAID_CEILING` (64 MiB) in `crates/giwri-exec/src/hermetic_store_tooling.rs`, with no rlimits and no storage bound, so a `nix build` or OCI pull is unbounded machine work caused by the same Activation. Realization precedes the Waking and is not part of its execution envelope, so those two constants are deliberately outside this plan; they are named here so §4's "two constants" reads as the whole of the *Waking* debt, not the whole of the repository's.

## 1. Verified starting facts

- `crates/giwri-exec/src/activation.rs` defines a finite one-hour `DEFAULT_CEILING` when the Summon authors no `timeout` and states that an unbounded Waking is unacceptable. `ActivationPlan::effective_ceiling` resolves authored-or-default wall time. Since 2026-09-05 there is a **second** resolver and a second build constant: `ActivationPlan::capture_mode` resolves each stream's effective byte ceiling against `DEFAULT_CAPTURE_LIMIT` (64 MiB). `docs/waking-resource-ceiling-semantics.md` §4 names the two constants as "the whole of the debt".
- `docs/authored-surface-schema.md` already defines `timeout` as one attempt's wall-clock ceiling and keeps it on the command Summon rather than the Runtime.
- `SandboxSpec` already carries a `BTreeMap<ResourceCeiling, u64>` with mechanism-level slots for CPU seconds, address-space bytes, file-size bytes, open files, processes, and core-file bytes.
- the namespace helper applies every supplied `setrlimit` ceiling, but `docs/execution-sandbox-isolation.md` records that the executor currently supplies none; wall-clock timeout is the only populated product-path ceiling.
- the explicitly weak/unsandboxed implementation does not currently apply the `setrlimit` ceilings, so "every Waking" is not satisfied by wiring only the namespace sandbox. It does already enforce one `EffectiveResourceCeilings` dimension in full: STDIO capture is engine-side and backend-independent, and `crates/giwri-sandbox/src/unsandboxed.rs` opens the engine's FIFO rather than creating a file precisely so no record claims an unenforced capture. That is the worked precedent for "the mechanism enforces, it does not observe".
- the STDIO slice (`giwri_schema = "0.3.1"`, 2026-09-05) landed per-stream capture ceilings enforced by a bounded reader in `crates/giwri-sandbox/src/capture.rs` — the one home of GIWRI's bounded stream reading, shared by the namespace helper transport and the Nix provider transport, which is exactly why the ceiling is backend-independent; `crates/giwri-exec/src/waking.rs` only orchestrates and classifies the breach — the `stdio_capture_limit_exceeded` and `capture_unenforceable` terminal details in `crates/giwri-exec/src/terminal.rs`, per-stream envelope members on the Waking body, and the frozen byte grammar `giwri_definition::ByteLimit`. Items below that this discharged are struck rather than deleted.
- exact reuse substitution landed on 2026-09-05. `crates/giwri-exec/src/reuse_key.rs` digests the whole `EnvelopeSummary` under `REUSE_KEY_LAYOUT = 1`, so the effective wall-clock and per-stream ceilings are already in the key, and **any** widening of the envelope changes every key unless the layout integer advances in the same change.
- `WAKING_RECORD_SCHEMA` is 4 (`crates/giwri-exec/src/exec_records.rs`), advanced most recently for the per-stream envelope members; a superseded development layout is refused, not migrated.
- the sandbox helper's tmpfs mounts (`crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs`: the private root, `/tmp`, and the secrets mount) carry only `mode=` — no `size=` or `nr_inodes=` — so each defaults to half of host RAM and a host-wide inode share, and tmpfs pages are host memory not charged to the payload's `RLIMIT_AS`. The payload's writable surfaces are not "the root": Landlock grants read beneath `/` and full access only to `/tmp`, `/dev`, and the declared writable scopes. `/tmp` is its own tmpfs; `/dev` is a plain directory on the root tmpfs, so a payload can grow the root tmpfs through `/dev` even though the root is otherwise read-only.
- past `CAPTURE_BUDGET_BYTES` (`crates/giwri-sandbox/src/spec.rs`) a semantic capture spills to an engine-owned file (`CaptureMode::Spilled`), bounded per stream by that stream's effective ceiling — the 64 MiB `DEFAULT_CAPTURE_LIMIT`, or any authored slot `limit`, and `ByteLimit` has no upper bound — so the per-Waking spill has no fixed figure and lies outside every sandbox writable scope; the footprint mechanism must bound it rather than assume one. `docs/waking-resource-ceiling-semantics.md` §8 counts engine-owned STDIO capture as resource consumption caused by the Waking.
- the helper protocol header (`crates/giwri-sandbox/src/protocol.rs`) refuses on exact inequality of `PROTOCOL_VERSION` and of `BUILD_FINGERPRINT` — but the fingerprint is `CARGO_PKG_NAME/CARGO_PKG_VERSION`, which is `giwri-sandbox/0.1.0` for every build of every tree while the workspace version stays `0.1.0`, so two builds from different trees **do** reach the request body (`docs/packaging-and-host-integration.md` already says so: the fingerprint "cannot tell them apart within one crate version, so the protocol version does"). What actually forecloses silent ignore of a new ceiling keyword is the closed decoder vocabulary: the `rlimit` arm calls `ResourceCeiling::from_keyword` and refuses an unknown name at `protocol-decode`, before any namespace is created — the same doctrine `docs/execution-sandbox-isolation.md` records for the `runtime` field ("the failure a version bump exists to prevent … is unreachable"). Protocol versions 4 and 5 advanced because *what the payload gets* changed, not because a keyword was added.
- `DEFERRED.md` already tracks cgroup v2 as a future source of tighter CPU/memory/IO limits and accounting, with deployment/delegation unresolved.
- the existing effective Waking execution envelope is already an established architecture concept. This plan fills only its generic resource-ceiling sub-component; it does not introduce a second peer envelope.
- execution-machine concurrent-admission limits and Servitor scheduling are intentionally not designed here. That work starts only after the single-Waking ceiling model is fully defined, implemented, and conformance-tested.

These facts mean the work is an extension and truth-hardening of existing seams, not a new execution subsystem.

## 2. Settled design choices

1. **One resource-ceiling sub-component inside the existing Waking envelope.** The architecture-facing `EffectiveResourceCeilings` lives in execution semantics as a sub-component of the established effective Waking execution envelope. `giwri-sandbox::ResourceCeiling` is a backend translation target, not the public ontology.
2. **Finite effective values before authorization.** A Waking record/authorization never depends on an implicit local default. Every active `EffectiveResourceCeilings` dimension has one resolved finite value before Waking authorization.
3. **Summon contract + pinned execution-policy defaults.** Optional authoring may override finite defaults; omission never means unlimited.
4. **Runtime remains orthogonal.** Resource ceilings are one-attempt contracts like `timeout`, not properties of reusable Runtime definitions.
5. **No silent clamp or degradation.** A host/executor that cannot establish the resolved `EffectiveResourceCeilings` refuses before payload launch.
6. **Retry preserves `EffectiveResourceCeilings`.** Changing a ceiling is an explicit execution change, not an ordinary retry.
7. **Reuse/fault reasoning sees the resource-ceiling sub-component.** Effective resource values participate in the already-established Waking execution contract and fault locus.
8. **Configured limit != observed use != proven limit hit.** All three are separate retained facts.
9. **Generic system resources only.** API economics require a typed higher-level interface/harness and remain outside this plan.
10. **Machine admission is later and out of scope.** This plan bounds one Waking only. Hard simultaneous-execution limits belong to the execution machine/host and will be designed later together with Servitor scheduling policy, including remote execution. No concurrency/admission design begins until this plan is complete.
11. **Mechanism vocabulary is not frozen by enum accident.** The current six `setrlimit` variants are candidates; R0 decides which can truthfully support stable semantic claims before authored keys land.
12. **cgroup v2 is a strengthening backend.** It may later replace/augment individual enforcement mechanisms without changing `EffectiveResourceCeilings` or implying workflow-concurrency semantics.

## 3. R0 — mechanism-truth spike before schema freeze

**Goal:** determine exactly what each existing mechanism can honestly mean at Waking scope.

This slice follows the architecture-test contract: the proof must exercise the layer at which the claim is made. Encoding a ceiling or passing it into `SandboxSpec` is not evidence that the kernel actually bounded the launched Waking; the real mechanism specimen and end-to-end recorded-envelope check are separate obligations. The landed capture transport is the repository's own precedent: the engine holds the read end and reads at most `limit + 1` bytes, so the ceiling is enforced by the mechanism rather than observed after the fact.

Every kernel specimen in this slice runs in a suite whose skipped criteria exit green (`docs/architecture-test-contract-assessment.md` §7 records the reporting defect). A dimension that was never measured on any host must not be able to pass silently: each specimen states its host qualification, and the §7 table gains a row per dimension recording where it was actually measured.

Write focused kernel/process fixtures before adding authored resource keys.

- [ ] Reassert the current wall-clock supervisor over the Waking process tree, **per backend**: on the sandboxed path stage 2 is PID 1 of the namespace and its `kill(-1)` reaches every descendant (`docs/execution-sandbox-isolation.md`), so "entire tree" is true there; on the unsandboxed path `Supervised::terminate_group` issues `kill(-pgid, SIGKILL)` (`supervision.rs:279`, `:383`), and a descendant that calls `setsid` leaves the group and survives — already measured for the sibling tool transport (`hermetic_store_tooling.rs:1719-1744`; `DEFERRED.md:467`, "demonstrably still running"). Under semantics §9 that is an unenforced dimension, not an accepted limit, so the unsandboxed decision in R5 must cover it (the helper-launched form below inherits the group kill only; a `setsid` escapee is refused-by-construction only where PID-namespace teardown exists). Pin timeout terminal classification and cleanup on both paths, and pin the `setsid` specimen on whichever unsandboxed form R5 keeps.
- [ ] CPU-time limit: single process, multi-threaded process, child process tree, catchable/terminal signal behavior.
- [ ] Address-space limit: allocation and mapping cases; record exactly what the mechanism bounds and refuse any "memory" label stronger than measured semantics.
- [ ] File-size limit: multiple writes and multiple files; establish that the claim is per-file if that is all the mechanism proves.
- [ ] Whole-Waking writable-storage footprint: demonstrate that per-file `RLIMIT_FSIZE` does not bound aggregate growth; spike truthful mechanisms for total writable bytes across declared writable scopes, scratch, `/tmp`, `/dev` on the root tmpfs, and the engine-owned capture spill directory, plus file/entry proliferation. The spill is bounded per stream by the capture ceiling but not in aggregate across a Waking or a machine; either count it in the footprint or state explicitly why it is accounted separately. Do not mark bounded-work complete while a payload can exhaust machine storage by creating many individually legal files.
- [ ] Evaluate the three writable surfaces separately, because each has a different mechanism: `/tmp` (its own tmpfs — `size=` and `nr_inodes=` apply directly), `/dev` (a plain directory on the root tmpfs holding five bind-mounted device-node files, which Landlock grants in full — either bound the root tmpfs with `size=`/`nr_inodes=` or narrow the grant to one `PathBeneath` per bound node with `AccessFs::from_file(abi)` — not `from_all`: the nodes are bind-mounted regular files, and `PathBeneath::new(file_fd, AccessFs::from_all(abi))` yields a *partial* `DirectoryAccess` compat result that the helper's best-effort `Ruleset::default()` (`:745`) would degrade silently rather than fail on; the narrowing is otherwise mechanically available today because nothing writes under `/dev` after `confine`), and host-backed writable scopes (bind mounts onto real filesystems — a separate case that may take a different mechanism or a stated refusal). All tmpfs mounts in `giwri-sandbox-helper.rs` currently carry only `mode=`; the secrets tmpfs is among them but is read-only to the payload, so it is not a fourth writable surface.
- [ ] Record that tmpfs pages are host memory not charged to `RLIMIT_AS`: a "memory" claim built on `RLIMIT_AS` alone is defeated by writing to `/tmp`, which is exactly the mislabeling `docs/waking-resource-ceiling-semantics.md` §8 forbids.
- [x] ~~Engine-owned stdout/stderr capture: establish finite per-stream byte ceilings when capture is enabled; prove semantic capture overflow cannot be surfaced as a complete semantic value and diagnostic-only overflow is explicitly marked truncated/incomplete.~~ **[Discharged 2026-09-05 by the STDIO slice.]** Every capture has a finite effective ceiling enforced by a bounded reader (`giwri-sandbox/src/capture.rs`), resolved by `ActivationPlan::capture_mode`, defaulted by `DEFAULT_CAPTURE_LIMIT`. R0 treats it as the worked precedent, not as open work.
- [ ] Open-files limit: descriptor exhaustion and inherited descriptors.
- [ ] Process-count limit: forks and threads under the actual nested-user-namespace identity; determine whether the mechanism is sufficiently Waking-local to expose as a public ceiling or must remain defense-in-depth.
- [ ] Core-file limit: crash specimen with zero ceiling. `docs/waking-resource-ceiling-semantics.md` §8 already leans to "fixed at zero as engine hardening rather than workflow-authored"; the spike confirms or overturns that default rather than reopening it neutrally.
- [ ] Record, for each retained dimension, that it is **in-key** for exact reuse and why, against `reuse_key.rs`'s "process-visible contract and nothing else" law: a `getrlimit`-visible, behavior-changing ceiling is in. Every retained dimension lives on `EnvelopeSummary` (R4), and the key digests `EnvelopeSummary` wholesale, so every one is in-key by placement; there is no out-of-key class in this plan. Core-file zero is `getrlimit`-visible too and is in-key at zero cost: it is a fixed engine constant every substitution source shares, so digesting it changes no substitution decision, and if it ever becomes authored or host-variable it is already where it must be. The body-resident out-of-key precedent — `effective_uid`/`effective_gid` on the Waking body (`exec_records.rs:644-651`), omitted from the key on constancy reasoning (`reuse_key.rs:47-51`) — was considered and not followed, because following it would split one sub-component across two record locations (semantics §1/§10 describe one). "Engine hardening" is not an exemption anywhere in that module and must not be written as one.
- [ ] Descendant inheritance for every retained candidate.
- [ ] Repeat semantic-envelope tests against the explicitly weak/unsandboxed execution path; if a path cannot enforce a retained candidate, prove fail-closed behavior instead.
- [ ] Add a measured table to `docs/execution-sandbox-isolation.md`: semantic candidate, actual kernel mechanism, measured scope, terminal behavior, portability caveat.
- [ ] Amend `docs/waking-resource-ceiling-semantics.md` §8 from candidate vocabulary to the closed first V1 vocabulary.
- [ ] Update `docs/architecture-test-contract-assessment.md` row 19 and its §5.16 Gap paragraph (which still reads "`EffectiveResourceCeilings` does not exist as a type yet" and "engine-owned STDIO capture are unbounded", both false since 2026-09-05), §6.3's "enabled STDIO capture is finitely bounded — open" and "retry preserves identical ceilings — worth an explicit fixture" rows (R7 supplies the fixture), and §8.1's cadence line for 5.16; add a §7 environment-qualification row per `setrlimit`-backed dimension and update the existing cgroup-v2 row, stating the qualification per dimension.
- [ ] Correct the existing statements this work falsifies rather than only adding a new table: `docs/execution-sandbox-isolation.md` frozen-behaviour row 7, the "only the wall-clock ceiling is populated" paragraph, and the `setrlimit` mechanism row; and the `DEFERRED.md` "Waking resource-ceiling enforcement" entry's remaining text.
- [ ] No authored schema change lands before this table is reviewed.

**Stop condition:** if a current `setrlimit` variant cannot support an honest Waking-scoped public meaning, do not expose it merely because the backend enum already exists.

## 4. R1 — execution-layer `EffectiveResourceCeilings`

- [ ] Tests first: the resolver yields the authored value when authored and the pinned default when not, for wall time and for each stream ceiling; a dimension with no enforcement mapping and no refusal path fails the whole-set test; a historical Waking body decodes without consulting either build constant; and a non-regression test — inside `giwri-exec`, since the encoder is `pub(crate)` — asserting the closed member-name set of `EnvelopeSummary::to_canonical_value` (today exactly `ceiling_ms`, `network`, `scope`, `stderr`, `stdout`) so neither retention policy nor any other member can join the envelope, and hence the reuse key, unnoticed (after the widening the set is exactly those five plus the one `EffectiveResourceCeilings` member); the same closed-set assertion is written for `EffectiveResourceCeilings`'s own encoder once it exists.
- [ ] Create `EffectiveResourceCeilings` in `giwri-exec` containing wall time plus the R0-approved closed dimensions, as **one** value with one encoder, placed on `EnvelopeSummary` (R4) rather than as another peer envelope or as members split across two records.
- [ ] Make active fields finite/nonzero where zero would mean "no work"; use explicit policy values where zero is meaningful.
- [ ] Move `ActivationPlan::effective_ceiling` into/behind `EffectiveResourceCeilings` while preserving current timeout behavior.
- [ ] Move the ceiling resolution of `ActivationPlan::capture_mode`'s `Semantic { limit }` arm — and only that arm — into the same resolver, so one policy-resolution seam resolves every effective ceiling and R2 can pin both defaults in one place. The `Diagnostic`/`Discard` arms derive from `diagnostic_capture`, which `docs/waking-resource-ceiling-semantics.md` §5 places outside the reuse contract as a retention decision; they stay where they are so retention policy never enters the envelope or the reuse key. (This is consolidation of a policy seam, not repair of a duplicated invariant: wall time and bytes-per-stream are two dimensions with one resolver each.)
- [ ] Keep `giwri-sandbox::ResourceCeiling` as an enforcement adapter; add one exhaustive conversion from semantic dimensions to backend mechanisms.
- [ ] Add whole-set tests so a semantic dimension cannot be added without either an enforcement mapping or explicit unsupported/refusal path.
- [ ] Ensure `EffectiveResourceCeilings` participates in the existing effective Waking execution envelope and fault locus.

## 5. R2 — finite pinned execution resource policy

- [ ] Tests first: a pinned policy round-trips through admission and resume on a second executor byte-identically; a host maximum below the resolved ceiling refuses before launch and never clamps; `why` distinguishes authored, policy-default, and effective values.
- [ ] Choose the narrowest existing non-secret execution-configuration surface that can pin per-graph-instance resource defaults; do not put defaults on Runtime definitions.
- [ ] Define one finite default for every R0-approved active dimension.
- [ ] Absorb **both** current build constants into the pinned policy: `DEFAULT_CEILING` (one hour) and `DEFAULT_CAPTURE_LIMIT` (64 MiB). A policy surface that pins only the first leaves `docs/waking-resource-ceiling-semantics.md` §4 unmet. Preserve both current values unless evidence motivates a change.
- [ ] Record/pin the normalized effective resource policy at graph-instance admission.
- [ ] Resume on another executor must reconstruct the pinned defaults rather than consult that host's current local defaults.
- [ ] A host/operator hard maximum may refuse a single Waking whose resolved ceilings it cannot enforce; do not turn that fact into a scheduler-capacity or concurrency model, and never clamp the Waking's contract.
- [ ] Add `why` support capable of distinguishing authored value, policy default, and final effective value.

This slice may require a project/config schema change depending on the selected surface; decide that after inspecting the current effective-configuration representation rather than inventing a new file. One surface is disqualified in advance: the machine-local engine configuration the Capture allowlist plan introduces is defined as never influencing captured identity or entering recorded history, and a pinned resource policy is the opposite — it is recorded at admission and reconstructed on resume by another executor.

## 6. R3 — authored command-Summon resource ceilings

Only after R0/R2 have settled vocabulary and defaults:

- [ ] Tests first: located validation for each new key (accepted, malformed quantity, boundary Summon rejection), and normalized-identity tests proving authored spelling is preserved.
- [ ] Add optional command-Summon resource declarations to `giwri-definition`.
- [ ] Keep `timeout` as the existing wall-time spelling unless there is a compelling migration reason; do not duplicate it inside a new resource table.
- [ ] Reuse the already-frozen grammars — `ByteLimit` (`crates/giwri-definition/src/byte_limit.rs`) and `AuthoredDuration` (`authored_duration.rs`) — for every byte and time field; add a count grammar only if a retained dimension needs one. Parsing stays in `giwri-definition`; the executor sees resolved values.
- [ ] Boundary Summons reject per-Waking resource-ceiling authoring because they create no Waking, just as they reject `timeout`, `stdin`, and `diagnostic-capture` today. The enforcement is two duplicated boolean chains in `crates/giwri-definition/src/ritual.rs` (one for Capture, one for Publish), both raising the single `DefinitionErrorKind::CommandFieldOnBoundarySummon` whose one message in `error.rs` **enumerates** the rejected keys and is pinned by a stable-message test — so adding a key edits both chains, the message, and its assertion. Neither chain locates the offending key (both call `value.error(...)` on the Summon table), so the two are byte-identical in condition and outcome and collapsing them loses nothing: fold them into one "Waking-only keys present" predicate shared by both Summon kinds before adding the new keys, with a test that a key rejected for Capture is rejected for Publish by the same code path, and extend the enumerated message and its pinned string.
- [ ] Normalized Ritual identity preserves authored spelling; elaborated/effective execution state carries resolved semantic values.
- [ ] Bump the Ritual-domain schema additively: advance the ritual domain one patch (`0.3.1` → `0.3.2`) and the authored `giwri_schema` constant one patch above whatever row `CURRENT_SCHEMAS` holds when R3 lands; project and fault-overlay domains unchanged. If this lands before the Capture allowlist plan's `0.4.0` row the new row is `| 0.3.2 | 0.3.2 | 0.0.1 | 0.1.0 |`; if after — the likely order, since R3 is gated behind R0 and R2 — it is `| 0.4.1 | 0.3.2 | 0.0.1 | 0.2.0 |`. Add the row and its prose to `docs/authored-surface-schema.md` (which `worked_example.rs` pulls in with `include_str!`, so doc and fixture move together) and extend worked examples/located validation tests. Cross-plan dependency: `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`.
- [ ] Do not add API/model/provider-specific fields.

## 7. R4 — Waking authorization and durable provenance

- [ ] Tests first: a Waking body under the new layout round-trips canonically; a body under the previous layout is refused, not migrated; a widened envelope cannot produce a layout-1 reuse key.
- [ ] Resolve the complete `EffectiveResourceCeilings` sub-component before Waking authorization.
- [ ] Add `EffectiveResourceCeilings` to `EnvelopeSummary`, the existing execution-envelope representation that already owns these facts — **every** ceiling, as one member; not on the Waking body beside it, and not split (owner direction, 2026-09-06: all ceilings are in the envelope; placing any adjacent to it is rejected). Do not introduce a second Waking-envelope authority. The reuse key digests `EnvelopeSummary` wholesale through its one `to_canonical_value` encoder, so anything placed on `EnvelopeSummary` is automatically in-key — and every retained dimension goes there, as one `EffectiveResourceCeilings` member, so the sub-component is one durable value (semantics §1/§10) and one encoder (R1's closed-set assertion). The one-time key churn this causes is absorbed by the `REUSE_KEY_LAYOUT` bump below, which the widening requires anyway. Two precedents are explicitly *not* followed: `EvidenceRetention` lives on `WakingResult` (`exec_records.rs:1508`), not the Waking body — semantics §5/§10 place it "on the Waking's result, beside the evidence it governs" — and a ceiling is a pre-launch authorization fact, not a result; `diagnostic_capture` is on no exec record at all (authored field only, `ritual.rs:1122`). The body-resident constancy precedent (`effective_uid`/`effective_gid`) is discussed under R0. A test asserts the closed member-name set of `EnvelopeSummary::to_canonical_value` is exactly today's five plus the new member.
- [ ] Preserve enough source information to explain authored versus defaulted values without making default origin alter numeric enforcement semantics.
- [ ] Advance `WAKING_RECORD_SCHEMA` from 4 to 5 in the same change that widens the envelope, and update the layout-advancement test in `exec_records.rs`. A pre-bump body is **refused, not migrated**; that is acceptable only because this work precedes schema freeze, which is why this plan is freeze-blocking by construction.
- [ ] Advance `REUSE_KEY_LAYOUT` in the same change: the key digests `EnvelopeSummary` wholesale, so a build computing layout-1 keys over a widened envelope would substitute across contracts it never compared.
- [ ] Update decoders, canonical encodings, whole-set tests, recovery readers, `why waking`, and machine JSON.
- [ ] A historical Waking must remain explainable without consulting the current binary's default constants.

## 8. R5 — enforce the baseline on every Waking path

### Sandboxed namespace path

- [ ] Tests first: for every retained dimension, a negative fixture on the model of `spec.rs`'s `a_ceiling_that_cannot_be_enforced_is_refused` — the backend refuses **before** payload launch and the refusal is distinguishable from a payload failure, on `capture_unenforceable`'s reasoning; and a positive end-to-end fixture that the recorded ceiling equals the enforced one for at least one non-wall-clock dimension.
- [ ] Populate `SandboxSpec.ceilings` from `EffectiveResourceCeilings` for every dimension that maps to a `setrlimit` slot (`SandboxSpec.ceilings` is `BTreeMap<ResourceCeiling, u64>`, `spec.rs:724` — rlimit slots and nothing else).
- [ ] Implement the R0-chosen whole-Waking writable-footprint mechanism in the helper — this is the item that discharges acceptance item 13, which no spike or `setrlimit` item can: `size=`/`nr_inodes=` on the root tmpfs (`giwri-sandbox-helper.rs:336`) and the `/tmp` tmpfs (`:372`), carried in the request as their own protocol fields rather than smuggled through `rlimit`; the `/dev` per-node `from_file` narrowing (`:766`); and, for host-backed writable scopes, either the mechanism R0 found truthful or a pre-launch refusal of any envelope that declares one while the footprint dimension is active. The secrets tmpfs (`:584`) is read-only to the payload and is untouched. Negative fixture: a payload writing many individually legal files under `/tmp` is stopped at the bound and the Waking's terminal classification names the dimension.
- [ ] Assert the helper receives every mapped ceiling.
- [ ] Decide whether extending the `ResourceCeiling` keyword vocabulary advances `PROTOCOL_VERSION` to 6 (`crates/giwri-sandbox/src/protocol.rs`). The silent-ignore failure a version exists to prevent is already unreachable for this change: an old helper refuses an unknown `rlimit` keyword at `protocol-decode` (closed `from_keyword` vocabulary, pinned by the existing unknown-keyword test), and a new helper reading an old request enforces exactly the ceilings that request names. That is the `runtime`-field precedent in `docs/execution-sandbox-isolation.md`, under which the protocol's actual revisions (4, 5) were the moves that changed what the payload receives. Decide against that doctrine — a new keyword alone is not such a move; a change to what the helper does with a ceiling it already accepted would be, and so are the tmpfs `size=`/`nr_inodes=` options and the `/dev` narrowing from the footprint item above, because they change what the payload gets (its writable filesystem view). Since this plan makes at least one such move, expect the answer to be **6**, decided on that criterion and not on the keyword extension — and record the answer under "A packaged helper and the engine must speak the same protocol" in `docs/packaging-and-host-integration.md`. Do not rest the decision on `BUILD_FINGERPRINT`, which is constant across builds within one crate version.
- [ ] Keep wall-clock supervisor and process-tree kill as the outer lifetime bound.
- [ ] Add integration specimens for each retained R0 dimension through the packaged helper path where host support permits.

### Explicit weak/unsandboxed path

Today this path applies no `setrlimit` ceiling (`unsandboxed.rs`), but it already enforces one `EffectiveResourceCeilings` dimension in full: the capture transport is engine-side and backend-independent, and this path opens the engine's FIFO rather than creating a file precisely so a record never claims an unenforced capture. That is the pattern each remaining dimension must either match or refuse.

`unsafe_code = "forbid"` is workspace-wide (`Cargo.toml:118`), so `Command::pre_exec` is unavailable and `setrlimit` between fork and exec cannot be written in the engine — which is exactly what `unsandboxed.rs:19-21` records. The two options therefore cost more than an either/or reads: (A) a *second* packaged helper binary brings its own resolution layering, AppArmor profile, and shadowing warning (`docs/packaging-and-host-integration.md:195-214`, `installation.rs`); (B) refusing every envelope the path cannot enforce, under choices 2/3 (every active dimension finite before authorization) and semantics §9 (no best-effort), makes the development path refuse **every** Waking the moment any non-wall-clock dimension is active — retiring the purpose `unsandboxed.rs:1-6` states. Neither is taken. Pick, pending the owner's confirmation at execution: **(C) reuse the one packaged helper in a no-isolation stage.** The request already carries a `stage` keyword with a closed vocabulary (`protocol.rs:553`, "no such isolation stage" on an unknown one); a new stage applies the approved rlimits and execs the payload with no namespaces, no pivot, and no Landlock. Consequences, stated: it is a `PROTOCOL_VERSION` move (it changes what the payload gets); the AppArmor profile must permit the stage; `SandboxKind::Unsandboxed` stays truthful about isolation (there is none) while the recorded ceilings become enforced; on a host without the helper installed the path **refuses** (option B's honesty, scoped to the host that actually lacks the mechanism, instead of to every host); and the process-tree bound on this stage is the engine's group kill, so the R0 `setsid` specimen must show either that the stage inherits a `kill(-1)`-equivalent or that the escapee is a recorded refusal, not a silent survivor.

- [ ] Implement option C as above: new `stage` keyword, helper-side rlimit-then-exec with no isolation, engine-side selection from `unsandboxed.rs`, refusal when the helper is absent, `PROTOCOL_VERSION` and AppArmor profile updates, and the `setsid` specimen; if the owner overrules C at execution, replace this item with the chosen option's consequences before proceeding, not after.
- [ ] Do not describe weak realization or weaker filesystem isolation as permission for best-effort resource enforcement.
- [ ] Conformance must prove the recorded `EffectiveResourceCeilings` are exactly what was enforced, or that no Waking launched.

## 9. R6 — terminal classification and observed usage

- [ ] Tests first: a provable limit hit carries the typed detail; an unprovable one keeps ordinary signal/exit classification; stdout/stderr prose never changes classification; observed use and configured ceiling are separate fields.
- [ ] Add a closed typed resource-limit detail only for mechanisms whose cause can be established by the executor/backend.
- [x] ~~When semantic STDIO capture lands, add the reserved `execution_failed/stdio_capture_limit_exceeded` terminal detail and per-stream capture facts.~~ **[Landed 2026-09-05.]** `stdio_capture_limit_exceeded` and `capture_unenforceable` are registered in `terminal.rs`; per-stream facts are on the `WakingResult`. R6 adds only the non-STDIO dimensions. Diagnostic truncation alone remains evidence metadata and does not replace the payload's real disposition.
- [ ] Do not infer complete-stream length from a truncated diagnostic fragment unless the capture mechanism actually continued counting discarded bytes.
- [ ] Preserve ordinary signal/exit/infrastructure classification when the backend cannot prove a configured resource ceiling caused it.
- [ ] Never classify from stdout/stderr prose.
- [ ] Retain optional observed-use fields separately from configured ceilings.
- [ ] Keep telemetry samples/nonterminal counters out of authoritative workflow state.
- [ ] Ensure failure-evidence retention remains independent from resource observations.

A cgroup-v2 follow-on can later add stronger group-level observations without rewriting these distinctions.

## 10. R7 — retry, reuse, recovery, and explanation conformance

This slice is the conformance-test half of the plan: every item is a fixture or an assertion, so the tests-first rule is satisfied by the slice as a whole rather than by a leading item.

- [ ] A named multi-Waking fixture asserting two Wakings of one Activation carry byte-identical `EffectiveResourceCeilings` — an explicit equality assertion, not an inference from provenance retention (`docs/architecture-test-contract-assessment.md` §6.3).
- [ ] Recovery reconstructs those ceilings from pinned/recorded state and never re-defaults from a newer binary or host.
- [ ] Changing `EffectiveResourceCeilings` is represented as changed execution context, never an unnoticed retry mutation.
- [ ] Exact substitution compatibility includes every retained dimension (all in-key by placement on `EnvelopeSummary`); a fixture asserts, for each dimension, that changing it changes the key, and for core-file zero that two Wakings with the same constant share a key — rather than restating "according to the frozen rules".
- [ ] `why waking` renders authored/default/effective ceilings and enforcement backend.
- [ ] Historical analysis can compare effective resource-ceiling values without log scraping.
- [ ] A Waking refused for unsupported resource enforcement is visibly different from a payload execution failure.

## 11. R8 — execution-machine admission and Servitor scheduling are deliberately later

There is no concurrency/admission design slice inside this plan.

Only **after R0-R7 and the acceptance gate have completed** should GIWRI open a separate architecture/design pass that jointly treats Servitor scheduling and execution-machine admission. The hard simultaneous-execution ceiling belongs to the machine/host where payloads run, not to a workflow or Servitor identity. A scheduler may use machine-advertised capacity and choose where to propose eligible work; the execution machine remains responsible for enforcing its own admission limit, including under remote management or multiple coordinators.

Until then, this plan must not define or reserve semantics for worker pools, resource requests, reservations, aggregate capacity, queue limits, bin-packing, mapped-work throttling, remote leases, or other concurrent-execution controls. `EffectiveResourceCeilings` answers only how one Waking is bounded, and a Waking is not a capacity reservation.

## 12. cgroup-v2 follow-on

Keep the existing cgroup-v2 deferred item separate.

Once R0-R7 establish `EffectiveResourceCeilings` and baseline enforcement, a spike — outside this plan's TDD obligation, since its output is a measured table and a decision rather than shipped behavior — should:

- [ ] spike systemd delegation versus direct cgroupfs under supported deployment environments;
- [ ] evaluate whole-Waking memory, PIDs/tasks, CPU bandwidth/accounting, and I/O controllers;
- [ ] map stronger mechanisms onto existing semantic dimensions where meanings match;
- [ ] introduce a new semantic dimension only when mechanism and use case justify one;
- [ ] preserve fail-closed behavior when requested stronger per-Waking ceilings cannot be established.

## 13. Acceptance gate

This plan is complete when:

1. every launched Waking has fully resolved finite `EffectiveResourceCeilings` over the active V1 resource vocabulary;
2. those exact ceilings are retained and explainable as part of the existing effective Waking execution envelope;
3. every active semantic dimension has a measured enforcement path or launch refusal;
4. sandboxed and explicitly weak/unsandboxed execution are both truthful;
5. retry preserves `EffectiveResourceCeilings` exactly;
6. recovery never re-defaults historical work;
7. reuse/fault reasoning includes `EffectiveResourceCeilings` as part of the established Waking execution contract;
8. typed limit-hit outcomes are never inferred from application logs;
9. the authored surface contains only generic system-resource ceilings;
10. execution-machine admission limits and Servitor scheduling remain undesigned by this plan and are deferred to a joint architecture pass after this acceptance gate;
11. API/agent economic budgets have not entered the generic command ontology;
12. ~~enabled semantic STDIO capture is finitely bounded and fails typed on overflow rather than truncating into success~~ **[Discharged 2026-09-05]**;
13. whole-Waking writable-storage growth has a truthful finite bound or explicit refusal path beyond per-file `RLIMIT_FSIZE`;
14. the validation section below is complete, including a real-kernel conformance run whose host qualification is recorded.

This gate is an acceptance statement, not an implementation step; the checklist items live in the slices above and in §14.

## 14. Validation

- [ ] `scripts/check.sh` (alias-check and rules-check with their fixtures, duplication ratchet, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`, `scripts/coverage.sh` — 100% function coverage, zero uncovered lines in the LCOV export, the documented ≥99% region threshold)
- [ ] `scripts/dylint.sh` and `scripts/portable-check.sh`
- [ ] real-kernel conformance run on a named host, with its qualification recorded in `docs/architecture-test-contract-assessment.md` §7
- [ ] `docs/roadmap.md`, `DEFERRED.md` ("Waking resource-ceiling enforcement"), and `docs/persistence-schema-freeze-requirements.md` updated when the vocabulary closes; the **Status** line of `docs/waking-resource-ceiling-semantics.md` rewritten, since R0 closes the spike it names as the open gate
- [ ] `cargo clean` in the worktree before reporting completion

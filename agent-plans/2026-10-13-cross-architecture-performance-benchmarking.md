# Plan: Cross-architecture performance benchmarking and optimization archaeology

**Date:** 2026-10-13
**Status:** Not Started
**Scope:** Establish a reproducible, external-comparator performance research track for GIWRI's OCI userspace provisioning, Waking isolation, artifact handling, and incremental graph execution. Study other implementations for optimization techniques and measure where GIWRI's architecture helps or hurts. Benchmarking must not create a new GIWRI runtime dependency, silently relax execution guarantees, or precommit to an optimization.
**Consumes:** `docs/roadmap.md`; `docs/runtime-provider-milestone-sequencing.md`; `docs/runtime-environment-and-secret-semantics.md`; `docs/oci-runtime-cache-integrity.md`; `docs/execution-sandbox-isolation.md`; `docs/storage-and-execution-view-semantics.md`; `docs/execution-identity-and-environment.md`; `docs/observation-timing-semantics.md`; `FUTURE_SCALING_CONCERNS.md`; `agent-plans/2026-08-28-m2.2-o0-oci-tooling-spike.md`; `agent-plans/2026-08-27-m2-sandbox-spike-report.md`.
**Unblocks:** Evidence-based GIWRI-specific performance optimizations; independently reproducible technical comparisons and public performance claims where justified; longitudinal performance-regression observations.
**Does not implement:** A substitute OCI provider, Bollard/Docker SDK integration, container lifecycle semantics, a new execution kernel, a daemon, new graph/storage/history schemas, an external runtime dependency, or any production optimization without a separately reviewed proposal.

## 1. Purpose and scheduling

This is a **future research plan**, not a reopening of the M2.2 provider decision, a V1 release gate, or an implementation authorization. It is separate from the runtime-provider roadmap and from the EAGE workflow-intervention research program. The benchmark can contribute evidence to both, but neither requires a new container architecture.

Two equal outcomes matter:

1. **Optimization archaeology:** discover faster or more resource-efficient mechanisms in other architectures; isolate why they work; determine whether the idea transfers into GIWRI while preserving its semantics and independence.
2. **Demonstration:** rigorously quantify GIWRI's actual advantages, disadvantages, and scaling behavior against relevant tools. Publish negative and null results too.

Do not optimize for a marketing conclusion. A repeatable disadvantage is valuable evidence and a potential engineering target. A result in GIWRI's favor becomes showcase material only after its workload, controls, uncertainty, and feature-equivalence limits are published.

Start the larger campaign when the relevant Waking, OCI, reuse, and mapped-workload paths are stable enough for representative workloads and a reproducible baseline. Small diagnostic microbenchmarks may run earlier when prompted by an actual regression. Neither benchmark data nor a competitor's faster path automatically authorizes changes to a frozen semantic contract.

## 2. Existing evidence, not established comparative results

- The completed M2.2 OCI tooling spike selected `oci-client` + GIWRI-owned verified blob caching + `ocirender` for direct OCI resolution/materialization. It measured Docker pull/create/export at **3,802 + 154 + 233 ms** versus the pure-Rust route at **1,045 + 609 + 58 ms** for its specimen. These were exploratory, differently structured operations on one host, not an apples-to-apples benchmark; the spike explicitly states Docker was **not** rejected for being slow.
- The M2 sandbox spike measured median **2.04 ms** for unsandboxed direct process launch and **9.58 ms** for its sandboxed re-exec composition, approximately **7.5 ms additional latency per Waking**. This was 20 launches per mode in a container on overlayfs, with outliers and substantial environment sensitivity. It is a decomposition clue, not a current GIWRI performance guarantee.
- The current architecture deliberately separates OCI **userspace acquisition/materialization** from GIWRI-owned **Waking execution** (private views, isolation, capability/effect limits, resource enforcement, and durable provenance). A comparison must respect that separation.
- Physical storage representation and some scale migrations are deliberately unfrozen. `FUTURE_SCALING_CONCERNS.md` supplies measurable triggers and preserved invariants; benchmarks should test these rather than treating a speculative redesign as necessary.

These observations provide targets to reproduce and improve, not numbers to quote as fresh measured speedups.

## 3. Comparison taxonomy

Compare **whole execution paths**, not nominally equivalent Rust crate names.

| Track | GIWRI path | External controls / subjects | Main question |
| --- | --- | --- | --- |
| OCI acquisition | `oci-client`, verified cache, `ocirender` | Docker Engine via CLI or Bollard *outside GIWRI*; Podman; `skopeo` + `umoci`; containerd/`ctr` where feasible | How much time, I/O, and memory are spent resolving, downloading, verifying, and materializing the **same pinned image**? |
| Isolated launch | GIWRI sandbox and Waking supervisor | direct process spawn as a *lower-bound control*; Bubblewrap; `runc` / `crun` with an equivalent prepared rootfs; Docker/Podman container start | What is setup cost with each system's actual isolation and lifecycle contract? |
| Repeated local work | repeated Wakings against reused immutable userspace and inputs | repeated process/container launches with pre-provisioned images/rootfs | Which work is repeated unnecessarily? How does overhead accumulate across short tasks? |
| Graph/workflow execution | GIWRI scheduling, private state, incremental reuse, fan-out/gather | a transparent shell/DAG baseline; selected workflow systems only where sufficiently equivalent fixtures are feasible | What does GIWRI buy across a complete workload, including history and reuse? |

Bollard is a Docker Engine API client, **not a distinct container runtime**. If included, it must be labeled as a transport/control-path variant over the same Docker Engine, not counted as an independent runtime competitor. Similarly, `runc` and `crun` are execution mechanisms, not image distribution clients. Do not force a combined one-number ranking across these categories.

The initial core is Linux OCI + Waking; the Nix provider may later receive its own provisioning comparison, but an OCI image and a Nix closure are not presumed identical environments or interchangeable benchmark inputs. Cross-platform runs and macOS's Linux-VM path are additional cohorts, not pooled with Linux-host timings.

External tools belong only to **dedicated benchmark hosts, VMs, containers, or an out-of-tree harness**. They must not be added to the GIWRI workspace's production dependencies, Cargo feature matrix, required CI toolchain, or installation requirements.

## 4. Workload matrix

Use exact immutable OCI references and publish the manifest/platform digest and fixture definition, not mutable tags as performance identities. Include at least:

1. **Tiny rootfs / no-op payload:** isolates invocation overhead and fixed costs; repeat many times.
2. **Small dynamically linked userspace:** validates realistic linker, environment, filesystem, and startup behavior.
3. **Medium/large layered images:** separates transfer, decompression, whiteout/layer application, rootfs publication, and reuse costs.
4. **Read-heavy inputs with shared trees:** makes immutable sharing and materialization cost visible.
5. **Private-edit/write-heavy tasks:** measures copy/private-view cost, write amplification, and output capture.
6. **Fan-out/fan-in DAG with mixed short and long tasks:** reveals scheduling/parallelism costs rather than only median single-launch time.
7. **Incremental second run:** unchanged-input reuse, one-leaf invalidation, and a changed Runtime realization; measure both work skipped and irreducible orchestration overhead.
8. **Bounded recurrent workflow (when available):** repeated semantic Activations, some identical and some new inputs; distinguish retry, recurrence, and exact reuse.

Include workloads where expected useful work is much larger than launch overhead, so short-task wins cannot masquerade as universal superiority. Predeclare work-equivalence checks: exit status, output hashes where meaningful, actual work performed, and required resource/isolation behavior.

## 5. Measurement and fairness contract

For each run, retain a versioned benchmark manifest with GIWRI revision, competitor version/command/configuration, workload and exact artifact identity, host/kernel/CPU/RAM/storage/filesystem, virtualization and security configuration, cache policy, worker concurrency, and measurement-tool versions. Respect `docs/execution-identity-and-environment.md`: collect only the environment dimensions necessary for comparison, not credentials or serial-number fingerprints.

- **Separate cold, warm, and hot states.** Cold includes explicitly defined clean disk/image/cache state; warm means image/rootfs available but no Waking running; hot means repeated launches/reuse on the same prepared state. State exactly which layers are cached (registry, blobs, materialized rootfs, page cache, execution-view data). If true cache eviction is not possible, call the state unknown or partial, not cold.
- **Measure stages and totals.** Resolution/authentication, transfer, verification, decompression/layer application, rootfs publication, execution-view construction, namespace/mount setup, launcher stages, payload, output harvesting, preservation/record admission, and cleanup where observable. Include startup-to-completion wall time and end-to-end workflow time.
- **Record cost dimensions.** Monotonic elapsed time (not subtraction of wall timestamps), CPU time, peak RSS or an explicitly described memory measure, read/write bytes and operations when observable, unique/allocated disk usage, extra processes/syscalls where useful, concurrency and throughput, and variability/outliers. Do not invent precision for unavailable measurements.
- **Interleave and replicate.** Warm up consistently, randomize or block run order, repeat across independent runs/hosts where feasible, retain all samples and failures, and record environmental interference. Report distributions (median, p95, spread and confidence intervals where supported), not only fastest times.
- **Account for feature differences.** Record daemon and privilege requirements, isolation boundaries, network policy, image fidelity, cleanup behavior, failure semantics, provenance, caching/reuse and persistent side effects. A weaker or different contract can be a valid *mechanism lower bound*, but must not be presented as an equivalently safe or semantically equivalent product.
- **Avoid manufactured handicap.** Do not time Docker pulls every time while GIWRI reuses an image; conversely do not claim a warm-path GIWRI win against competitors deliberately configured to recreate containers. Show comparable cold and warm modes, then a separate workflow-native/operator-cost comparison.
- **Disclose harness overhead and failures.** Time the harness itself using a no-op control; failures and timeouts count as observed outcomes, not silently dropped samples. No expensive unattended benchmark jobs should run on default PR CI.

Public benchmark charts must expose both semantic compatibility and the tested operating mode. A feature-normalized comparison and a native-tool workflow comparison answer different questions; publish them separately.

## 6. Optimization archaeology protocol

A faster competing measurement triggers an investigation, **not a dependency change**.

For each candidate optimization, record:

1. **Observation:** reproducible measurement and measured GIWRI bottleneck (profile/trace/stage accounting).
2. **External mechanism:** what the other architecture does differently, grounded in primary docs or source, including any invariant it sacrifices.
3. **Transfer hypothesis:** the smallest GIWRI-owned implementation technique that could capture the benefit; note alternatives, OS dependencies, lifecycle cost, and whether the mechanism would require introducing a resident service or new privilege.
4. **Boundary check:** effect/authority, sandbox isolation, immutable/private views, Runtime realization identity, cache integrity, crash recovery, provenance, and determinism of the engine's own decisions.
5. **Experiment:** independent branch/spike with red-green contract tests, before/after profiles, matched benchmark cohort, regression/complexity cost, and a rollback path.
6. **Decision:** accept, reject, or defer with measured effect, uncertainty, and explicit reason. Add a `FUTURE_SCALING_CONCERNS.md` entry or update its existing measured trigger if the finding is genuinely about scale.

First profiling candidates suggested by existing evidence, **not prioritized implementation commitments**, include re-exec/spawn-chain overhead; repeated rootfs projection and mount setup; OCI blob/rootfs cache use and unnecessary disk I/O; CAS tree walking and materialization; scheduler contention under wide fan-out; and repeated history scans. Any shortcut that weakens enforced boundaries, loses evidence, or makes workflow state mutable by alias is disqualified even if faster.

Do not copy implementation code from competitors casually. Mechanism study is permitted; any separately proposed reuse of source must receive license and maintenance review. GIWRI's default position remains **learn the idea; own the implementation where appropriate**.

## 7. Output artifacts

A future authorized campaign should produce:

- An opt-in benchmark harness and pinned, reproducible external-tool environment, isolated from GIWRI production requirements.
- A workload fixture manifest with exact inputs, outputs, digests, parity/equivalence checks, and intentionally different feature classes.
- Raw per-invocation samples, failure records, command/configuration provenance, environmental metadata, and a versioned derived-analysis script.
- A stage-by-stage cost decomposition and per-workload comparison tables/charts, with uncertainty and fairness disclosures.
- An **optimization hypothesis register** linking each finding to its evidence, candidate GIWRI mechanism, risk, expected benefit, and measured outcome when tested.
- A publishable results summary distinguishing verified architectural advantages, parity, disadvantages, and incomparable capabilities; a clear reproduction procedure.
- A compact historical baseline suitable for re-running after performance-sensitive changes, without treating it as durable kernel history or creating an automatic release gate before variance is understood.

Preserve raw observations; recompute analyses and plots. Benchmark cohorts are analytical data, not new authoritative Waking facts or a reason to add persistence schema.

## 8. Future implementation checklist (requires explicit authorization)

### Phase 1 — Test the measurement contract first

- [ ] Write fixture/conformance tests for workload result equivalence, exact image identity, and required sandbox/authority properties.
- [ ] Write tests for cold/warm state declarations, manifest completeness, failure retention, sample aggregation, and refusal to label incomparable modes as equivalent.
- [ ] Write tests establishing that a no-op measurement control can detect harness overhead and that derived statistics are reproducible from raw samples.

### Phase 2 — Build the external harness and reproducible fixtures

- [ ] Implement an opt-in runner and fixture inventory without adding GIWRI production dependencies, mandatory CI packages, or an alternate execution backend.
- [ ] Add pinned external-tool provision scripts or disposable images with documented platform/privilege requirements.
- [ ] Emit versioned machine-readable raw observations and a deterministic analysis/report command.

### Phase 3 — Run mechanism benchmarks

- [ ] Reproduce the historical OCI spike's specimen with a fully normalized cold/warm comparison and stage timers; retain original spike measurements as historical context only.
- [ ] Reproduce current GIWRI Waking startup costs and compare equivalent/lower-bound launch mechanisms; identify process-spawn, namespace, mount, and payload contributions.
- [ ] Compare read/edit/private-view and rootfs reuse costs at increasing file-tree and image sizes; characterize CPU, memory, I/O, and storage amplification.

### Phase 4 — Run system-level workload comparisons

- [ ] Run short/long, fan-out, and incremental DAG fixtures with explicitly matched contracts or conspicuously labeled native-tool differences.
- [ ] Add recurring and mixed-stochastic workloads once the required GIWRI control features are ready; keep Waking retries distinct from new semantic Activations.
- [ ] Repeat key measurements across at least one independent host/environment cohort, without pooling non-equivalent virtualization or sandbox modes.

### Phase 5 — Extract and test optimization hypotheses

- [ ] Inspect primary-source implementations/docs for measured hotspots, and populate the hypothesis register with technique, proof obligations, and likely tradeoffs.
- [ ] Select one bounded hypothesis only if profiling and a reproducible baseline justify it; put actual GIWRI source modifications into a **separate reviewed implementation plan/branch**.
- [ ] Compare a validated candidate against baseline for performance, operational complexity, and existing behavioral/architecture gates; publish negative results.

### Phase 6 — Validate and publish

- [ ] Validate the harness, fixture parity, raw-data completeness, statistical reproduction, and the independence of all external benchmark dependencies from production.
- [ ] Run relevant repository documentation/architecture and test checks for any touched in-repo tooling; if Rust production changes are later authorized separately, they must pass the complete required formatting, Clippy, tests, and coverage gates.
- [ ] Publish a reproducible report with limitations, uncertainty, observed wins/losses, and specific next optimization investigations; no unqualified "GIWRI is faster" headline.

## 9. Success and stop conditions

The research track succeeds even if competitors win in some regimes, provided it yields reproducible measurements and at least one well-scoped, evidence-based optimization question or defensible comparative conclusion. Do not interpret non-significant differences as parity without appropriate precision, and do not infer that GIWRI's richer semantics make an otherwise unmatched workload fair.

Stop or re-scope a benchmark when source/tool versions cannot be pinned, execution semantics cannot be compared honestly, environmental variance dominates the apparent effect, or a competing tool is available only by granting privileges that change the test's practical meaning. Document the limitation rather than fabricating a result.

**Governing principle:** Study other systems as instruments and sources of ideas; keep GIWRI's execution architecture independently owned. Measure before optimizing, and demonstrate advantages only where the evidence actually supports them.

## Review history

None yet. This is a future, unexecuted plan; the initial evidence cited above remains in its original spike reports.

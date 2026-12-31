# GIWRI — Agent Guidelines

## Repository authority

Treat the current repository as authoritative for GIWRI architecture and implementation. Before changing architecture, persistence semantics, workflow-definition history, execution semantics, or terminology, read the current relevant repository documents first and reconcile changes against them rather than re-deriving the model from prior chat context.

Before proposing architecture changes motivated primarily by scale, read `FUTURE_SCALING_CONCERNS.md`. Treat its current approaches as deliberate present-scale choices unless their stated trigger conditions have actually appeared; preserve the listed semantic invariants when following or revising a migration path.

Treat durable GIWRI authority as an **immutable causal fact graph**, not a mutable current-state database or one globally ordered event log. Explicit recorded relationships define causal order; compatible histories converge by identity-preserving union; legitimate concurrent facts survive; same-identity/different-body input is an integrity failure; and mutable-looking lineage/frontier/analysis state is a derived projection unless a specialist document explicitly says otherwise. Read `docs/causal-history-and-convergence-semantics.md` before changing history merge, causality, replica convergence, current-state projections, or conflict/reconciliation behavior.

Keep implementation, tests, and documentation consistent. Preserve the repository quality gate: 100% line and function coverage, plus the documented region threshold in `scripts/coverage.sh`. The region gate is currently 99% only because of a confirmed LLVM coverage-instrumentation artifact; do not lower it further or use that exception to excuse genuinely uncovered code, and restore 100% regions when the toolchain artifact is resolved.

## Authoritative documents

Read the relevant documents below before changing architecture, semantics, terminology, or persistence in their domain. The `docs/` directory is authoritative; this index groups them by concern.

**For people using GIWRI:**
- `README.md`, `docs/README.md`, `docs/using-giwri.md` — keep these short and plain; link to a design document rather than restating it
- `CHANGELOG.md` — each released version; its section becomes the release notes

**Architecture and roadmap:**
- `docs/roadmap.md` — milestones, V1 release boundary, feature sequencing
- `docs/technical-spec.md` — architecture snapshot
- `docs/engineering-rules.md` — engineering constraints and local gates
- `docs/architecture-freeze-synthesis.md` — freeze decisions and rationale
- `docs/architecture-test-contract-assessment.md` — architecture claims, required evidence classes, conformance gaps, and Reference Ritual test backlog

**Graph model and execution:**
- `docs/control-execution-semantics.md` — control flow, Waking lifecycle, sandbox contract, retry
- `docs/state-transition-and-dataflow-semantics.md` — dataflow, bindings, state transitions
- `docs/boundary-summon-semantics.md` — GraphInstance admission Capture, explicit Capture/Publish Summons, project Capture authority, `publish_ambiguous`, preservation-first Publish
- `docs/boundary-summon-expansion-template-decision.md` — why boundary Capture/Publish Summons may not be expansion templates, and the frozen GatherPopulation schema-1 consequence
- `docs/execution-identity-and-environment.md` — run identity, environment cohorts, UUIDv7 law
- `docs/effect-authority-semantics.md` — Waking external-effect authority; effects are not filesystem bindings; Capture/Publish own persistent filesystem crossings
- `docs/effect-ambiguity-and-retry-semantics.md` — external-effect safety and ambiguous Waking policy
- `docs/execution-sandbox-isolation.md` — kernel-level Waking isolation: namespaces, Landlock, seccomp, composition strategy
- `docs/waking-resource-ceiling-semantics.md` — `EffectiveResourceCeilings` within the effective Waking execution envelope; per-Waking bounded-work semantics and enforcement/refusal boundary
- `docs/waking-host-filesystem-boundary.md` — ordinary Wakings receive engine-constructed private views; Capture/Publish are the normal mutable-filesystem crossings; effect authority does not imply a raw host-path bind
- `docs/fault-injection-semantics-and-conformance.md` — fault families, injection, conformance
- `docs/authored-surface-schema.md` — V1 authored workflow surface
- `docs/ritual-composition-and-alcoves.md` — shared Rituals with typed Alcoves filled statically by project-owned imported Rituals (imported subgraphs); contract, binding, flattened-definition identity, Nix O5; first slice implemented by `agent-plans/2026-12-05-alcove-first-slice.md`

**Storage and persistence:**
- `docs/storage-and-execution-view-semantics.md` — CAS, execution views, storage boundaries
- `docs/storage-validation-and-verification.md` — DRY verification law, shared-primitive architecture
- `docs/portable-tree-and-effect-semantics.md` — tree identity carries OS-agnostic intent flags only; per-OS Capture/Publish codecs; mutation adjusts only flag-governed bits
- `docs/persistence-schema-freeze-requirements.md` — schema freeze criteria and policy
- `docs/definition-revision-store.md` — `giwri-lore` Ritual-history facade: project binding, derived selection, verify

**History and identity:**
- `docs/causal-history-and-convergence-semantics.md` — causal partial order, identity-compatible history join, concurrency, projection semantics, consistency vocabulary, and formal proof obligations
- `docs/workflow-definition-lineage.md` — revision history, lineage, provenance
- `docs/history-identity-vocabulary.md` — Grimoire/Bloodline/Scion/Chronicle/Quill/Strand vocabulary
- `docs/bloodline-advancement-semantics.md` — Bloodline advancement freeze
- `docs/ritual-revision-tethering-semantics.md` — tethered/untethered ancestry placement
- `docs/principal-and-invocation-provenance.md` — principal identity, invocation cause, attribution strength
- `docs/operation-message-semantics.md` — operation messages as annotation, not control
- `docs/semantic-value-and-slot-model.md` — proposed generic semantic values/slots including canonical JSON
- `docs/vigil-interaction-contract.md` — proposed transport-neutral Manual Gate/Vigil interaction envelope
- `docs/observation-timing-semantics.md` — wall-clock timestamps, clock quality, duration model
- `docs/decentralized-project-state.md` — project state convergence, evidence merge
- `docs/project-state-lineage-and-selection.md` — project-state lineage and experimental ancestry
- `docs/experimental-version-control.md` — GIWRI as experimental version control

**Mapped expansion and gather:**
- `docs/mapped-expansion-runtime-semantics.md` — runtime Expansion/Gather: order of facts, site failure, records, the directory a Gather consumer reads, resume
- `docs/gather-population-record-encoding.md` — population record encoding (schema 2, frozen; schema 1 retired)
- `docs/gather-population-record-sketch.md` — population record design sketch
- `docs/gather-projection-and-materialization-semantics.md` — gather projection and materialization
- `docs/definition-bundling-and-continuation-semantics.md` — bundling and continuation

**Lifecycle and reclamation:**
- `docs/interment-resurrection-convergence.md` — Interment, resurrection, convergent history
- `docs/retention-residency-and-archive-semantics.md` — retention, residency, archive
- `docs/payload-release-and-cremation-semantics.md` — payload release and Cremation
- `docs/reconstruction-fidelity-metric.md` — reconstruction fidelity metric

**Research and tooling:**
- `docs/research/empirical-agentic-graph-engineering.md` — EAGE thesis and research framing
- `docs/research/eage-paper-and-preliminary-results-plan.md` — paper plan
- `docs/research/empirical-graph-literature-review-agenda.md` — literature review agenda
- `docs/research/workflow-tooling-failure-matrix.md` — workflow tooling failure matrix
- `docs/research/workflow-tooling-failure-matrix-research.md` — failure-mode research
- `docs/research/corpbook-code-review-workflow-analysis.md` — Corpbook workflow archaeology; historical, not current design; the motivating case for nested fan-out
- `docs/user-stories.md` — user stories
- `docs/gui-visual-design.md` — GUI visual language, rendering posture, and responsive interaction design
- `docs/developer-tooling.md` — `giwri-dev` self-inspection interface
- `docs/packaging-and-host-integration.md` — install layout, the sandbox helper's AppArmor profile, helper path resolution
- `docs/lore.md` — lore guide (thematic prose rules)

**Other project-root files:**
- `DEFERRED.md` — explicitly deferred work with context and prerequisites
- `FUTURE_SCALING_CONCERNS.md` — deliberate current-scale tradeoffs, measurable migration triggers, and invariant-preserving migration paths; consult before scale-driven redesign
- `agent-plans/` — dated implementation plans (see Planning section below)

## Planning

- **Always store implementation plans in `agent-plans/`** at the project root. Prefix filenames with the date in `YYYY-MM-DD` format, for example `2026-08-25-storage-validation-verification-refactor.md`.
- Every plan must begin with a title and these metadata lines:

  ```text
  # Plan: <descriptive title>

  **Date:** YYYY-MM-DD
  **Status:** Not Started | In Progress | Complete
  **Scope:** <high-level system-design summary, not merely a file list>
  ```

  Use `**Consumes:**`, `**Unblocks:**`, and `**Does not implement:**` when they materially clarify dependencies and boundaries.
- **A plan that is sound but no longer needed moves to `agent-plans/shelved/`** rather than being deleted or left indistinguishable from active work. It keeps `**Status:** Not Started`, gains a `**Shelved:**` line naming what displaced it and what would bring it back, and is authorized by being moved back out. This is not `DEFERRED.md`, which records what is owed; a shelved plan is not owed. See `agent-plans/shelved/README.md`.
- **Do not start executing a plan until the user explicitly authorizes it.** Writing or revising a plan is a proposal, not permission to implement it. After presenting the plan, wait for an explicit instruction such as “start the plan”, “execute it”, “go ahead”, or “do it” before changing implementation code or running implementation work.
- **Every implementation plan must include an implementation checklist** using `- [ ]` items grouped into numbered phases or steps.
- **Tick each checklist item immediately after completing it, before starting the next item.** Change `- [ ]` to `- [x]` as work progresses; do not batch checklist updates at the end.
- If a planned item cannot be completed and is deferred, leave it unchecked, append `_(deferred)_`, and add an entry to the project-root `DEFERRED.md` **before continuing to the next planned item**. The deferred entry must state what was deferred, why, and which plan contains the full context.
- **Use red-green TDD for implementation plans.** The first numbered implementation step must specify the tests to add first, organized by unit/behavior and covering the happy path, relevant failure modes, and invariants that must not regress. Write those tests before implementation. The final numbered implementation step must run the required validation suite and fix failures.
- For Rust changes, the final validation step must include the repository architecture checks, formatting, pedantic Clippy with warnings denied, the complete workspace test suite as appropriate, and the repository coverage gate defined by `scripts/coverage.sh`.
- Plans should state explicit non-goals when adjacent architecture is intentionally excluded. Do not silently broaden a bounded plan into neighboring schema, terminology, storage, or execution work.
- When a plan is complete, set `**Status:** Complete` only after all non-deferred checklist items and required validation are complete.

## Agent worktree hygiene

Build artifacts are the dominant disk cost of multi-agent work: each worktree's `target/` holds a full workspace build (~2 GiB), and `scripts/coverage.sh` adds a second instrumented build tree, so a worktree that ran the full gate holds roughly two complete builds. The host volume has limited headroom, and exhaustion fails builds mid-gate with misleading errors.

- **Every agent working in a disposable worktree must run `cargo clean` after its final validation gate**, once its revision is recorded and before reporting completion.
- A coordinator dispatching agents should check free disk before each dispatch and sweep first when below ~15 GiB.
- Once a slice's branch is pushed and reviewed, remove the agent worktree entirely (`git worktree remove`), not merely its `target/`.
- **Sequential agents on one host should share a build directory.** `export CARGO_TARGET_DIR=$HOME/.cache/giwri-target` collapses N worktrees' build trees into one and makes each successive gate a warm build rather than a cold one. This is the largest single lever on disk: the cost of multi-agent work is per *worktree*, not per revision.
- Do not point multiple **concurrent** agents at one shared `CARGO_TARGET_DIR`: concurrent cargo invocations serialize on the build-directory lock, and a shared tree also thrashes when two revisions alternate through it. Concurrency and sharing are the trade — pick one per dispatch and say which.
- The workspace's `test` and `dev` profiles carry `debug = "line-tables-only"`, which measured a 2.8 GiB build tree down to 1.7 GiB (4.5 GiB to 2.9 GiB with coverage) at no cost to build time or to the coverage gate. Backtraces keep their file and line; only an interactive debugger loses anything.
- `scripts/check.sh` disables incremental compilation by default, because a gate build is thrown away and `target/*/incremental` is a large fraction of what a build tree costs. Set `CARGO_INCREMENTAL=1` in the environment to restore it for a local edit-run loop.

## Refactoring and shared invariants

When refactoring behavior that is intended to remain semantically unchanged, preserve the existing behavioral contract with tests before replacing the old path.

For fundamental GIWRI storage and identity invariants, prefer one canonical implementation used by all callers rather than equivalent duplicated checks. In particular, exhaustive verification should traverse and compose the same trusted storage primitives used by ordinary engine operations; it should not maintain a parallel implementation of hashing, decoding, identity construction, key matching, canonicalization, or record validation.
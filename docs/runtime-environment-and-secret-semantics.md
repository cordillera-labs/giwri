# Runtime environment and secret semantics

**Status:** normative architecture decision; implementation planned for Milestone 2.1  
**Scope:** named Ritual runtimes, runtime realization, runtime-provider boundaries, non-secret process environment, secret requirements and delivery, provenance, sandbox composition, and the migration of unsandboxed execution into the runtime model  
**Non-goals:** implementing a package manager, container runtime, Nix evaluator, OCI registry client, automatic host-runtime reconstruction, exact-reuse policy, graduated network filtering, remote execution, or a permanent secret-provider ecosystem

GIWRI Milestone 2 proved that a Waking can be authorized durably, given a private execution view, isolated by the kernel, observed, and recorded truthfully. That work exposed a missing layer: a process does not run on filesystem inputs alone. It also needs executable userspace, libraries, support data, an explicit process environment, and sometimes credentials.

This document freezes that layer without making GIWRI a package manager or container system.

> **A Runtime names the reusable execution environment and ambient authority from which a Waking is realized. A Summon selects a Runtime; its semantic inputs and outputs remain ordinary graph dataflow.**

The public term is **Runtime**. GIWRI does not introduce a lore-specific synonym for a concept for which ordinary engineering language is already precise.

---

## 1. Why Runtime is separate from the execution view

The existing execution view answers questions such as:

- which immutable workflow values are visible to this Waking;
- which filesystem regions are read-only;
- which inherited regions are privately editable;
- which namespaces begin fresh;
- which external mutable paths are explicit effects.

It does not answer:

- where `python`, `bash`, `git`, a compiler, or an agent CLI comes from;
- where dynamic loaders and shared libraries come from;
- which language packages or runtime support files exist;
- which CA roots, resolver support, or other userspace facilities are present;
- which non-secret environment variables the process receives;
- which credentials are made available to this Waking.

These concerns compose, but they are not one concept.

Conceptually:

```text
Runtime realization
    executable userspace
    runtime dependencies
    non-secret environment
    ambient capability envelope
    ephemeral secret injections
              +
Waking execution view
    semantic inputs
    private edit/create/scratch state
    explicit effect bindings
              +
GIWRI sandbox controls
    process isolation
    network enforcement
    resource ceilings
    output routing / observation
              =
Effective Waking envelope
```

The runtime supplies executable machinery and ambient authority. Workflow inputs supply semantic values being computed over.

> **Runtime machinery is not workflow input merely because the process depends on it.**

---

## 2. Rituals declare named Runtimes

A Ritual may declare one or more named Runtime definitions. Every executable Summon resolves to exactly one Runtime definition.

A simple Ritual may declare one Runtime and use it everywhere. A least-authority Ritual may declare several and select the minimum environment appropriate for each Summon.

Illustrative authored shape, not yet frozen syntax:

```toml
[ritual]
default-runtime = "offline"

[runtime.offline]
source = { nix = "./runtime#offline" }

[runtime.agent]
source = { nix = "./runtime#agent" }
capabilities = ["network"]
secrets = ["agent-api"]

[runtime.publish]
source = { nix = "./runtime#publish" }
capabilities = ["network"]
secrets = ["github", "ci"]

[ritual.summon.repair]
runtime = "agent"
timeout = "15m"

[ritual.summon.test]
runtime = "offline"

[ritual.summon.open-pr]
runtime = "publish"
```

The exact authored spelling remains an implementation surface decision for Milestone 2.1. The semantic commitments are:

1. Runtime definitions are named within the pinned Ritual revision.
2. A Ritual may name one default Runtime.
3. A Summon may explicitly select another Runtime.
4. Elaboration resolves the default so every executable Summon has an explicit effective Runtime reference.
5. Runtime names are author-facing references, not mutable execution-time aliases.
6. A graph instance pins the exact Runtime definition selected for every Summon before execution.
7. A Summon selects a Runtime by name and does not restate, narrow, or extend that Runtime's declared authority.
8. The Summon keeps only per-attempt authored keys that are not part of the reusable environment envelope, of which `timeout` is the V1 instance.

Changing the meaning of a Runtime name after a graph instance begins must not silently alter resumed Wakings.

### 2.1 Retirement of the per-Summon `runtime` block

The frozen `0.1.0` authored surface declares a per-Summon inline table `[ritual.summon.<x>.runtime]` carrying `capabilities` and `timeout`. That block is **retired**. Its two members separate by nature rather than moving together:

- `capabilities` describes reusable ambient authority and moves to named Runtime definitions (§7);
- `timeout` describes one attempt's wall-clock ceiling, which is an Activation/attempt concern rather than an environment concern, and therefore stays authored on the Summon — as a plain Summon-level key, not inside a surviving inline table.

> **A Summon selects a Runtime; it never narrows or extends the selected Runtime's authority. A Summon that needs less authority selects a smaller Runtime.**

Per-Summon narrowing and per-Summon extension are both excluded from V1. Narrowing would reintroduce two places where effective authority is declared, and the whole value of moving capabilities to the Runtime is that a reader can answer "what ambient authority does this process have?" by reading one named definition. The least-authority idiom is therefore declaring more Runtimes, not qualifying one Runtime per call site. That is exactly the shape §12's conformance specimen already uses.

Retiring the block is a **ritual-domain schema change**: the authored surface moves to `giwri_schema = "0.2.0"` with the `ritual` domain version advancing and the other domains held where they are unless their own surfaces change. Because the domain version lives inside the digested normalized bytes, **every normalized-Ritual identity changes across the bump, and therefore every elaborated-graph identity changes.** No durable history exists in the wild, so this costs nothing now; it is stated plainly because it is exactly the cost the append-only schema table exists to make legible, and it is the same statement the `0.1.0` bump made.

---

## 3. Runtime definition and Runtime realization are distinct

A **Runtime definition** is authored configuration in a pinned Ritual revision. It describes requirements and provider input.

A **Runtime realization** is the concrete executable environment obtained for an actual Waking/executor context.

Conceptually:

```text
Runtime definition
    source/provider declaration
    non-secret environment
    declared capabilities
    secret requirements
    platform constraints
          |
          v
Runtime provider
          |
          v
Runtime realization
    stable realization identity where available
    executable userspace projections
    effective non-secret environment
    effective platform/runtime metadata
    provider provenance
          |
          v
Waking sandbox
```

This distinction permits one stable GIWRI execution model over several mature environment-construction systems.

A Runtime realization does **not** have to be represented internally as one conventional root filesystem tree. Provider-specific physical representation may differ provided GIWRI can establish the required executable userspace and record the realization truthfully.

---

## 4. GIWRI consumes runtime providers; it does not reimplement them

The provider boundary is intentionally narrow.

> **GIWRI composes mature tools at narrow interfaces. It owns the semantics that make the composition an empirical execution system; it does not reimplement the tools that already know how to build, package, store, or execute software.**

A runtime provider owns the work natural to that ecosystem, including as applicable:

- resolving/building userspace;
- computing dependency closure;
- fetching or constructing packages/images;
- provider-native caching;
- provider-native reproducibility and lock/pin mechanisms;
- producing the filesystem/store projections and metadata required to execute the result.

GIWRI owns:

- Runtime selection by the Ritual/Summon;
- exact effective Runtime definition and realization provenance on the Waking;
- semantic inputs and outputs;
- private execution-view construction;
- capabilities and effect authority;
- secret selection and injection;
- network/isolation/resource policy;
- Waking authorization, retry/recovery, evidence, and causality;
- future exact-reuse compatibility over the effective execution envelope.

The first long-term provider targets are **Nix** and **OCI/container-image tooling** as peers, not as GIWRI semantics.

### 4.1 Nix provider

GIWRI should ask ordinary Nix tooling to realize a declared environment/closure and expose the resulting immutable store paths or provider-produced environment to the Waking.

GIWRI must not implement a Nix evaluator, dependency-closure engine, or synthetic FHS reconstruction merely to support Nix.

Nix-shaped runtimes may remain Nix-shaped when that is the simplest correct execution mechanism.

### 4.2 OCI provider

GIWRI should ask established OCI/container tooling to resolve, fetch, verify, and unpack or snapshot an image into an executable userspace realization.

GIWRI must not make OCI layer formats, registry protocols, whiteout handling, image indexes, or container orchestration into workflow semantics.

OCI is a runtime source/provider ecosystem. The Waking still runs under GIWRI's own execution lifecycle and sandbox policy.

### 4.3 Future providers

Other providers may be added if real workloads justify them. The executor and Waking lifecycle should depend on the provider-neutral realization contract rather than on Nix or OCI APIs.

---

## 5. Automatic host-runtime reconstruction is not required

GIWRI does not initially attempt to inspect an arbitrary host installation and infer a complete hermetic Runtime from it.

That problem includes difficult cases such as:

- dynamic loading (`dlopen` and plugin systems);
- interpreter package discovery;
- subprocesses discovered only at runtime;
- `/usr/share` and locale data;
- NSS/resolver configuration;
- certificate roots;
- compiler toolchains;
- Java/classpath-style dynamic environments;
- GPU userspace/driver compatibility;
- arbitrary application configuration.

A future empirical tool may attempt to observe and Capture a host-derived Runtime when a concrete use case justifies it. Such a tool would be a convenience/provider experiment, not a prerequisite for GIWRI execution correctness.

> **GIWRI does not infer a complete runtime environment from an arbitrary host installation. Runtime construction is supplied by explicit runtime providers.**

---

## 6. Unsandboxed execution is the bootstrap Runtime realization

Milestone 2 exposes an explicit unsandboxed development execution path. Milestone 2.1 should move that behavior underneath the Runtime abstraction rather than preserve it as a permanent top-level alternate execution model.

An unsandboxed Runtime realization means the payload executes against the host userspace without GIWRI's kernel filesystem/process confinement.

It must still pass through ordinary Runtime resolution and Waking recording so that GIWRI can retain truthful facts about:

- the selected Runtime definition;
- the realization class (`unsandboxed` / host userspace);
- explicitly constructed non-secret process environment;
- requested secrets and which declared deliveries were resolved;
- declared capabilities;
- the absence of enforceable filesystem/process confinement;
- relevant coarse host/runtime provenance.

Unsandboxed execution is suitable for early development and tests. It is not a hermetic Runtime and must never be represented as one.

GIWRI may still choose not to inject a credential into an unsandboxed Waking, but it cannot claim that the process lacks access to equivalent host credentials through ambient filesystem/process access. Least-authority guarantees therefore require a sandboxed Runtime realization.

The existing `--unsandboxed` CLI may remain temporarily as migration sugar or a development override, but the architectural endpoint is one Runtime-selection path rather than two unrelated execution systems.

---

## 7. Runtime capabilities belong to the reusable environment envelope

Capabilities such as network access describe ambient process authority and therefore naturally compose with the selected Runtime.

A least-authority Ritual may therefore separate environments such as:

```text
Runtime "agent"
    network
    agent-service credential
    no GitHub credential

Runtime "offline-test"
    no network
    no credentials

Runtime "publish"
    network
    GitHub/CI credential
    no model-service credential
```

This prevents a general agent process from receiving publishing credentials merely because a later workflow step needs them.

Capabilities live **exclusively** on the Runtime definition. There is no per-Summon capability list, no per-Summon narrowing qualifier, and no per-Summon extension qualifier in V1 (§2.1).

Attempt-specific resource ceilings, retry/reuse policy, semantic bindings, and output contracts remain Summon/Activation concerns unless later evidence justifies reusable Runtime defaults for some of them. `timeout` is the V1 member of that set and stays authored on the Summon.

### 7.1 The `ambiguous_retry` default derivation across the Runtime reference

The frozen `0.1.0` surface derives a Summon's effective `ambiguous_retry` policy from declared external-effect authority, and reads capabilities off the Summon to do it. Moving capabilities to the Runtime moves *where the derivation looks*, not *what the derivation is*.

Restated:

1. Elaboration resolves the Summon's Runtime reference first — default or explicit — so every executable Summon has an exact pinned Runtime definition before any authority is derived.
2. External-effect authority is then derived from the union of two declarations: any `effect` binding on the Summon, and any capability on the **resolved** Runtime definition whose class is effect-capable.
3. The effective policy follows unchanged: an explicit authored `ambiguous_retry` on the Summon wins; otherwise the default is `unsafe` when external-effect authority is present and `safe` when it is not.

This remains **one derivation with one implementation**. The Runtime reference is resolved before the derivation runs; the derivation itself does not grow a second branch, and no caller may recompute effective authority for itself.

The authored-versus-effective recording rules carry over unchanged across the reference:

- the normalized-definition record carries `ambiguous_retry` only when it was authored, because that record digests what was written and because provenance must be able to say that an explicit declaration — not a default — governed replay;
- the elaborated graph carries the effective value always, alongside the pinned Runtime-definition reference the derivation consumed, so the effective policy stays explainable from the record without re-resolving a name whose meaning may since have changed.

The capability vocabulary stays closed for the same reason it was closed at `0.1.0`: an open string list cannot be classified as effect-capable or inert without guessing, and guessing is what the effect-ambiguity invariants forbid. Widening it remains a schema-version change, not a parser relaxation.

Network authority and a usable network userspace environment are separate facts. A granted network capability authorizes network reachability; the Runtime provider is responsible for supplying any userspace facilities the program needs, such as CA roots or resolver support. GIWRI must not silently copy arbitrary host configuration merely because network authority is granted.

---

## 8. Secrets are ephemeral runtime injections, not graph values

A Runtime may declare named secret requirements. The definition names a secret reference/requirement and a delivery adapter; it does not contain the secret value.

Illustrative authored shapes, not frozen syntax:

```toml
secrets = [
  { ref = "agent-api", env = "OPENAI_API_KEY" },
  { ref = "github", path = "/run/secrets/github-token" },
]
```

The first minimum delivery adapters should be:

- process environment variable;
- ephemeral file visible only inside the Waking.

Additional delivery adapters require concrete workflow evidence. Anonymous-memory delivery — `memfd`/file-descriptor passing, which would avoid a filesystem path entirely — is recorded here as a **deferred future third adapter**. It is attractive precisely where the bootstrap realization is weakest, but it is not designed now and nothing in M2.1 may assume it exists.

### 8.0 Where an ephemeral secret file lives

The file adapter is only as safe as its placement, so placement is a law rather than an implementation convenience. It differs by realization because the two realizations have genuinely different protections available, and the law states both honestly.

**Sandboxed realizations.** The secret file is delivered under a GIWRI-created sandbox facility path on the sandbox's own private `tmpfs` — the same class of minimal facility as the sandbox's `/proc`, `/dev`, and `/tmp`. It therefore:

- never touches the host filesystem;
- dies with the mount namespace, needing no separate deletion step to be correct;
- lies outside every declared scope and is structurally invisible to the alias walk, so it can never be resolved as a workflow path;
- is never a harvest candidate, because it is not in any harvestable projection to begin with.

Exclusion from harvest is thus structural rather than a filter applied to a path that would otherwise qualify.

**The unsandboxed bootstrap realization.** There is no private namespace, so placement and cleanup are the only protections available. The file is delivered into a tempfile-managed directory created with mode `0600` (owner-only) that lies:

- outside every declared scope of the graph instance;
- outside the project root;
- outside GIWRI's engine-private roots (CAS, RecordRegistry, administrative state).

Its removal is part of the Waking's **recorded cleanup outcome**, not a best-effort afterthought: whether ephemeral delivery state was removed is a fact the record carries, in both realizations.

> **An ephemeral secret file is never inside a declared scope, never inside the project or engine-private roots, and never reachable by the alias walk. Its removal is recorded, not assumed.**

**Accepted weakness.** If the engine is `SIGKILL`ed between delivery and cleanup, the unsandboxed bootstrap can leave the file on the host filesystem. This is documented as an accepted weakness of an already-weak realization rather than repaired: the bootstrap realization makes no least-authority claim in the first place (§6), and a process running unsandboxed on that host can reach equivalent host credentials regardless. The sandboxed realization has no equivalent residue, because the tmpfs dies with the namespace. Least-authority guarantees therefore continue to require a sandboxed Runtime realization.

A secret requirement is **not** an immutable workflow value. It cannot be routed downstream through ordinary slot/dataflow references merely because a Waking received it.

> **Secrets grant ephemeral data access to a Waking without becoming workflow data.**

### 8.1 Engine-private resolution

Secret providers and provider credentials remain engine/executor authority. Workflow code receives only the selected delivered secret value, never authority to query arbitrary secrets.

Resolution is conceptually:

```text
Runtime secret requirement
        |
        v
engine-private secret resolver
        |
        v
selected ephemeral delivery
        |
        v
Waking process
```

### 8.2 Resolution timing

Secret resolution/delivery must occur **after durable Waking authorization and before payload launch**.

This preserves the existing authority-before-action law: resolving a secret may itself be externally observable or audited by the secret provider, so GIWRI should not perform that access for an execution attempt that has no authoritative Waking identity.

If a required secret cannot be resolved after the Waking is authoritative, the payload never ran. The terminal/ambiguity classification must preserve that truth rather than inventing a payload failure.

Concretely: the Waking records a terminal `WakingResult` using the existing never-ran attempt-outcome shape, carrying **one new detail code** — working name `secret_unresolved` — added to the frozen terminal detail-code registry. This is a deliberate, versioned amendment of a closed set, made here rather than left to an implementor, because no existing code tells the truth: `spawn_failed` asserts a spawn was attempted and failed, and no spawn was attempted. The mapping is: no spawn attempted; the engine itself observed the non-launch, so the outcome is known rather than unknown; and the Activation is therefore terminal under **ordinary retry policy**. The `ambiguous_retry` machinery is deliberately *not* invoked — there is no ambiguity to adjudicate, and treating a known non-launch as ambiguous would block replay for a Waking that provably had no external effect.

### 8.3 Durable provenance

Durable records may retain non-secret facts such as:

- secret requirement name/semantic role;
- delivery class;
- provider class or non-sensitive provider identity;
- opaque provider revision/version where safely available;
- whether resolution/delivery succeeded.

They must not retain by default:

- secret bytes;
- plaintext environment values containing secrets;
- raw tokens;
- secret-bearing process-environment dumps;
- a stable plaintext-comparable digest of the secret merely for identity/reuse.

Hashing a secret is not automatically secret-safe: low-entropy values may become offline-guessable, and stable hashes can create tracking identifiers.

### 8.4 Secret leakage limits

GIWRI can structurally guarantee that it does not deliberately persist secret values as Runtime configuration/provenance and that unrelated sandboxed Wakings are not granted the secret.

GIWRI cannot guarantee that a process which legitimately receives a secret will never copy it into stdout, an output file, or a network request. Output redaction/leak scanning may be added later as defense in depth; it is not a substitute for least-authority Runtime selection.

---

## 9. Runtime identity and empirical comparability

The authored Runtime name is not sufficient execution provenance.

Every Waking should retain the exact pinned Runtime definition identity and the effective Runtime realization identity/provenance available from the provider.

Conceptually:

```text
RuntimeDefinitionId
    -> which declared reusable environment contract was selected?

RuntimeRealizationId / fingerprint
    -> which concrete executable userspace realization did this Waking receive?
```

### 9.1 Record-encoding impact on the Waking body

Retaining those facts extends an **existing frozen record family**. The Waking record body is a canonical shape with pinned byte fixtures, and it gains two things:

- the pinned Runtime-**definition** identity selected for this Waking;
- the Runtime-**realization** identity and realization class, at the strength actually available (§3, §6).

The same treatment the schema bumps receive applies here, and is stated rather than discovered: the Waking body's canonical layout changes, its pinned byte fixtures are re-pinned as part of the change, and **every Waking record identity changes across it**. No durable history exists in the wild, so this costs nothing now. It is named because a record-family extension discovered mid-implementation is exactly the kind of unplanned encoding decision the milestone split exists to prevent.

For strongly reproducible providers, the realization may have a stable content/provider-derived identity. For weak or unsandboxed execution, the record must instead retain a truthful coarse realization class and relevant observed environment/runtime metadata without pretending it is hermetic.

Runtime realization belongs in the execution-comparability model and future exact-reuse compatibility. A historical result produced under one executable runtime must not be exactly substituted under a materially different runtime merely because semantic graph inputs are equal.

Milestone 2.1 therefore precedes the authoritative exact-reuse work in Milestone 3.

---

## 10. Runtime realization composes with, but does not replace, the sandbox

A Nix closure or OCI image does not itself define GIWRI's Waking semantics.

The provider constructs userspace. GIWRI layers its own controls over the result:

```text
Nix / OCI / future provider
          |
          v
Runtime realization
          |
          +---------------------------+
          |                           |
          v                           v
execution userspace             Runtime metadata
          |
          v
GIWRI sandbox + execution view + injections
          |
          v
Waking payload
```

The sandbox remains responsible for GIWRI-specific enforcement, including private workflow filesystem visibility, process isolation, network policy, resource ceilings, and the execution lifecycle.

The existing sandbox statement that a process sees "only its materialized execution view" is therefore too narrow once Runtime realization is explicit. The refined contract is:

> **A sandboxed Waking sees only its resolved Runtime realization, its declared execution view, GIWRI-created minimal sandbox facilities, and explicitly selected ephemeral injections/effects. It receives no additional ambient host filesystem or process state.**

This document refines that wording; the sandbox implementation document should be updated when Milestone 2.1 lands the first sandboxed Runtime provider.

The kernel itself remains executor-supplied rather than part of an ordinary userspace Runtime realization. Kernel-sensitive/GPU workloads may require explicit platform compatibility metadata later.

---

## 11. Runtime is orthogonal to semantic process I/O

Runtime selection does not change the graph's immutable-value dataflow model.

Producer observation and consumer delivery are separate adapters around immutable semantic values. A value may eventually be observed from stdout and delivered to a downstream process through stdin without becoming a workspace file, while both processes execute under independently selected Runtimes.

There is still no live pipe/channel edge between Summons:

```text
producer process output
        |
        v
preserved immutable semantic value
        |
        v
consumer input adapter
        |
        v
consumer process
```

Runtime describes executable machinery and ambient authority, not the semantic identity of graph values.

---

## 12. Least-authority agent-to-publish conformance specimen

Milestone 2.1 should preserve a concrete end-to-end specimen demonstrating why multiple named Runtimes matter:

```text
candidate state
      |
      v
repair Summon
Runtime: agent
    agent API credential
    network
    NO GitHub/CI credential
      |
      v
test / score Summon
Runtime: offline-test
    no credential
    preferably no network
      |
      v
selection
      |
      v
approval / later Vigil
      |
      v
publish / open-PR Summon
Runtime: publish
    GitHub/CI credential
    network
    NO agent credential
      |
      v
CI result
  |       |
pass     fail
          |
          +----> new repair Activation under Runtime: agent
```

The publish Summon may be a deterministic script. The agent never needs publishing credentials. The publishing process never needs model credentials.

A sandboxed conformance test should eventually demonstrate that each process receives only the secret set and ambient authority of its selected Runtime.

---

## 13. Relationship to GIWRI's build-system framing

Runtime providers sharpen rather than replace GIWRI's original build-system analogy.

One layer uses established reproducible-build/package tooling to construct executable userspace. GIWRI's own layer applies content identity, immutable evidence, incremental execution, provenance, and graph causality to the computation itself.

> **GIWRI treats the runtime the way a build system treats its toolchain, and treats the agent computation graph the way a build system treats its dependency graph—but retains the failures, alternatives, interventions, and histories that ordinary build systems are designed to forget.**

The difference is not that GIWRI discovered reproducible builds. It is that the resulting execution history remains empirical material rather than disposable build noise.

> **GIWRI wants the artifact and the remains of how you got there, because those remains are the empirical substrate.**

These statements are framing, not additional kernel semantics, but they explain why Runtime provenance belongs beside GIWRI's existing CAS/evidence model rather than outside it.

---

## 14. Frozen decisions and deliberately open implementation choices

### Frozen by this document

- Runtime is the public term; no lore synonym is introduced.
- Rituals declare named Runtimes.
- Every executable Summon resolves to one pinned Runtime definition, directly or by Ritual default.
- Capabilities live exclusively on named Runtime definitions. A Summon selects a Runtime and may not narrow or extend its authority; a Summon needing less authority selects a smaller Runtime.
- `timeout` remains an authored Summon-level key. The per-Summon `[ritual.summon.<x>.runtime]` block is retired, and that retirement is a ritual-domain schema bump under which every normalized-Ritual and elaborated-graph identity changes.
- The effective `ambiguous_retry` derivation resolves the Summon's Runtime reference first, then derives external-effect authority from any `effect` binding or any effect-capable capability on the resolved Runtime — one derivation, one implementation, with the authored-versus-effective recording rules unchanged.
- A required-secret pre-launch failure is terminal under ordinary retry policy and is recorded through the never-ran attempt outcome with a dedicated registered detail code; it is not ambiguous and not a synthesized payload failure.
- An ephemeral secret file lies outside every declared scope and outside the project and engine-private roots, is unreachable by the alias walk, is never a harvest candidate, and has its removal recorded.
- Runtime definition and Runtime realization are distinct.
- Runtime providers construct executable userspace; GIWRI does not reimplement provider ecosystems.
- Nix and OCI/container-image tooling are peer long-term provider targets rather than GIWRI semantics.
- Automatic complete host-runtime reconstruction is not required and is initially a non-goal.
- Unsandboxed host execution becomes a bootstrap Runtime realization rather than a permanent parallel execution model.
- Secrets are Runtime requirements delivered ephemerally through engine-private resolution; they are not ordinary graph values.
- Required secret resolution occurs after Waking authorization and before payload launch.
- Runtime selection/realization is recorded as part of the effective Waking envelope and future reuse/comparability context.
- Sandboxed Wakings combine Runtime realization with the execution view rather than receiving arbitrary ambient host state.

### Open for Milestone 2.1 implementation

- exact authored TOML spelling;
- exact Runtime-definition identity record shape;
- the provider-neutral Rust trait/API shape;
- whether Nix or OCI is the first hermetic provider to land;
- whether the first secret provider reads explicit invocation environment, OS keychain material, or a small GIWRI-local secret configuration;
- exact secret-file path conventions within the placement law of §8.0;
- the final registered spelling of the `secret_unresolved` detail code, which may follow registry naming conventions;
- how provider-supplied default environment and Ritual-authored environment compose;
- the precise migration/deprecation schedule for `--unsandboxed`;
- exact runtime/platform metadata retained for unsandboxed execution;
- provider-specific realization caching and cleanup.

Those are implementation choices constrained by the laws above, not reasons to reopen the Runtime boundary itself.

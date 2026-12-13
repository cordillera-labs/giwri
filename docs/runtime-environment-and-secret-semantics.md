# Runtime environment and secret semantics

**Status:** normative architecture decision; implementation planned for Milestone 2.1  
**Scope:** named Ritual runtimes, authoritative runtime resolution, runtime realization, runtime-provider boundaries, non-secret process environment, secret requirements and delivery, provenance, sandbox composition, and the migration of unsandboxed execution into the runtime model  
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
- what Waking external-effect authority is granted; this is separate from the filesystem view.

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
    private read/edit/create/scratch filesystem state
              +
Waking external-effect authority
    effect-capable Runtime capabilities
    future typed devices/sockets/service channels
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

The same separation now applies to effects: a Runtime may grant ambient external authority such as `network`, but that authority is not a filesystem binding even when Linux exposes a future device/socket effect through a path or file descriptor. See [`effect-authority-semantics.md`](effect-authority-semantics.md).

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

The exact authored spelling remains an implementation surface decision for Milestone 2.1, and the settled surface lives in [`authored-surface-schema.md`](authored-surface-schema.md) rather than here: it differs from this sketch in the table headings, the `secrets` entry shape, and the `source` tag set. The one thing the sketch got exactly right is the `source` tag itself — `source = { nix = "<installable>" }` is accepted verbatim as of `giwri_schema` 0.2.4 (Milestone 2.3 N1), beside the `oci` tag Milestone 2.2 O1 landed first. The semantic commitments are:

1. Runtime definitions are named within the pinned Ritual revision.
2. A Ritual may name one default Runtime.
3. A Summon may explicitly select another Runtime.
4. Elaboration resolves the default so every executable Summon has an explicit effective Runtime reference.
5. Runtime names are author-facing references, not mutable execution-time aliases.
6. A graph instance pins the exact Runtime definition selected for every Summon before execution.
7. A Summon selects a Runtime by name and does not restate, narrow, or extend that Runtime's declared authority.
8. The Summon keeps only per-attempt authored keys that are not part of the reusable environment envelope, of which `timeout` is the V1 instance.

Changing the meaning of a Runtime name after a graph instance begins must not silently alter resumed Wakings. This pins the **Runtime definition**, not necessarily one physical realization of a provider source that the definition deliberately leaves mutable.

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

A graph instance does **not** universally pin one exact Runtime realization for all of its Wakings. It pins the Runtime definition. Each physical Waking records the successful resolution result whose realization it actually used. Different Wakings in one graph instance may therefore truthfully record different realizations when the authored Runtime definition permits that variation — for example after an interrupted run resumes on another executor and a mutable provider reference resolves differently.

If a workflow requires exact runtime constancy, that constancy should come from the Runtime definition itself — for example an immutable OCI digest, locked Nix inputs, or a future explicit execution policy — rather than from an implicit graph-wide binding imposed on every Runtime.

**[Added 2026-12-04] A Nix package set is a definition GIWRI turns into provider input.** A Nix Runtime may name a nixpkgs revision and a set of attribute paths instead of an installable (§4.1). The definition is the revision and the sorted set, and nothing else: the expression Nix evaluates is GIWRI's rendering of that definition, and the nixpkgs content pin it embeds is established on first use and read back from history afterwards. Re-resolving such a definition — after a released root, on another executor, or in a merged history — renders the same bytes from the same pin and so asks Nix the same question; a revision plus a pin is as constant as a locked flake, without a lock file in the author's tree. Three identities stay distinct here (§9): the **definition** names what was authored, the **provider input** names the exact bytes Nix was handed, and the **realization** names what Nix built.

### 3.1 Runtime resolution is an authoritative retained operation

Obtaining a Runtime realization is not merely an in-memory lookup. OCI resolution can authenticate to a registry, resolve a mutable tag, fetch content, update provider-native caches, and unpack a root filesystem. Nix can evaluate, substitute, build, populate its store, and report a closure. Those operations can be externally observable even though they are engine infrastructure rather than workflow payload behavior.

GIWRI therefore gives runtime-provider activity its own authority boundary and retained history rather than performing it anonymously before a Waking.

Conceptually:

```text
pinned Runtime definition
        |
        v
Preserve + Record RuntimeResolution
        |   authoritative provider-operation identity
        v
resolve provider credentials if required
provider resolve / fetch / build / realize
        |
        v
Preserve + Record RuntimeResolutionResult
        |
        +---- failed ------> retained provider failure; no Waking exists
        |
        `---- resolved ----> Runtime realization identity/provenance
                                  |
                                  v
                   executor-local realization available
                                  |
                                  v
                              Waking authorization
                                  |
                                  v
                         Waking records result used
```

Releasing a realization's *content* is not part of this operation and never happens inside it. An operator may release provider cache residency explicitly ([`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md) §7.3), and the local-reuse law below is what makes that safe rather than merely tolerable: reuse asks the provider whether what it handed out is still there, and a `false` answer begins a new authoritative operation constrained by the pinned Runtime definition. A released realization is therefore indistinguishable, to everything above this boundary, from one the host collected on its own — which is the state this layer was already required to handle. What the release rule adds is the guarantee that it never happens to a realization a Waking may still be running against: an entry whose Waking has no terminal fact is never a release candidate, whatever its age.

The V1 semantic record families are:

- **RuntimeResolution** — one durable historical authorization for provider activity against one exact Runtime definition in an execution context;
- **RuntimeResolutionResult** — the authoritative known result of that operation, successful or failed. A successful result identifies the Runtime realization at the strength the provider can honestly supply and retains non-secret provider provenance.

These are historical observations and therefore follow the existing record-identity law: their durable record identities are independently generated UUIDv7 identities, while their canonical bodies are preserved in the CAS under content digests. A strong realization additionally has a provider-native/content-derived identity suitable for comparison; that is not the historical identity of the RuntimeResolution or RuntimeResolutionResult observation.

Introducing these families deliberately widens the closed `RecordKind` vocabulary. Milestone 2.1 must update that vocabulary, its whole-set tests, canonical encodings, and RecordRegistry readers as one versioned architecture change rather than smuggling provider activity into unrelated record families.

Required ordering laws:

1. provider activity that may be externally observable does not begin before the RuntimeResolution is durable;
2. engine-private provider credentials, when needed, are resolved only after that authority exists;
3. a failed RuntimeResolutionResult produces no Waking and no fictional WakingResult;
4. a RuntimeResolution with no RuntimeResolutionResult is an **ambiguous provider operation**, not an ambiguous Waking. It proves no workflow payload may have run;
5. Summon `ambiguous_retry` does not govern RuntimeResolution replay. Each provider adapter must either establish that repeating its resolution/realization operation is safe under its provider contract or require explicit provider-resolution reconciliation before retry;
6. no Waking may be authorized without a successful RuntimeResolutionResult whose local realization is available to that Waking;
7. every Waking records the exact RuntimeResolutionResult whose realization it actually used;
8. the strength of the realization identity claim is provider-specific and must be recorded truthfully rather than upgraded by the engine.
9. one RuntimeResolution has at most one RuntimeResolutionResult. Recording the same result identity twice converges to one result; a *distinct* second result for one resolution — resolved beside failed, two realizations, or even the same realization observed twice — is contradictory history. Recovery refuses such a history outright rather than projecting whichever result enumerates first, and no Waking may be authorized from it. The invariant is a read-time relational check, not a registry uniqueness constraint: admission stays local and lock-free, sibling continuations on different executors may each record a result for one operation, and evidence merge may surface those rivals — that is preserved divergence requiring explicit reconciliation, never recency collapse.

#### Resolution cardinality and local reuse

A RuntimeResolutionResult is an acquisition/materialization observation. It may be reused by many Wakings while its realization remains locally available and appropriate for the same pinned Runtime definition.

For example:

```text
W1 --+
W2   |
W3   +--> RuntimeResolutionResult R17 --> exact realization AAA
W4   |
W5 --+
```

GIWRI should not repeat provider work merely because another Waking uses the same already-available realization. Fan-out, retry, and recurrence may reuse a successful result opportunistically.

If that local realization is evicted, lost, or unavailable on another executor, GIWRI records a **new RuntimeResolution and RuntimeResolutionResult**. The new resolution begins from the same pinned Runtime definition. What it may resolve to depends on what that definition actually says:

- an immutable provider source such as an OCI digest must resolve to that immutable identity or fail truthfully;
- a locked Nix source must obey the exact provider identity implied by that lock;
- a deliberately mutable source such as an OCI tag may resolve to a different realization on a later Waking.

That difference is not hidden semantic drift. It is execution-environment variation, and the Waking-level provenance exists precisely so GIWRI can retain and analyze it.

A retried Activation may therefore execute under a different realization from an earlier Waking if provider re-resolution was required and the pinned Runtime definition permits that difference. The later Waking records the later result. GIWRI does not silently pretend the two attempts used one environment.

For a **weak** provider such as the unsandboxed bootstrap Runtime, V1 records a fresh trivial RuntimeResolution/RuntimeResolutionResult for each Waking rather than reusing one observation across Wakings whose ambient host userspace may have changed. Those results may carry coarse observed host/runtime metadata, but neither the engine nor later reuse policy may treat them as proof that two Wakings ran in the same executable environment.

Executor-local cache paths, temporary unpack directories, mount points, and similar physical realization handles are not durable Runtime identity. A RuntimeResolutionResult records enough immutable/provider-native identity and provenance to explain what userspace was obtained without treating one machine's local paths as semantic state.

> **Runtime construction is evidence-bearing engine work. RuntimeResolutionResult records which realization an executor obtained; each Waking records the result it actually used.**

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
- authoritative RuntimeResolution / RuntimeResolutionResult history around provider activity;
- exact effective Runtime definition and realization provenance available to each Waking;
- semantic inputs and outputs;
- private execution-view construction;
- Runtime capabilities and Waking external-effect authority;
- secret selection and injection;
- network/isolation/resource policy;
- Waking authorization, retry/recovery, evidence, and causality;
- future exact-reuse compatibility over the effective execution envelope.

The first long-term provider targets are **Nix** and **OCI/container-image tooling** as peers, not as GIWRI semantics.

### 4.1 Nix provider

**Landed in Milestone 2.3.** GIWRI asks ordinary Nix tooling to realize one declared installable and to state the runtime closure of what it realized, then projects that closure as it stands: immutable store paths at their own native absolute locations — a directory or regular file member bound read-only, a link member reproduced as the link it is — plus the realized output's own executable environment. GIWRI implements no Nix evaluator, no dependency-closure engine, no lock semantics, no store-graph traversal, and no synthetic FHS reconstruction. Nix-shaped runtimes remain Nix-shaped, which is this milestone's thesis rather than a convenience: a realization that is a *set* of store paths rather than one root filesystem reaches the same generic Waking machinery an image does, and the executor and sandbox needed no new mechanism to accept it.

Eight things about the landed adapter are semantics rather than implementation detail, and belong here rather than in a plan.

**The command surface is frozen and GIWRI supplies every option.** The adapter composes exactly four ordinary invocations — `nix build --out-link <engine-held root> --print-out-paths --no-write-lock-file -- <installable>` to realize, `nix-store --query --requisites` for Nix's own answer to what the runtime closure is, and `nix config show system` plus `nix --version` as provenance asked only once a realization exists. The authored installable arrives as one argument after `--`, and the uncharacterized impure provider modes V1 refuses stay refused by *absence*: no code path can spell `--impure`, `--expr`, `--file`, `--update-input`, `--refresh`, or a substituter override, so there is nothing for an author's string to reach even if the authored surface's leading-dash refusal were somehow passed. `--no-write-lock-file` is GIWRI's own, and it is why resolving a Runtime never rewrites an author's lock file as a side effect of running a workflow. **[Settled 2026-12-03]** Every one of the four invocations runs with the **project root** as its working directory, so a relative installable such as `./runtime#toolchain` is resolved against the project root — the rule every other authored project path follows — and not against the directory `giwri` was started from. That is still not GIWRI parsing the installable: the working directory is the whole of the change. For a held project the directory is the project anchor's own descriptor path, which is safe as a working directory, unlike as an argument, because the change of directory happens in the starting process before `exec`. One measured caveat is recorded rather than smoothed over (Nix 2.35.2, 2026-09-02): under that flag an unlocked flake input is a *warning* and not a failure, so the adapter claims no lockedness classification at all. What it claims instead is the thing that is true either way and is what a historical Waking needs — the exact output path this resolution obtained — and §3.1's per-Waking law does the rest of the work a syntactic lock check was never going to do.

**A realization the engine records as isolated is one it attested.** Every realization is asked for with `--option sandbox true`, which is applied last in the provider's own configuration ordering and therefore outranks the system-wide file, the account file, and the inline environment. That settles the build boundary wherever the client is the builder. Where a build daemon is the builder it settles nothing: the daemon applies *its* configuration and ignores a client not trusted with the setting, warning and continuing — so a successful result could otherwise be recorded as an isolated realization that was not one. GIWRI cannot tell the two apart, because the store setting defaults to a rule for choosing at connect time rather than to a stated choice, and no characterized provider query reports which was chosen. So every installation is attested as though a daemon owned the setting: before anything is located or built, the system-wide configuration — `nix.conf` in the configuration directory, then any `nix.conf.d/*.conf` drop-ins, last stated value winning — is read, and a configuration stating the setting `false` or `relaxed` refuses the realization with `nix_build_isolation_disabled`, naming the file and the setting so the remedy is one line. An absent statement is not a disablement: the setting's documented default is on for Linux, and the forced option stands. The upstream manual for the measured version documents the base file and no drop-in directory at all; reading the drop-ins is GIWRI's own conservative addition, and the base-then-lexicographic ordering is GIWRI's own stated rule rather than a claim about upstream. The result's provenance records which of the two the boundary rested on under `realization-build-isolation`.

**A realization the engine recorded is one the store may not collect.** Nix's store is not a place a realized output simply stays: `nix-collect-garbage`, or a host configured to collect automatically, deletes any store path no garbage-collection root names. So the realization is built with `--out-link` into engine-private storage rather than with `--no-link`, at a path keyed by the durable operation that authorized it, and it stays rooted for as long as the result that explains it. The author's checkout still acquires nothing, which is what `--no-link` was originally chosen for; what changes is that the link this engine needs is held where the engine keeps its own state instead of being forfeited. A root names a closure and not a path, so rooting the output roots every member the sandbox goes on to project — which is what stops a collection mid-resolution from turning a successful build into a `nix_closure_unstated` refusal, or handing a Waking a closure member that is no longer there. The root is established *before* Nix is asked for anything, and a host where one cannot be held refuses with `nix_realization_unrooted` rather than building something it cannot keep. A root is released only by explicit operator action — `giwri reclaim runtime-cache apply`, over roots the recorded history says nothing is standing on and whose newest evidence is older than an operator-stated threshold. By owner decision (2026-09-03) that release is decoupled from the result's own retention: reconstructibility is reference-level, so a released root leaves its `RuntimeResolutionResult` exactly as it was — still explaining every Waking that used it, still naming the output path that was realized — and the next ordinary authoritative operation re-realizes and re-roots through the same four commands with no reconciliation step. [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md) §7.3 states the eligibility rules and [`payload-release-and-cremation-semantics.md`](payload-release-and-cremation-semantics.md) §7.1 states why releasing cache residency is not a Release.

**The realization identity is the realized output store path, and the closure is not identity.** A store path is provider-native immutable identity rather than an executor-local handle: Nix names it, it means the same thing on every executor that has it, and it is the only store path anywhere in a durable record. The closure is executor-local physical input — the list of what to project, member by member — so the successful result records its *size* and never its members, which is how §3.1's exclusion of executor-local projection paths holds for a provider whose userspace is nothing but paths. Nix's own `system`, the tool's version, and which layer of the tooling search answered are retained beside the identity as provenance. Nothing infers that an image and a closure are one environment: two strong identities of different provider classes establish no equivalence in either direction, which Milestone 2.3 N5 measures at the definition, the durable records, the comparison authority, and the executor's reuse.

**Nix is located, never found on `PATH`.** A `nix` resolved through an ambient `PATH` is a different provider on every host and in every shell, and nothing durable would say which one answered, so the search mirrors the sandbox helper's: an operator override, then the installed profiles in order — the multi-user daemon profile, the NixOS system profile, the single-user profile in the invoking account's home — and then nothing. `nix-store` is taken from the directory the located `nix` came from rather than resolved separately, because the two are halves of one installation. The path is host-local and is not durable; which layer answered is. One deliberate exception to §3.1's exclusion belongs here rather than only in a code comment: when no installation is found at all, the refusal detail names every path that was probed, durably. That is provenance about a refusal rather than a handle of a realization — there is no realization for it to be a handle of — and §3.1 excludes physical handles from durable *identity*; it never asked a refusal to be silent about why nothing was realized. An operator who cannot see what was probed can only guess at a host they may not have configured.

**[Added 2026-12-04] A package-set source is rendered, preserved, written, and then built — and the command surface grows by exactly what that needs.** The `source.nix` table form names a nixpkgs revision and a set of attribute paths ([`authored-surface-schema.md`](authored-surface-schema.md) §Runtimes). GIWRI renders it into a plain, non-flake expression from a fixed template — `fetchTarball` of the revision's GitHub archive, named `nixpkgs-<rev>` in the store, with its `sha256` pin, `import` with `system = builtins.currentSystem`, an empty `config` and no overlays, and a `buildEnv` of `lib.getAttrFromPath` over the set — at a numbered expression layout recorded as provenance. Authored text reaches the expression only as validated attribute-path components and a 40-hex revision, each quoted, so nothing authored is ever a code position. The rendered bytes are **preserved to the CAS first**, then written under `.giwri/runtime/nix-inputs/<digest>.nix` (atomically, replacing whatever stood at the name: that directory is cache, never trusted), then realized with `nix build --out-link <root> --print-out-paths --option sandbox true --file <that path>`. The earlier statement that no code path can spell `--file` is restated rather than broken: no *authored* string can reach `--file`, which is only ever followed by a file this engine wrote from its own template, so an author's string still cannot select an impure mode. Purity rests on that template and on the cleared child environment, not on flake evaluation: nothing in the template reads the environment, the working directory, or the project. Measured on Nix 2.35.4 (2026-12-04), building such a file in a git checkout copies nothing of the checkout into the store and warns about nothing.

The **nixpkgs pin** is the archive's Nix base-32 `sha256`. The first resolution of a revision asks `nix-prefetch-url --unpack --name nixpkgs-<rev> --type sha256 <archive url>` for it — under the same revision-specific store name the rendered `fetchTarball` uses, so a recorded hash can only ever be satisfied by that revision's archive, never by another revision's source under the shared default name — — after the durable `RuntimeResolution`, of the located installation's sibling tool — and the result records it as `nixpkgs-sha256` with `nixpkgs-sha256-origin = fetched`. Every later resolution reads it back from the *authorized, successful* results of this provider that stated the same `nixpkgs-rev`, under any definition, and records `recorded`. A recorded pin is merged-in history about to become code, so it is held to the same validator a fresh one is; a malformed one refuses with `nix_source_pin_malformed` before Nix is asked anything. Two different recorded pins for one revision refuse with `nix_source_pin_divergent`, naming each pin and the result that recorded it (the first four by name, the rest counted, so the refusal stays bounded), and are never resolved by recency; the recovery is authoring another revision (an authored hash key is deferred, `DEFERRED.md`). A prefetch that fails or prints anything but one valid pin is `nix_source_unfetchable`; an input that cannot be preserved, or a history that cannot be read, is `nix_source_unrecordable`; an input that cannot be written is `nix_source_unwritable`.

**GIWRI states the experimental features it uses.** Every `nix` invocation carries `--extra-experimental-features` itself — `nix-command` for `--file` builds and provenance queries, `nix-command flakes` for an authored installable — so realization no longer depends on a host `nix.conf` having enabled them. Measured: with an empty `HOME`, Nix 2.35.4 refuses `nix build` without the flag.

**The input is named by the result, on success and on refusal.** Both `RealizationFacts` and `ProviderRefusal` carry an optional `provider_input` content digest naming the preserved bytes, which CAS reclamation treats as a reference from the result. A failed build of a package set is therefore exactly as reproducible as a successful one.

**The child's environment is composed rather than inherited, and that boundary is measured.** An argument vector decides only half of what a Nix invocation does: `NIX_CONFIG` is an inline `nix.conf` that can replace substituters and spell `sandbox = false`, `NIX_REMOTE` moves the store a realization lands in, and the proxy variables move where the bytes come from. An inherited environment would therefore be a second, unfrozen command surface. The child starts from nothing, and this engine passes exactly two variables on: **`HOME`**, because `$HOME/.config/nix/nix.conf` is where a host states its own installation (on the measured host, where flake enablement lives) and where the evaluation and fetch caches live; and **`NIX_SSL_CERT_FILE`**, because it names the bundle substitution's transport trusts, while substituted content is still admitted only against its own store-path hash and signature, so a hostile value can deny a substitution but cannot change what one means. `PATH` is scrubbed with everything else, which bounds the contract rather than breaking it: the inputs Nix fetches in process — `path:`, `github:`, tarball, and binary-cache substitution — are V1's contract, while an input needing an external fetcher (`git+https:`, `git+ssh:`, for which Nix spawns `git`) is outside it and fails loudly in evaluation, before any realization exists, rather than quietly.

**A provider credential reaches no payload surface and no durable record.** This is §4.2's registry-credential law stated for the side of the boundary that looks different and is not. GIWRI holds no Nix credential and has nowhere to put one: the adapter passes the tools no authentication of any kind. A host with a private substituter states one in Nix's own configuration instead — a system-wide netrc at a path nothing GIWRI passes can move, or the invoking account's own `$HOME/.config/nix/nix.conf`, reached through the one home directory this engine passes on, which is the ordinary acquisition authority of §8.1. The law is therefore not that the channel is closed to Nix. It is that the channel stops at Nix:

> **A credential the engine's Nix reached a substituter with must be absent from every payload surface, every durable record, and every projected path — while remaining reachable by the child that needs it.**

It holds by construction rather than by filtering. The transport reads the child's standard error at no point and holds no field for one, so a refusal detail is composed entirely of GIWRI's own words — the refusal code, the invocation this engine built, and the status it read — and there is no code path that could spell Nix's prose into a record. That matters precisely because a private substituter is commonly written `https://<login>:<token>@cache…`, an ordinary authentication failure echoes it back, and a refusal detail is retained for as long as the history that names it; a redactor over the tool's text would be GIWRI guessing at the shapes a credential takes in prose it does not author. `crates/giwri-engine/src/hermetic_store_least_authority_conformance.rs` measures both halves together — a credential the Nix child really read, reachable by it and absent from every payload surface — and then measures the same law down the diagnostic channel against a real child really echoing a credential-bearing URL while refusing. What an operator does not get in exchange is the tool's own explanation; `DEFERRED.md` carries the non-durable channel that would supply it. **[Revised 2026-12-04]** In the meantime a failed `nix build` is stated in bounded pieces rather than one rendered command: `status` (how the tool ended), `invocation` (GIWRI's own options, shell-quoted, with `--no-link` where the engine-held root was), and `installable` (the authored installable, or the project-relative path of the rendered input). `giwri why runtime-resolution` offers `rerun: cd <project root> && <options> <installable>`, re-materializing a named input from the CAS into `.giwri/runtime/nix-inputs/` first, so the operator can put the same evaluation in front of Nix and read Nix's own explanation without any of it entering a record. The command is composed from GIWRI's own typed options, never from the recorded invocation text, and is offered only when the recorded provider is Nix and the recorded pieces are exactly what GIWRI states for that evaluated thing; a merged-in record cannot place text of its own into a command an operator is invited to run. It is not GIWRI's exact invocation: it runs whatever `nix` the operator's `PATH` finds, under the operator's environment, with `--no-link` where the engine-held root was.

**The environment contribution is read off the realized output alone.** Milestone 2.3 N4 landed the narrow policy this admits: the realization contributes `PATH` into the realized output's `bin`, composing beneath the Runtime's authored `env` under the same rule the OCI config's `Env` follows (authored wins a collision). N0's V1 source restriction — the output is a Nix-produced *executable environment* — is what makes that statable rather than a guess, and no ambient engine variable joins it, neither of the two this process passes to Nix included. **[Revised 2026-12-04]** One condition adds two variables: when the realized output contains `etc/ssl/certs/ca-bundle.crt`, the realization also contributes **`SSL_CERT_FILE`** and **`NIX_SSL_CERT_FILE`** pointing at that path (owner decision 2026-12-04: a payload without a trust store fails with a network error that does not read as the configuration gap it is). That is not guessing, for the reasons `PATH` is not: it reads the realized output's own path, as `PATH` reads its `bin`, and names no other closure member; `etc/ssl/certs/ca-bundle.crt` is nixpkgs' own `cacert` convention, the file `NIX_SSL_CERT_FILE` exists to point at; and it is the realization's trust store, never the host's, so the 2026-12-03 rule below holds. A package-set output reaches it through `buildEnv`'s link into the `cacert` member (measured 2026-12-04: the output's `etc` is itself a link to `cacert`'s), and that member is projected at its own path, so the output's path resolves inside the sandbox. It composes beneath the authored `env` like `PATH`, so an author who states either name wins, and an output without the bundle contributes `PATH` alone. The two variables the engine passes to *Nix* are unrelated and still never reach a payload: the payload's value, when it has one, names the realization's file. What a store-shaped realization does **not** supply is name resolution: a closure carries no `/etc`, and libc reads `/etc/nsswitch.conf`, `/etc/hosts`, and `/etc/resolv.conf` at compiled-in absolute paths no store path can be. **[Revised 2026-12-03]** GIWRI now gives every sandboxed payload a generated `/etc` from a fixed template: the account files, a localhost `hosts`, `hosts: files dns`, and — with `network` granted — a `resolv.conf` naming the two owner-approved public resolvers. Nothing is read from the host (§10.1). A Nix payload therefore resolves through public DNS. One that needs internal DNS carries its configuration in its flake output and selects `name_service = "realization"`. Trust state is never GIWRI's to supply from the host; a realization's own bundle, exported as above, is the realization supplying it.

**Its resolution is replay-defensible for the path V1 contracts for, and states its own residual.** §3.1's fifth ordering law is discharged for this provider by measurement rather than by the tool's reputation. Nix's store is content-addressed and its installation converges under Nix's own semantics, and N0 measured the case that dominates a substituted environment: a substitution terminated by `SIGKILL` against a disposable store replayed by the ordinary path and converged on the identical output with no reconciliation step. Two interruption shapes are therefore kept apart from an ordinary failure, because neither refused anything — a tool terminated by a signal (`nix_realization_interrupted`), and one still running at this engine's own wall-clock invocation ceiling of one hour and ended there (`nix_realization_overdue`, GIWRI's own decision, so that a resolution which cannot finish can still *stop* and say so). The ceiling bounds hangs rather than builds: a cold substitution of the measured environment took seconds, while an honest local build of a large environment takes minutes, so an hour is past anything this contract asks for and short of forever. What remains unmeasured is Nix's behaviour after a long *local build* is killed, which is a claim about Nix rather than about GIWRI; `DEFERRED.md` carries it. Either way the state is §3.1's fourth law — a RuntimeResolution with no result is an ambiguous *provider* operation proving no payload ran — and Summon `ambiguous_retry` has no jurisdiction over it and cannot acquire one.

### 4.2 OCI provider

**Landed in Milestone 2.2.** GIWRI asks established OCI tooling to resolve, fetch, verify, and unpack an image into an executable userspace realization: a distribution client for the registry side and a layer-application library for the filesystem side, composed at a narrow interface. GIWRI does not make OCI layer formats, registry protocols, whiteout handling, image indexes, or container orchestration into workflow semantics, and no container is launched. OCI is a runtime source/provider ecosystem; the Waking still runs under GIWRI's own execution lifecycle and sandbox policy.

Three things about the landed adapter are semantics rather than implementation detail, and belong here rather than in a plan.

**The cache is GIWRI's.** Acquired blobs and materialized root filesystems live under an engine-private cache root that GIWRI owns rather than in provider-native storage — precisely so its behaviour is answerable to this document and its reclamation to [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md) §7.3. Entries are named by digest and published by renaming a temporary file or directory into place. What verification then means differs by what the entry is, and [`oci-runtime-cache-integrity.md`](oci-runtime-cache-integrity.md) states it in full: an acquired blob is trusted only after being re-hashed against the digest that names it, so a corrupted blob is refetched rather than used, while a materialized root filesystem is checked for presence rather than re-hashed — a platform-manifest digest names the manifest and the userspace it selects, not a byte-for-byte hash of an extracted tree, so there is no digest of the tree to re-hash it against. Interrupted residue is swept opportunistically at provider startup; a *complete* materialized root filesystem is released only by the explicit operator verb §7.3 describes, which never touches `blobs/` and never touches a record. None of it is durable identity: §3.1's rule that executor-local paths are not Runtime identity applies to this cache exactly as it applies to any other physical handle.

**The realization identity is the platform manifest digest, never the index digest.** This is the concrete form the eighth ordering law takes for OCI, and getting it wrong would be the engine upgrading a claim on the provider's behalf. A multi-platform reference carries two immutable digests, and they answer different questions: the index's answers *what did the author pin*, the platform manifest's answers *what userspace did this host actually obtain*. Two Wakings on different architectures that resolved one index hold the same index digest and entirely different filesystems, so an identity built on the index would assert an equivalence that is false. Honouring an authored immutable reference and identifying a realization are therefore separate obligations, both discharged: an authored digest must resolve to that digest or fail truthfully, at whichever level the author pinned it, while the identity recorded is the platform manifest either way, with the resolved index digest retained beside it as provenance. Platform selection is load-bearing on the identity, so the selected platform is recorded on every successful result, and an image whose declared platform does not match the executing host is refused at resolution rather than adopted.

**Its resolution is replay-defensible without qualification**, which discharges §3.1's fifth ordering law for this provider by argument rather than by assertion. Every write on the path is either content-addressed and verified or a local tree destroyed and rebuilt, so an interrupted RuntimeResolution is retried by re-running the identical provider operation; it never consults Summon `ambiguous_retry`, and it never requires explicit provider reconciliation. The adapter is confined to replay-defensible operations — reference metadata reads, authenticated read-only acquisition, cache population, verification, and local materialization — and performs no image publication and no workflow-authored mutation. What replay safety does **not** mean is digest stability: re-resolving a deliberately mutable reference may return a different manifest than the interrupted attempt was acquiring, which is the ordinary retained variation of §3.1 arriving through the retry path rather than through resume on another executor.

Registry credentials, where a reference needs them, are engine authority under §8.1 like any other provider credential: they are resolved after RuntimeResolution authority, never reach a payload surface or any durable record, and are never read from ambient host credential locations — a payload's least authority would be worthless if the engine's own registry login were sitting in the sandbox's home directory.

Milestone 2.2 O4 landed the narrow metadata policy this admits: the image config's `Env` entries become the OCI realization's provider-default environment contribution, composing beneath the Runtime's authored `env` under §9's rule below (authored wins a collision). A config/manifest platform that does not match the executing host is refused at resolution rather than adopted. `Entrypoint`, `Cmd`, `Volumes`, `WorkingDir`, and `User` are read by nothing: GIWRI's authored `command` alone decides argv, `giwri-sandbox`'s own view semantics alone decide the working directory, no mount is synthesized from `Volumes`, and unprivileged layer extraction already flattens image `uid`/`gid` onto the extracting user, which is the mechanical reason `User` stays unhonoured rather than merely unimplemented. In particular, OCI `Config.User` never chooses GIWRI's sandbox payload identity (default `1000:1000`) or its mapped-group authority; a command Summon may expressly request namespace-local root.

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

## 6. The bootstrap Runtime realization is ambient host userspace

**Landed in Milestone 2.1 R3.** Milestone 2 exposed an explicit unsandboxed development execution path beside the ordinary one. Milestone 2.1 moved that behavior *underneath* the Runtime abstraction rather than preserving it as a permanent top-level alternate execution model, and there is now one selection path rather than two unrelated execution systems.

A bootstrap Runtime realization means the payload executes against ambient host userspace: GIWRI supplies no environment of its own beyond the composition described in §4, and makes no claim about what the host happens to contain.

It must still pass through ordinary Runtime selection, authoritative RuntimeResolution, and Waking recording so that GIWRI can retain truthful facts about:

- the selected Runtime definition;
- the RuntimeResolutionResult whose weak realization this Waking actually used;
- the realization class (`unsandboxed` / host userspace);
- explicitly constructed non-secret process environment;
- requested secrets and which declared deliveries were resolved;
- declared capabilities;
- the absence of enforceable filesystem/process confinement;
- relevant coarse host/runtime provenance.

The bootstrap realization has no strong exact userspace identity. V1 therefore does not reuse one RuntimeResolutionResult across multiple Wakings. Each Waking gets a fresh trivial host-runtime observation. This does not make the host hermetic; it merely avoids claiming that two temporally separated ambient host environments were equivalent when GIWRI cannot establish that fact.

Bootstrap execution is suitable for early development and tests. It is not a hermetic Runtime and must never be represented as one.

GIWRI may still choose not to inject a credential into a Waking realized this way, but it cannot claim that the process lacks access to equivalent host credentials through ambient filesystem/process access. Least-authority guarantees therefore require a Runtime realization with a userspace of its own.

### 6.1 Which provider serves a Waking, and what each may claim

**[Settled 2026-08-28; extended by Milestones 2.2 and 2.3]** Realization strength and kernel confinement are two independent facts, and a Waking records both. What changed across the milestones since is which values of the first are reachable, and by how many providers, not where the seam is.

**Provider routing is read off the pinned Runtime definition alone.** There is one rule and it consults nothing else:

```text
Runtime declares source = { oci = "…" }   -> the OCI provider, hermetic path
Runtime declares source = { nix = "…" }   -> the Nix provider, hermetic path
Runtime declares no source                -> the bootstrap provider, ambient host userspace
```

The selection reads which provider the source *names* and never the reference's contents, which is why the second tag joined this rule rather than replacing it: Milestone 2.3 N1 added the `nix` line and changed nothing else about the routing, and N2 put a real adapter behind it. It happens before any staging and before the execution view is assembled, so a provider refusal stops before any Waking exists. It is also independent of kernel confinement: whether a Waking is sandboxed does not change which provider realizes it, and a provider asked to realize a Runtime it does not serve refuses rather than inventing a source nobody authored.

**Milestone 2.1 had one provider, so it shipped one weak value of strength alongside both values of confinement.** Every attempt — sandboxed or not — obtained its `RuntimeResolutionResult` from the bootstrap provider. A sandboxed payload got real kernel-enforced isolation: private mount, PID, user, IPC, and UTS namespaces, a pivoted root, a Landlock ruleset, and an empty network namespace where authority is denied. What it did **not** get was a userspace GIWRI obtained; it executed against whatever the host's filesystem happened to provide, because until a hermetic provider existed there was nothing else for a realization to be made of. The consequence was stated rather than smoothed over:

> **A sandboxed Waking realized by the bootstrap provider is strongly confined and weakly realized. The confinement is enforced; the userspace is ambient.**

That sentence still describes a sourceless Runtime exactly, and it is why the two facts are recorded separately. A bootstrap realization's identity is `Weak` — no code path can make it `Strong` — so no result is offered for reuse and each Waking names a fresh honest observation rather than a claim that two temporally separated host environments were equivalent.

**Milestone 2.2 replaced the provider without moving the seam.** A Runtime declaring an OCI source now obtains a realization with a strong identity, and a sandboxed Waking against one is strongly confined *and* strongly realized — the first composition GIWRI may describe as hermetic, and the first that supports least-authority claims about filesystem and credential visibility, because a least-authority guarantee needs a userspace of its own to be a guarantee about. Both values of both facts therefore now exist, and neither may be inferred from the other or from the milestone: a reader learns which a given attempt had by reading the Waking.

**Milestone 2.3 added a second hermetic provider and did not move it either.** A Runtime declaring a Nix source obtains a realization whose identity is strong and whose physical form is a closure of store paths rather than a root filesystem, and it reaches the same generic lifecycle by the same route — which is the whole point of adding it second. Strength is a claim about the identity, not about its shape: an image and a closure are both strongly identified and are never the same environment.

Neither composition is a degraded sandbox. Sandbox unavailability remains refusal rather than degradation, and the weakness in the bootstrap pairing is exclusively in what the payload was confined *around*.

The `--unsandboxed` CLI flag survives as explicitly deprecated migration sugar for running without kernel confinement. It remains functional, and operator-facing diagnostics name the weak, unsandboxed bootstrap Runtime realization rather than the flag. It selects the sandbox implementation and nothing else — it does not reroute a provider, so an OCI-sourced Runtime is still resolved and realized authoritatively — but the unsandboxed implementation refuses the projection that realization carries rather than running the payload against this host's own userspace and recording a realization it never used. The flag can therefore only run a Waking whose realization projects nothing, which is the bootstrap one. `DEFERRED.md` records what its removal waits on.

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
2. Waking external-effect authority is then derived from the effect-capable capabilities of the **resolved** Runtime definition. Future typed Waking-effect interfaces join that same effective-authority set when they exist; filesystem bindings do not.
3. The effective policy follows unchanged: an explicit authored `ambiguous_retry` on the Summon wins; otherwise the default is `unsafe` when external-effect authority is present and `safe` when it is not.

This remains **one derivation with one implementation**. The Runtime reference is resolved before the derivation runs; the derivation itself does not grow a second branch, and no caller may recompute effective authority for itself.

The authored-versus-effective recording rules carry over unchanged across the reference:

- the normalized-definition record carries `ambiguous_retry` only when it was authored, because that record digests what was written and because provenance must be able to say that an explicit declaration — not a default — governed replay;
- the effective Activation envelope carries the effective value always, beside the pinned Runtime definition the derivation consumed, so the effective policy stays explainable from the record without re-resolving a name whose meaning may since have changed.

The capability vocabulary stays closed for the same reason it was closed at `0.1.0`: an open string list cannot be classified as effect-capable or inert without guessing, and guessing is what the effect-ambiguity invariants forbid. Widening it remains a schema-version change, not a parser relaxation.

Network authority and a usable network userspace environment are separate facts. A granted network capability authorizes network reachability; the Runtime provider is responsible for supplying any userspace facilities the program needs, such as CA roots or resolver support. GIWRI must not silently copy arbitrary host configuration merely because network authority is granted. **[Restated 2026-12-03]** GIWRI never copies host resolver, name-service or trust state into a sandbox. It may supply a generated `/etc` that does not depend on the host, and it does (§10.1). An author who needs a custom network configuration carries it in the realization and selects it with the Runtime's `name_service = "realization"`.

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

**Sandboxed realizations.** The secret file is delivered under a GIWRI-created sandbox facility path on the sandbox's own private `tmpfs` — the same class of minimal facility as the sandbox's `/proc`, `/dev`, and `/tmp`. Its containing directory is owner-only (`0700`) and the secret file itself is owner read/write only (`0600`). Both are owned by the selected payload identity, which defaults to `1000:1000`; a Summon may explicitly select namespace-local root. `Config.User` is not adopted. It therefore:

- never touches the host filesystem;
- dies with the mount namespace, needing no separate deletion step to be correct;
- lies outside every declared scope and is structurally invisible to the alias walk, so it can never be resolved as a workflow path;
- is never a harvest candidate, because it is not in any harvestable projection to begin with.

Exclusion from harvest is thus structural rather than a filter applied to a path that would otherwise qualify.

**The unsandboxed bootstrap realization.** There is no private namespace, so placement and cleanup are the only protections available. The file is delivered into a tempfile-managed directory created with mode `0700` (owner-only traversal and access); each secret file is created mode `0600`. The directory lies:

- outside every declared scope of the graph instance;
- outside the project root;
- outside GIWRI's engine-private roots (CAS, RecordRegistry, administrative state).

Its removal is part of the Waking's **recorded cleanup outcome**, not a best-effort afterthought: whether ephemeral delivery state was removed is a fact the record carries, in both realizations.

> **An ephemeral secret file is never inside a declared scope, never inside the project or engine-private roots, and never reachable by the alias walk. Its removal is recorded, not assumed.**

**How a payload learns the path.** GIWRI owns the directory, so the path is not
authorable — §8.0 would be defeated by a document that could name one. The payload
is therefore told, at launch, through a companion **non-secret** environment
variable named `GIWRI_SECRET_FILE_<REFERENCE>`: the requirement's own canonical
reference name, upper-cased, with every character that cannot appear in a variable
name replaced by `_`. Its value is the absolute path the file was placed at — the
host tempfile path under the bootstrap realization, and the in-sandbox facility
path under a sandboxed one.

The variable is part of the ordinary composed process environment rather than part
of the secret delivery, and is recorded on the Waking body as engine-supplied
provenance. That is the point of the split: a path is not a credential, so it may
be explained and retained, while the content it names exists only in the file.

**The naming is not injective, so the authored surface makes it safe.** A secret
reference is an authored name, which admits far more than a portable variable name
does; the canonicalization above is therefore lossy, and `model-prod` and
`model_prod` are two references naming one `GIWRI_SECRET_FILE_MODEL_PROD`. Two
file-delivered requirements would then land two credentials' paths on one variable
— which path arrived depending on order, and either payload able to read the other
credential's file. GIWRI does not arbitrate that at delivery; it refuses it at
authoring. A Runtime's file-delivered companion variables must be distinct from
each other, from the Runtime's authored `env` keys, and from the variables its
env-delivered secrets name; a collision is a located validation error at the
Runtime's `secrets`, reported as the same duplicate-destination rejection that
refuses two deliveries sharing a variable or a file name.

> **One destination carries at most one secret — including the destinations GIWRI
> itself names.**

**Accepted weakness.** If the engine is `SIGKILL`ed between delivery and cleanup, the unsandboxed bootstrap can leave the file on the host filesystem. This is documented as an accepted weakness of an already-weak realization rather than repaired: the bootstrap realization makes no least-authority claim in the first place (§6), and a process running unsandboxed on that host can reach equivalent host credentials regardless. The sandboxed realization has no equivalent residue, because the tmpfs dies with the namespace. Least-authority guarantees therefore continue to require a sandboxed Runtime realization.

A secret requirement is **not** an immutable workflow value. It cannot be delivered downstream through ordinary slot/dataflow references merely because a Waking received it.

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

Payload-secret resolution is distinct from engine-private provider credentials used by RuntimeResolution. Both are non-workflow authority, but each is resolved only after the durable operation that authorizes its use: Runtime provider credentials after RuntimeResolution authority; payload secrets after Waking authority.

### 8.2 Resolution timing and known non-launch

Payload-secret resolution/delivery must occur **after durable Waking authorization and before payload launch**.

This preserves the existing authority-before-action law: resolving a secret may itself be externally observable or audited by the secret provider, so GIWRI should not perform that access for an execution attempt that has no authoritative Waking identity.

If a required secret cannot be resolved after the Waking is authoritative, the payload never launched. The terminal/ambiguity classification must preserve that truth rather than inventing a payload failure or a sandbox failure.

The landed execution type `AttemptOutcome::NeverRan(SandboxError)` is too narrow for this once non-sandbox pre-launch work exists. Milestone 2.1 therefore generalizes the execution-level known-non-launch representation above the sandbox layer. Conceptually:

```text
AttemptOutcome
    Ended(TerminalOutcome)
    NeverLaunched(PreLaunchFailure)

PreLaunchFailure
    Sandbox(SandboxError)
    SecretUnresolved
```

Exact Rust naming may follow local conventions, but the semantic layering is frozen: `SandboxError` remains a sandbox vocabulary and is one source of a more general execution-level pre-launch failure; secret resolution does not become a fake sandbox error. Existing rich sandbox diagnostics remain retained through the nested sandbox variant.

The corresponding WakingResult carries **one new detail code** — working name `secret_unresolved` — added deliberately to the frozen terminal detail-code registry. The detail carries no secret-derived terminal evidence. `spawn_failed` remains wrong for this case because it asserts that spawn was attempted; here it was not.

The retry law is:

- **no payload spawn was attempted** — the failure is strictly before launch;
- **the engine itself observed the non-launch**, so the Waking outcome is known rather than ambiguous;
- `ambiguous_retry` is therefore **not consulted**;
- ordinary retry policy decides whether this known failed Waking settles the Activation or permits another Waking. A known Waking result is not automatically a terminal Activation.

This preserves the existing invariant: known Waking outcomes use ordinary retry policy; only a Waking with no authoritative WakingResult enters `ambiguous_retry` recovery.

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

While an engine-owned plaintext value is live, GIWRI keeps it in an
exact-capacity, zeroize-on-drop buffer. The bootstrap environment carrier, the
sandbox delivery carrier, and the request written to the helper's standard
input receive the same drop guarantee. Borrowing a value for either delivery
adapter does not make another engine-owned copy. This clears GIWRI-owned
buffers when their delivery lifetime ends; it does not make a claim that every
copy in the machine has become unreachable.

The boundary is deliberately narrower than the word "secret" alone suggests:

- the operator's original environment value belongs to the process that
  invoked GIWRI; GIWRI did not allocate it and cannot safely remove it;
- the kernel owns the pipe buffer while the engine transfers a sandbox request
  to the helper;
- the helper owns its separate address space after it reads that request; and
- a sandbox secret file is on a private `tmpfs` that disappears with its mount
  namespace, while the bootstrap file follows the recorded cleanup law of
  §8.0.

Those limits are why buffer clearing is defense in depth at the engine
boundary, not a promise to erase a credential after it has crossed into a
process legitimately authorized to receive it.

GIWRI cannot guarantee that a process which legitimately receives a secret will never copy it into stdout, an output file, or a network request. Output redaction/leak scanning may be added later as defense in depth; it is not a substitute for least-authority Runtime selection.

**[Settled 2026-09-05] The durable-fragment consequence.** GIWRI cannot stop that copy, but it can decline to write it down. Since the one-way STDIO boundary landed, a command Waking's *unclaimed* standard output and standard error are drained by the engine and, by default, kept as failure evidence when the Waking fails. For a Runtime that declares no `secrets` that is exactly what an operator wants. For a Runtime that declares one it is a durable copy of a credential in content-addressed storage, produced by nothing worse than a payload echoing its environment on the way to failing.

So the effective retention policy is **derived from declared authority**, in the same shape and for the same kind of reason `ambiguous_retry` is (§7.1): the resolved Runtime is what the derivation reads, and what it reads is whether that Runtime declares any secret requirement at all. Declaring one derives `discard`. The precedence is four steps, and the middle two are the interesting ones:

1. an explicit Summon `diagnostic_capture`, in either direction;
2. otherwise `discard`, when the resolved Runtime declares any `secrets`;
3. otherwise the Ritual-wide `[ritual] diagnostic_capture`;
4. otherwise `retain`.

The secret-derived refusal sits **above** the Ritual-wide value deliberately. A Ritual-wide `retain` is a storage-budget statement made once for a whole graph by an author who was not thinking about any particular command's credentials, and letting it silently re-enable durable retention of a credential-bearing Runtime's stderr would convert a broad convenience into a narrow leak. Re-enabling remains possible and remains a **per-command** decision — an explicit Summon `retain` — which is the deliberate act this ordering exists to require.

It is not a leak *prevention* claim, and this document does not make one. A payload authorized to hold a credential can still write it into a declared output slot, a captured stream a slot claims, or a network request, and none of those is governed by this policy. What the derivation buys is narrower and worth stating exactly: **the engine does not, by default, create a durable copy of a secret-bearing Runtime's incidental output.** Note also what it does *not* change: the stream is still drained, because `diagnostic_capture` decides only what is kept, never what happens — a secret-declaring Runtime's payload meets the same descriptors and the same backpressure as any other, and cannot detect from its own execution that it was treated differently.

---

## 9. Runtime identity and empirical comparability

The authored Runtime name is not sufficient execution provenance.

Every Waking records the successful RuntimeResolutionResult whose realization it actually used. The result, together with the pinned Runtime definition, answers both what environment was requested and what environment was actually obtained.

Conceptually:

```text
RuntimeDefinition identity
    -> which declared reusable environment contract was selected?

RuntimeResolutionResult identity
    -> which authoritative provider operation supplied this Waking's realization?

Runtime realization identity / fingerprint
    -> which concrete executable userspace did that result describe,
       at what identity strength?
```

**[Added 2026-12-04]** A provider that writes the input its tooling evaluates — the Nix package-set source of §4.1 — adds a fourth, narrower fact beside these: the **provider input**, the content digest of the exact bytes handed to the tool, carried by the result whether it succeeded or failed. It is neither the definition (one definition renders different inputs once its pin is established differently) nor the realization (one input may realize differently on a different `system`), and it never enters an exact-reuse key: the realization identity already says what was obtained.

These remain distinct identity kinds. RuntimeResolutionResult is a historical UUIDv7 observation; a strong Runtime realization identity is provider/content-derived and participates in later comparison/reuse. A weak result may carry only coarse provenance and must not be upgraded into a strong equivalence claim.

**[Stated 2026-09-05] Exact-reuse consequence.** The key an Activation's execution contract derives names the **strong realization identity** and nothing else from this triple: never the `RuntimeResolutionResult` record identity, which is a historical observation rather than a statement about which userspace was obtained, and never a host path.

A **weak** identity therefore yields **no key at all**, and reuse planning records a miss with the reason `weak_runtime_identity`. This is the law above enforced structurally rather than remembered: there is no comparison to perform, so there is nothing for the engine to be tempted to strengthen.

Two consequences follow and are worth stating because neither is obvious:

- Because the strong identity is *inside* the key, key equality already establishes realization equivalence. No second equivalence check is asked at lookup, and adding one would be a check with no reachable failure.
- Because the key needs the provider's answer, it cannot exist before the provider has been asked. A substitution therefore still pays for Runtime realization and still records honest `RuntimeResolution`/`RuntimeResolutionResult` facts — real provider work happened — and a store holding a perfectly good prior result cannot substitute while the provider is unreachable. That coupling is accepted deliberately at present scale; the migration path, if realization cost ever dominates, is a provider-asserted "this definition pins its realization" strength that would let the key name the definition instead.

**Secret values never enter the key.** §8 forbids retaining a resolved secret, and a digest computed over one would be worse than retention: anyone holding the recorded key could confirm a guessed credential offline. What the key carries is the *requirement* — which reference, delivered how, to which destination name — read from the same requirement list the delivery path resolves, so the two can never disagree about what an attempt asked for.

The consequence is deliberate and is a property of what `exact` means, not an oversight: a Summon whose only change is a **rotated credential** computes the same key and substitutes. A secret is authentication, not data. An author whose output depends on a secret's *value* has misdeclared `exact`, and the alternative — making every secret-declaring Runtime ineligible for substitution — would exclude most real commands for the sake of a case the assertion already disclaims.

### 9.1 Record-encoding impact on the Waking body

Retaining the runtime link extends an **existing frozen record family**. The Waking record body gains an authoritative reference to the successful RuntimeResolutionResult whose local realization it used.

The encoding consequence must be stated precisely:

- the canonical Waking record-body bytes change;
- the Waking body content digest in the CAS changes accordingly;
- pinned canonical-byte fixtures are re-pinned;
- **Waking/RecordId historical observation identity does not become content-derived and does not change its UUIDv7 identity law.**

This is the same observation/content split used throughout `RecordRegistry`: the historical identity answers *which Waking observation is this?* while the body digest answers *which immutable bytes encode that observation?* No durable history exists in the wild, so changing the body encoding is cheap now, but it does not rewrite GIWRI's identity model.

Runtime realization belongs in the execution-comparability model and future exact-reuse compatibility. Historical Wakings that used different exact realizations remain perfectly valid members of one GraphInstance; they simply belong to different execution-environment cohorts where that distinction matters.

For future exact reuse, GIWRI can conservatively compare the historical successful Waking's realization identity against the realization proposed for the new physical execution. If the identities differ, exact runtime compatibility is not established unless a future explicit compatibility policy says otherwise. No graph-wide RuntimeBinding is required to make that decision.

The same per-Waking realization is part of the effective Waking execution envelope where runtime identity can affect execution. Consequently, if a resumed Waking truly runs under a different realization, its deterministic fault locus may also differ. That does not violate the continuation rule that restart identity alone must not reshuffle synthetic weather: the execution environment itself changed.

Milestone 2.1 therefore precedes the authoritative exact-reuse work in Milestone 3, and Milestone 2.2 supplied the first identity that comparison can actually be made of: an OCI realization named by its exact platform manifest, over which "the same userspace" is a checkable claim rather than an assumption. Two constraints on how M3 may use it follow from how it is built, and neither is negotiable. It compares equal only against another **strong** identity — a weak identity establishes nothing, including against another weak one — so a bootstrap-realized Waking remains outside exact reuse rather than being generously admitted to it. And M3 never re-resolves a historical Waking's authored source to decide what that Waking used: the retained result names the realization, and re-resolving a mutable reference would answer a question about today rather than about the run being reasoned over.

Generic reuse code must also not assume the identity is image-shaped. Milestone 2.3 landed a strong realization whose physical form is a store closure rather than a root filesystem, and measured exactly this: one authored workload said twice, differing only in `source`, driven through admission, resolution, realization, reuse, and the sandbox specification by a single function generic over the provider — with the enumeration of what legitimately differs closed and asserted, and no layer inferring that an image and a closure are one environment.

---

## 10. Runtime realization composes with, but does not replace, the sandbox

A Nix closure or OCI image does not itself define GIWRI's Waking semantics.

The provider constructs userspace under RuntimeResolution authority, and the Waking records the successful RuntimeResolutionResult whose realization it actually receives:

```text
Nix / OCI / future provider
          |
          v
RuntimeResolution -> RuntimeResolutionResult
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

This document refines that wording, and [`execution-sandbox-isolation.md`](execution-sandbox-isolation.md) now carries it: Milestone 2.2 landed the first sandboxed Runtime provider's projection there, and Milestone 2.3 landed the per-closure-member form beside it without adding a projection mechanism.

The kernel itself remains executor-supplied rather than part of an ordinary userspace Runtime realization. Kernel-sensitive/GPU workloads may require explicit platform compatibility metadata later.

### 10.1 GIWRI's home, `/etc`, and the `facility_default` environment source

**[Settled 2026-12-03]** Two minimal facilities joined `/proc`, `/dev`, `/tmp` and the secret facility; the plan is `agent-plans/2026-12-03-sandbox-home-etc-and-installable-base.md`.

- **The home.** Every kernel-sandboxed payload has an empty, writable home at `/home/giwri`, owned by its selected identity. It is the `home/` half of the one engine-provided scratch surface whose `tmp/` half is `/tmp`, so one recorded `scratch_bytes`/`scratch_entries` bound covers both; it does not survive the Waking. A whole-tree realization's own `home` is not projected. A scope may be declared beneath it.
- **`HOME`.** The payload is told `HOME=/home/giwri`. Composition gains a third tier: provider default < **facility default** < authored `env`. A facility default replaces a provider's `HOME` (an OCI image's `Env` commonly says `/root`, which the payload could not write) and yields to an authored one. The Waking body records its provenance as the new source keyword `facility_default` — an additive widening of the persisted vocabulary in the shape of `scope_path`, so `WAKING_RECORD_SCHEMA` does not move. The unsandboxed path has no home facility and sets nothing. `giwri check` warns (`authored_home_unwritable`) when an authored `HOME` lies outside `/tmp`, the home, and every writable scope of a Summon using that Runtime.
- **`/etc`.** Generated from a fixed template and never from the host; see `execution-sandbox-isolation.md`, "A grant carries no host configuration with it", for the table. The Runtime's authored `name_service` (`"generated"`, the default, or `"realization"`) decides whether GIWRI writes the three name-service files or leaves the realization's own untouched. It joins Runtime-definition identity only when it is `"realization"`, so every existing identity is unchanged. It is recorded on every kernel-sandboxed Waking's envelope as `name_service`, an additive optional member, and so is in the exact-reuse key.
- **Reuse.** The home, `HOME` and the generated account-file template remain engine constants. The selected payload identity is included in the envelope and exact-reuse key; the layout advances when that process-visible choice is added. The `/etc` template is a build constant; the `name_service` choice is keyed through the envelope.

---

## 11. Runtime is orthogonal to semantic process I/O

Runtime selection does not change the graph's immutable-value dataflow model.

Producer observation and consumer delivery are adapters around immutable semantic values. A value may be captured from stdout, finalized as immutable GIWRI data, carried through ordinary graph dataflow, and later materialized to another process through stdin while the two processes execute under independently selected Runtimes.

The immutable-value boundary is mandatory:

```text
producer stdout / stderr
        |
        v
capture + terminal finalization
        |
        v
immutable GIWRI value
        |
        v
ordinary graph binding
        |
        v
immutable GIWRI value
        |
        v
stdin adapter
        |
        v
consumer process
```

There is no live pipe/channel edge between Summons, and live STDIO is never authoritative or resumable GIWRI state. Runtime describes executable machinery and ambient authority; it does not weaken this process-I/O boundary.

The normative rules for successful, failed, and ambiguous STDIO capture live in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) and [`control-execution-semantics.md`](control-execution-semantics.md). One place where Runtime and that boundary *do* meet is §8.4: a Runtime's declared secret requirements derive whether an unclaimed stream's diagnostic capture is retained. That is a retention derivation and not a dataflow one — it changes what GIWRI writes down, never what the payload may read or write.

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

One layer uses established reproducible-build/package tooling to construct executable userspace. GIWRI's own layer applies content identity, immutable evidence, incremental execution, provenance, and graph causality to the computation itself. RuntimeResolution means the construction step is itself retained as empirical evidence rather than hidden setup, while per-Waking RuntimeResolutionResult provenance records which executable userspace each physical attempt actually received.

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
- The effective `ambiguous_retry` derivation resolves the Summon's Runtime reference first, then derives Waking external-effect authority from the resolved Runtime's effect-capable capabilities; future typed Waking-effect interfaces join that same set — one derivation, one implementation, with the authored-versus-effective recording rules unchanged.
- Runtime definition and Runtime realization are distinct.
- A GraphInstance pins the selected Runtime definition, not one universal physical realization for all Wakings.
- Runtime provider activity is an empirically retained authoritative operation: a durable RuntimeResolution precedes provider activity and RuntimeResolutionResult records its known result.
- RuntimeResolution and RuntimeResolutionResult are historical UUIDv7 record families whose bodies live in the CAS; exact strong realization identity is separate provider/content identity.
- Every Waking records the successful RuntimeResolutionResult whose realization it actually used.
- Successful RuntimeResolutionResults may be reused opportunistically while their local realization remains available and appropriate.
- Cache loss, executor migration, or other physical unavailability may create a new RuntimeResolution/Result. If the pinned Runtime definition permits a mutable provider source, the new result may legitimately identify a different realization.
- Runtime variation between Wakings in one GraphInstance is legitimate retained evidence, not automatically an integrity failure or semantic contradiction.
- Exact runtime constancy, when required, comes from an immutable/locked Runtime definition or a future explicit policy rather than an implicit graph-wide binding record.
- A RuntimeResolution with no result is an ambiguous provider operation, never evidence that a workflow payload ran; Summon `ambiguous_retry` does not govern its replay.
- Weak realizations make no cross-Waking userspace-equivalence claim. The unsandboxed bootstrap records a fresh weak RuntimeResolution/Result per Waking.
- Runtime providers construct executable userspace; GIWRI does not reimplement provider ecosystems.
- OCI is the first hermetic provider milestone (M2.2); Nix follows as the provider-neutrality proof (M2.3). They remain peer provider semantics despite that implementation order.
- Automatic complete host-runtime reconstruction is not required and is initially a non-goal.
- Unsandboxed host execution becomes a bootstrap Runtime realization rather than a permanent parallel execution model and still passes through RuntimeResolution authority/result recording.
- Secrets are Runtime requirements delivered ephemerally through engine-private resolution; they are not ordinary graph values.
- Required payload-secret resolution occurs after Waking authorization and before payload launch.
- Known non-launch is generalized above `SandboxError`; sandbox failure remains one source of pre-launch failure rather than the execution-level vocabulary itself.
- A required-secret pre-launch failure records a known-never-launched WakingResult with a dedicated registered detail code; it is not ambiguous. Ordinary retry policy decides whether the Activation settles or another Waking is permitted.
- An ephemeral secret directory is owner-only `0700`; secret files are `0600`, outside every declared scope and outside project/engine-private roots, unreachable by the alias walk, never harvest candidates, with cleanup recorded.
- Extending the Waking body changes its canonical bytes/content digest and fixtures, not the UUIDv7 historical observation-identity law.
- Sandboxed Wakings combine Runtime realization with the execution view rather than receiving arbitrary ambient host state.
- **[Added 2026-12-04]** A provider input — the preserved bytes a provider's tooling was handed — is named by the result on either outcome, is retained evidence while that result stands, and is distinct from both the definition and the realization identity. Its on-disk copy beside the project is cache.

### Open for Milestone 2.1 implementation

- exact authored TOML spelling;
- exact Runtime-definition identity record shape;
- exact canonical body fields for RuntimeResolution and RuntimeResolutionResult beyond the semantic obligations above;
- the provider-neutral Rust trait/API shape;
- the exact executor-local caching/availability mechanism used to decide whether a successful RuntimeResolutionResult can be reused without new provider activity;
- ~~whether the first minimal secret provider reads explicit invocation environment, OS keychain material, or a small GIWRI-local secret configuration~~ — settled by M2.1 R5: `InvocationSecretSource`, an explicitly configured, one-variable-at-a-time read of the invoking environment; R7 exposes its operator-facing selection as `giwri invoke --secret <reference>=<VARIABLE>`;
- ~~exact secret-file path conventions within the placement law of §8.0~~ — settled by M2.1 R6, below;
- ~~the final registered spelling of the `secret_unresolved` detail code~~ — registered as `secret_unresolved`, with absent terminal evidence;
- ~~exact Rust naming/shape for the generalized `NeverLaunched` / pre-launch-failure type~~ — `AttemptOutcome::NeverLaunched(PreLaunchFailure)`, with `PreLaunchFailure::Sandbox(SandboxError)` and `PreLaunchFailure::SecretUnresolved { reference, detail }`;
- ~~how provider-supplied default environment and Ritual-authored environment compose~~ — authored entries win a name collision, frozen by M2.1 R4: a provider default is ambient convenience supplied beneath the authored contract, not a peer authority over it;
- ~~the precise migration/deprecation schedule for `--unsandboxed`~~ — M2.1 R7 deprecates the flag's operator-facing wording (help text and sandbox-refusal advice move to Runtime-selection vocabulary) while keeping it functional as transitional sugar; no removal date is fixed, consistent with §6's "the existing `--unsandboxed` CLI may remain temporarily";
- exact runtime/platform metadata retained for unsandboxed execution;
- ~~provider-specific RuntimeResolution replay/reconciliation rules, which M2.2/M2.3 must settle against each provider's real behavior~~ — settled for both hermetic providers against their real behaviour, and stated in §4.2 and §4.1 respectively: OCI's is replay-defensible without qualification by the structure of every write on its path, and Nix's is replay-defensible for the substituting path V1 contracts for, measured rather than assumed, with the unmeasured long-local-build interruption carried openly in `DEFERRED.md`. Neither borrows Summon `ambiguous_retry`, and neither requires explicit provider reconciliation today;
- provider-specific realization caching and cleanup.

Those are implementation choices constrained by the laws above, not reasons to reopen the Runtime boundary itself.

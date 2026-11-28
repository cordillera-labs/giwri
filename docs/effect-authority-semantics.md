# Waking effect-authority semantics

**Status:** normative architecture, 2026-08-29; documentation freeze accepted, implementation reconciliation pending  
**Scope:** externally observable authority granted to Waking payloads; its separation from filesystem bindings, Runtime realization, engine-side Capture/Publish transitions, ambiguous retry, sandbox delivery mechanisms, and future typed effect interfaces  
**Non-goals:** defining every future hardware/service/IPC adapter; generic exactly-once semantics; reopening the private Waking filesystem boundary; treating Linux/POSIX representation details as workflow semantics

The central architecture law is:

> **A Waking effect is externally observable authority that is not modeled as ordinary immutable dataflow or as a mutable filesystem scope. Linux/POSIX representation is mechanism, not effect identity.**

This corrects the earlier pre-alpha model in which `effect` appeared as a fifth path-shaped filesystem `BindingKind`. That representation conflated two independent questions: which files exist in the Waking's private execution view, and what authority the payload has to interact with external systems. The distinction is now first-class.

---

## 1. Filesystem bindings are a closed four-kind algebra

The Waking filesystem binding algebra contains exactly:

- `read` — existing immutable content, read-only;
- `edit` — existing immutable content with a private writable descendant;
- `create` — fresh private persistence-eligible state;
- `scratch` — fresh private disposable state.

These four kinds describe **only the engine-constructed private filesystem view**. They compose by the path-scope and origin/lifecycle rules in [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md).

There is no filesystem `effect` binding in the settled model.

> **If a thing is a filesystem binding, it is private Waking state. If it is an effect, its semantic authority is modeled separately.**

The legacy `BindingKind::Effect` plumbing is gone from the parser and the sandbox. Because GIWRI has never had a public compatibility commitment, its removal was a breaking pre-1.0 surface correction rather than a compatibility migration, and it landed with the authored Ritual-surface version `giwri_schema = "0.3.0"`.

---

## 2. Mutable host filesystem state crosses through Capture and Publish

Persistent filesystem changes are deliberately **not** Waking effects.

The normal boundary is:

```text
mutable host filesystem
        |
      Capture
        v
immutable GIWRI state
        |
    Materialize
        v
private Waking filesystem
        |
      Waking
        v
immutable retained state
        |
      Publish
        v
mutable host filesystem
```

Capture and Publish are engine-side authority-bearing transitions with their own observations, attempts, failure/ambiguity rules, and provenance. Their graph-facing semantics are owned by [`boundary-summon-semantics.md`](boundary-summon-semantics.md): `project.capture` is established once during GraphInstance admission, later explicit Capture Summons are distinct observations inside the project Capture grant, and Publish is an engine-side dataflow sink with its own terminal outcomes. Publish can be caused by workflow control, but it does not grant the arbitrary Waking payload a writable alias to its destination.

> **Persistent filesystem mutation leaves a Waking through immutable state and Publish, not through a host bind mount.**

A future direct-host-filesystem capability would be a deliberate exception requiring the separate architecture work listed in [`waking-host-filesystem-boundary.md`](waking-host-filesystem-boundary.md). It must not reappear by calling a path an effect.

---

## 3. Effects are semantic authority, not POSIX object classes

Common Waking effects include or are expected to include:

- network access;
- hardware or accelerator access;
- selected device interaction;
- specific Unix sockets or service channels;
- inherited or engine-created process channels and file descriptors;
- IPC facilities;
- future typed service adapters.

Some of these are represented by Linux using pathnames or file descriptors. That does not make them filesystem bindings.

Examples:

- a TCP socket is a file descriptor but has no Waking filesystem scope;
- a Unix-domain socket may have a pathname, but the semantic authority is to communicate through a selected socket/service interface, not to edit a filesystem subtree;
- `/dev/nvidia0` is reached through a device node, but GPU/device authority is not permission to mutate an arbitrary host path;
- stdin/stdout, pipes, `eventfd`, or other process channels are file-descriptor mechanisms, not durable filesystem state.

> **“Everything is a file” is not a GIWRI ontology.**

The engine records and reasons about the authority that can affect behavior. The operating system may realize that authority with namespaces, descriptors, device nodes, sockets, ioctls, proxies, brokers, or another mechanism without changing the semantic category.

---

## 4. Runtime capabilities are the first Waking-effect surface

The current implemented effect-authority vocabulary already has one clean member: the Runtime capability `network`.

A Runtime declares ambient process authority once; a Summon selects that Runtime. `network` is classified as effect-capable because a payload with network access may cause externally observable or durable change outside GIWRI even though no host filesystem path is writable.

Current V1 effective Waking effect authority is therefore derived from the effect-capable capabilities of the resolved Runtime definition.

The current `network` capability is deliberately coarse bootstrap semantics, not the intended final granularity of network authority. A later graduated network grant should be able to describe a narrower effective extent across independently meaningful dimensions such as:

- destination identity, including domain names and/or address/CIDR sets where the mechanism can enforce them truthfully;
- transport/protocol such as TCP or UDP;
- destination port or port range;
- resolver/DNS policy where name-based authority requires it.

The exact authored surface, normalization rules, and enforcement mechanism are not frozen here. In particular, a domain-name grant must not be silently reduced to whatever address happened to resolve once if that would weaken the declared authority; DNS changes, rebinding, shared addresses, redirects, proxies, and similar cases need their own mechanism evidence before name-level semantics are claimed. Address/protocol/port filtering and name-level policy may therefore use different enforcement mechanisms while remaining one semantic network-authority extent.

> **Network authority is granted only to its declared extent; the current all-or-nothing `network` capability is an implementation limitation, not the final authority model.**

The complete effective network extent used by a Waking is behavior-affecting authority and therefore belongs in the effective Waking execution envelope and retained non-secret provenance.

Future effect mechanisms should be added only when their actual semantics are known. Some may fit the Runtime capability vocabulary; others may require a more specific typed interface with identity and parameters of its own. GIWRI should not invent a generic string/path `effect` surface merely to reserve syntax.

A future typed effect interface must state at least:

1. what external authority is granted;
2. how the payload receives or addresses it;
3. what part of that mechanism belongs in the effective Waking envelope;
4. what sandbox/host integration enforces the grant;
5. what non-secret provenance is retained;
6. whether and why an ambiguous Waking is replay-safe by default;
7. whether the authority is portable to another executor or inherently host-local.

---

## 5. Effect delivery is adapter-specific

An effect interface may create a process-visible facility, but that facility is an implementation of the typed authority rather than a generic filesystem scope.

For example, a future adapter could:

- preserve the host network namespace or construct a filtered one;
- bind a selected device node into the private root;
- create a private proxy socket inside the root;
- inherit a particular file descriptor;
- connect a pipe to a service process;
- broker a hardware API through an engine-owned helper.

The adapter owns that delivery law. It must expose only the authority it declares and must not imply access to sibling host objects merely because Linux uses a pathname to reach the selected facility.

Consequently, generic sandbox `ScopeGrant` is reserved for materialized filesystem scopes. A typed effect adapter may add its own mount, descriptor, namespace, or broker configuration where necessary, but `effect -> writable ScopeGrant` is not part of the settled architecture.

---

## 6. Ambiguous retry follows effective external authority

The existing ambiguity law survives unchanged in purpose:

```text
no Waking external-effect authority
    -> ambiguous_retry defaults safe

one or more Waking external-effect authorities
    -> ambiguous_retry defaults unsafe
```

Today, the first branch is determined entirely from the resolved Runtime's effect-capable capability set. When typed Waking-effect interfaces are added, they join the same effective-authority set.

The engine does not infer which concrete external operation arbitrary shell code performed. `network` may have been unused, may have sent a harmless request, or may have caused durable state elsewhere. The grant is enough to make the unknown-outcome case conservative.

This is separate from engine-side Publish or RuntimeResolution ambiguity. Those operations have their own attempt/result records and replay rules. In particular, `publish_ambiguous` is a Publish boundary-Activation outcome, not a Waking ambiguity class. A Publish after a completed Waking does not retroactively make that Waking effectful.

---

## 6.1 Effect authority and `reuse = "exact"` cannot be declared together

**[Stated 2026-09-05]** A Summon declaring `reuse = "exact"` whose resolved Runtime grants any effect-capable authority is a **located validation error**, raised where the Runtime reference is resolved, naming both the Summon and the Runtime.

The two declarations contradict each other. `exact` asserts that this Summon's result is a function of its process-visible execution contract, and acting on it is precisely a decision **not to run the command**. A command that may change the world outside its private view is one whose *effect* is part of what running it means. Honouring `exact` would silently withhold an effect the author asked for; honouring the effect would make `exact` a word with no consequence. There is no defensible third reading, so the graph is refused rather than reconciled at run time.

This is a refusal, not a permanent exclusion. What is missing is an authored way to say **this effect is idempotent** — that performing it twice is indistinguishable from performing it once, so declining to perform it again is safe. Such a declaration would need its own vocabulary, its own provenance, and its own conformance story about what an author is entitled to assert on an adapter's behalf; none of that is settled, and inferring idempotency from a capability name would be exactly the domain claim §3 keeps out of the kernel. The follow-up is recorded in `DEFERRED.md`.

Until then the conservative composition is available and is the one to reach for: put the effectful step in its own `reuse = "never"` Summon and let the deterministic computation around it assert `exact`.

---

## 7. Provenance records semantic authority

A Waking's durable envelope should retain the non-secret semantic authority that could have affected its behavior, not incidental POSIX representation details.

For the current coarse Runtime capability `network`, record that effective capability and the enforcement strength required by its owning semantics. When graduated network authority lands, record its complete effective destination/name/address, protocol, port, and resolver policy to the extent those dimensions are part of the accepted semantic contract. For a future typed device/socket/channel interface, record the stable interface identity and behaviorally relevant parameters necessary to compare or explain Wakings.

Do not record a host pathname merely because the Linux implementation used one unless that pathname itself is semantically observable and behaviorally relevant under the typed interface contract.

Secrets remain separate: a credential may enable an effect, but secret values are never effect identity or retained provenance.

---

## 8. Authored-surface consequence

The pre-alpha authored form:

```toml
binding = [
  { kind = "effect", path = "/something" },
]
```

is retired.

The settled filesystem form is:

```toml
binding = [
  { kind = "read",    path = "/input" },
  { kind = "edit",    path = "/workspace" },
  { kind = "create",  path = "/out" },
  { kind = "scratch", path = "/scratch" },
]
```

Network authority already has its own surface:

```toml
[ritual.runtime.networked]
capabilities = ["network"]
```

No generic replacement `effect = [...]` syntax is introduced by this decision. New Waking-authority syntax appears with a concrete typed capability/interface, not before.

Typed result values, declared outcome labels and the consumers admitted on them, and Vigils may carry or adjudicate a workflow-level request for additional authority, but none of those mechanisms grants authority by itself. A later Waking receives only the authority declared for its own pinned Summon/Runtime/interface contract. GIWRI therefore needs no generic escalation authority primitive and never mutates an already-authorized Waking envelope in place. The separate filesystem-boundary surface is Capture/Publish under [`boundary-summon-semantics.md`](boundary-summon-semantics.md), not a generic effect escape hatch.

Because removal of an accepted key value is breaking while the major version is zero, this decision advanced the Ritual authored surface to `0.3.0`. Pre-alpha `0.2.4` documents are not promised automatic migration; development stores and fixtures were regenerated under the repository's accepted pre-1.0 compatibility policy.

---

## 9. Conformance

The architecture is satisfied when:

- the filesystem binding vocabulary is exactly `read`, `edit`, `create`, `scratch`;
- no generic `effect` binding contributes a path scope, materialization origin, harvest rule, `ScopeGrant`, or `GIWRI_SCOPE_*` variable;
- persistent external filesystem mutation is performed through engine-side Publish rather than a Waking host bind;
- network remains effect-capable without becoming a filesystem scope;
- future device/socket/channel authority is typed by semantic interface rather than generic path spelling;
- `ambiguous_retry` derives from effective Waking effect authority, currently the resolved Runtime's effect-capable capabilities;
- Publish and RuntimeResolution retain their own ambiguity/provenance semantics rather than being folded into Waking effect authority;
- inspection can explain the private filesystem view, Waking external-effect authority, and engine-side boundary transitions as separate dimensions.

---

## 10. Implementation reconciliation required

This document intentionally freezes semantics before changing implementation. The following existing pre-alpha machinery is obsolete and must be removed or repartitioned in a separately authorized implementation plan:

- `BindingKind::Effect` and its parser/canonical encoding cases;
- effect participation in path-scope/refinement validation;
- `Origin::External` as a filesystem-view origin for generic effects;
- conversion of generic effect bindings into sandbox `ScopeGrant`s or writable scope grants;
- `GIWRI_SCOPE_*` derivation for generic effects, if any path reaches it;
- `ambiguous_retry` derivation from Summon effect bindings;
- fixtures/examples whose only external authority is represented by a path-shaped effect binding. (The worked example in `crates/giwri-grammar/src/worked_example.rs` already carries none: it mirrors the documented surface byte for byte, and the documented example moved to a `networked` Runtime with this remodel.)

The filesystem-boundary successor to the retired key — engine-side Capture and Publish Summons as a third authoring dimension, carried by the same `0.3.0` revision — is frozen in [`boundary-summon-semantics.md`](boundary-summon-semantics.md), planned in `agent-plans/2026-08-29-boundary-summons-plan.md`, and recorded in `DEFERRED.md`. `project.capture` remains an instance-admission Capture rather than a hidden Summon, while later explicit Capture Summons are distinct causal observations.

That implementation work must preserve the existing Runtime `network` capability behavior and the Capture/Publish filesystem boundary while advancing the authored Ritual surface to `0.3.0`.

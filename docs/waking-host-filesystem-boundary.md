# Waking host-filesystem boundary

**Status:** normative architecture, 2026-08-29.  
**Scope:** the boundary between a Waking's process-visible filesystem and mutable host filesystem state; the role of Materialize, Capture, Publish, Runtime projection, and effect authority at that boundary  
**Non-goals:** defining the full future typed effect-interface vocabulary; defining a future direct-host-filesystem capability; changing Capture or Publish codecs

The architecture law is:

> **An ordinary Waking executes against an engine-constructed private filesystem view. Raw mutable host filesystem state is not ordinary Waking input, workspace, or effect authority.**

The purpose of this boundary is not to pretend the host filesystem does not exist. It is to keep mutable ambient host state from becoming an accidental execution dependency. GIWRI should normally move filesystem state across the Waking boundary through explicit semantic transitions:

```text
mutable host filesystem
        |
      Capture
        |
        v
immutable GIWRI value
        |
    Materialize
        |
        v
private Waking view
        |
      Waking
        |
        v
immutable retained value
        |
      Publish
        |
        v
mutable host filesystem
```

Runtime realization follows the same execution-side rule: a Runtime provider may supply executable userspace, but the sandbox presents that userspace as a Runtime projection inside the private root. It is not permission for the payload to browse the executor's ambient filesystem.

---

## 1. The ordinary Waking view is constructed, not inherited

A sandboxed Waking normally sees only filesystem objects deliberately placed into its private root:

- immutable values materialized for declared `read` / `edit` inputs;
- fresh private `create` / `scratch` namespaces;
- a declared `cache` binding's overlay over an immutable generation of the project's own `.giwri/cache/<name>`, which the engine owns, claims, and republishes — a declared, engine-owned path, never a raw bind of a host directory ([`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §10a);
- the selected Runtime realization's projected userspace;
- GIWRI-owned facilities such as `/tmp`, the home `/home/giwri`, `/proc`, the minimal `/dev` with a private `/dev/shm` and links to the process's own descriptors, GIWRI's own `/etc` generated from a fixed template (never from the host's), and secret delivery;
- other explicitly specified engine-created process surfaces.

Those objects may physically be implemented by copies, reflinks, bind mounts of engine-created materializations, tmpfs instances, or another equivalent mechanism. Their physical source is not semantic. The semantic property is that they form the Waking's declared private execution view rather than an ambient window into mutable host state.

> **A process-visible pathname is not authority to whatever happens to exist at that pathname on the host.**

The settled execution-view model follows this rule: `read` and `edit` are materialized from immutable values and `create` and `scratch` are fresh. The pre-alpha implementation still contains a legacy `Effect`/`Origin::External` filesystem-plumbing case; [`effect-authority-semantics.md`](effect-authority-semantics.md) retires that case rather than granting it new meaning. OCI Runtime extraction likewise produces an executor-local userspace realization that is projected into the sandbox rather than exposing the host root.

---

## 2. Capture and Publish are the normal mutable-filesystem crossings

Raw mutable filesystem state should normally enter GIWRI through **Capture**, before it becomes graph dataflow. GraphInstance admission performs the project Capture exactly once under the project `[capture]` authority before any selected entry Activation becomes eligible and pins it as `project.capture`. Explicit Capture Summons may make later causal observations, but only by refining that same project grant. Capture observes selected mutable state and turns it into an immutable GIWRI value plus authoritative observation. The detailed graph-facing contract is [`boundary-summon-semantics.md`](boundary-summon-semantics.md).

Mutable filesystem state should normally be changed by GIWRI through **Publish**, after an immutable value has been selected for an explicit external transition. Publish is an engine-side external transition with its own attempt/history semantics; it is not Waking effect authority and it is not a Waking receiving a writable alias to the destination. The boundary-Summon surface is safe/create-only; merge and force Publish are standalone CLI operations (`giwri publish --mode`) rather than authored Summons. Merge/force Publish performs its own preservation Capture internally before any destructive mutation; preservation-first is a Publish invariant rather than an authored requirement to wire a Capture predecessor.

This yields the default rule:

> **Capture imports mutable filesystem state. Materialize presents immutable state privately. Publish exports selected immutable state. A Waking does not need the raw host filesystem merely because its computation ultimately reads or changes files outside GIWRI.**

Safe Publish and future `--merge` / `--force` Publish remain on the engine side of this boundary. Adding richer Publish mutation semantics does not by itself create any new Waking filesystem authority or reopen Waking credential provenance.

---

## 3. Waking effects are outside the filesystem binding algebra

Waking external-effect authority is modeled separately from the private filesystem view. The owning semantics are [`effect-authority-semantics.md`](effect-authority-semantics.md).

The filesystem binding vocabulary is exactly `read`, `edit`, `create`, and `scratch`. Effects such as network access, selected hardware/device interaction, sockets, service/process channels, or future IPC adapters may be realized by Linux through namespaces, file descriptors, device nodes, or path-addressed sockets, but those mechanisms do not turn them into filesystem scopes.

> **A pathname used by an effect adapter is not a host-filesystem binding. A file descriptor used by an effect adapter is not filesystem state.**

A concrete effect adapter may deliberately add a selected process-visible facility to the private root or descriptor table. That adapter must define the authority and delivery mechanism explicitly. Generic Waking effect authority never implies a raw host path, arbitrary bind mount, harvestable filesystem scope, or `GIWRI_SCOPE_*` address.

Persistent external filesystem mutation is different again: Capture imports mutable host state and Publish exports selected immutable state. Publish remains engine-side and does not retroactively make the Waking that produced its source value effectful.

---

## 4. Direct host-filesystem access is an exceptional future feature

Some future workload may establish that a Waking genuinely must operate on an externally owned host filesystem object in place. That requirement is not forbidden, but it is not inferred from current bindings and must not arrive accidentally through an implementation shortcut.

A direct-host-filesystem feature requires an explicit architecture decision covering at least:

1. the authored authority that names or selects the external object;
2. whether the object is read-only, writable, or effectful;
3. how path identity and host locality enter the execution envelope;
4. how host ownership, ACLs, supplementary groups, and other credential state affect behavior and provenance;
5. how sandbox absence/aliasing laws are narrowed for that object without exposing unrelated host state;
6. how retries and ambiguous effects are handled when mutation may already have occurred;
7. how remote execution treats a host-local object that may not exist on another executor;
8. how the feature differs from Capture-before-execution or Publish-after-execution, and why those ordinary transitions are insufficient.

Until such a feature is deliberately accepted, the absence of raw host filesystem access is a feature of the Waking model, not a missing convenience mount.

---

## 5. Consequences for identity and provenance

The private-view rule removes whole classes of host-specific state from ordinary Waking equivalence. A sandboxed Waking should not need to record arbitrary host path ownership, ACLs, group membership, mount topology, or mutable directory contents merely because the executor has them: ordinary Wakings do not observe those objects.

This does not mean all host variation disappears. Process-visible Runtime facts, sandbox credentials, kernel behavior, granted network authority, device/facility behavior, and other actual execution surfaces still belong in the execution contract or provenance where they can affect behavior.

The rule is narrower:

> **Do not retain host-filesystem provenance for state the Waking cannot observe. If a future feature makes such state observable, reopen the execution-envelope question at that feature boundary.**

Engine-side Capture and Publish record their own source/destination observations and outcomes under their respective semantics; those facts are not retroactively Waking provenance.

---

## 6. Conformance

The architecture is satisfied when all of the following remain true:

- ordinary sandboxed Wakings cannot traverse the executor's ambient host root;
- `read` / `edit` inputs come from immutable values rather than live mutable paths;
- `create` / `scratch` begin in private engine-created state;
- Runtime userspace is projected into the private root rather than granting ambient host access;
- Waking external-effect authority is not represented as a filesystem binding or raw host-path grant;
- a concrete typed effect adapter may expose only the process surface its own authority contract specifies;
- GraphInstance admission establishes `project.capture` exactly once before entry Activations and explicit Capture Summons only refine the project Capture grant;
- Capture is the ordinary mutable-filesystem-to-immutable transition;
- Publish is the ordinary immutable-to-mutable transition and remains engine-side;
- safe Publish requires no preservation Capture because it does not overwrite or delete existing state;
- future destructive Publish modes own their preservation Capture internally and do not create Waking filesystem authority;
- a future direct-host-filesystem feature cannot land without an explicit authority, provenance, sandbox, and retry/ambiguity design.

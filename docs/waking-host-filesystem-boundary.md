# Waking host-filesystem boundary

**Status:** normative architecture, 2026-08-29.  
**Scope:** the boundary between a Waking's process-visible filesystem and mutable host filesystem state; the role of Materialize, Capture, Publish, Runtime projection, and effect authority at that boundary  
**Non-goals:** changing the current binding syntax; defining a future direct-host-filesystem capability; changing Capture or Publish codecs; defining non-filesystem effects such as network or hardware access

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
- the selected Runtime realization's projected userspace;
- GIWRI-owned facilities such as `/tmp`, `/proc`, the minimal `/dev`, and secret delivery;
- other explicitly specified engine-created process surfaces.

Those objects may physically be implemented by copies, reflinks, bind mounts of engine-created materializations, tmpfs instances, or another equivalent mechanism. Their physical source is not semantic. The semantic property is that they form the Waking's declared private execution view rather than an ambient window into mutable host state.

> **A process-visible pathname is not authority to whatever happens to exist at that pathname on the host.**

The current execution-view implementation already follows this rule. `read` and `edit` are materialized from immutable values, `create` and `scratch` are fresh, and the current `effect` origin materializes no external host object into the view. OCI Runtime extraction likewise produces an executor-local userspace realization that is projected into the sandbox rather than exposing the host root.

---

## 2. Capture and Publish are the normal mutable-filesystem crossings

Raw mutable filesystem state should normally enter GIWRI through **Capture**, before it becomes graph dataflow. Capture observes selected mutable state and turns it into an immutable GIWRI value plus authoritative observation.

Mutable filesystem state should normally be changed by GIWRI through **Publish**, after an immutable value has been selected for an explicit external transition. Publish is an engine-side effect with its own attempt/history semantics; it is not a Waking receiving a writable alias to the destination.

This yields the default rule:

> **Capture imports mutable filesystem state. Materialize presents immutable state privately. Publish exports selected immutable state. A Waking does not need the raw host filesystem merely because its computation ultimately reads or changes files outside GIWRI.**

Safe Publish and future `--merge` / `--force` Publish remain on the engine side of this boundary. Adding richer Publish mutation semantics does not by itself create any new Waking filesystem authority.

---

## 3. Effect authority is not raw-path authority

An effect means that execution is authorized to cause or request some change outside its immutable dataflow. It does **not** follow that the payload must receive a host filesystem path backing that effect.

Effects should be exposed through the narrowest interface that preserves their actual semantics. Depending on the effect, that may be:

- network authority;
- an explicit credential or capability;
- a dedicated device/facility;
- an engine-mediated operation such as Publish;
- a future typed service/adapter boundary;
- another explicitly modeled effect interface.

The existing path-shaped `effect` vocabulary must therefore not be read as a promise that GIWRI will bind an arbitrary host path into the sandbox. In V1 it does not: execution-view assembly treats the effect origin as external and materializes no host object there.

The path-shaped V1 declaration is an **effect-authority label** carried by the current authored algebra. It does not, by itself, promise any process-visible filesystem node at that spelling. An `effect` binding alone may therefore correspond to no object in the private root. If a concrete effect mechanism later exposes a socket, device, directory, proxy, or other process-visible facility, that mechanism must define and authorize the facility explicitly; the existence of the path-shaped declaration is not enough.

Where older documents describe `effect` as "external mutable reality" or refer to "declared effect paths", the controlling interpretation is now:

> **The declaration identifies external effect authority. Its path-shaped spelling is not a raw host path, not an implicit sandbox bind, and not a guarantee that a process-visible object exists there.**

Those documents should be reconciled to this wording when next edited in their domain.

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
- an `effect` declaration alone cannot cause an arbitrary external host path to be mounted into the Waking;
- an `effect` declaration alone does not guarantee that a filesystem object exists at its path-shaped spelling;
- Capture is the ordinary mutable-filesystem-to-immutable transition;
- Publish is the ordinary immutable-to-mutable transition and remains engine-side;
- a future direct-host-filesystem feature cannot land without an explicit authority, provenance, sandbox, and retry/ambiguity design.

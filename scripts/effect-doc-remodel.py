from pathlib import Path
import re

ROOT = Path('.')


def read(path: str) -> str:
    return (ROOT / path).read_text()


def write(path: str, text: str) -> None:
    p = ROOT / path
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(text)


def replace(path: str, old: str, new: str) -> int:
    text = read(path)
    count = text.count(old)
    if count:
        write(path, text.replace(old, new))
    print(f"replace {path}: {count} x {old[:72]!r}")
    return count


def regex(path: str, pattern: str, replacement: str, flags: int = 0) -> int:
    text = read(path)
    updated, count = re.subn(pattern, replacement, text, flags=flags)
    if count:
        write(path, updated)
    print(f"regex {path}: {count} x {pattern[:72]!r}")
    return count


def insert_after(path: str, marker: str, addition: str, sentinel: str) -> None:
    text = read(path)
    if sentinel in text:
        return
    if marker not in text:
        print(f"WARN {path}: insertion marker missing: {marker[:72]!r}")
        return
    write(path, text.replace(marker, marker + addition, 1))


EFFECT_DOC = '''# Waking effect-authority semantics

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

The currently implemented pre-alpha `0.2.3` parser and sandbox still contain the legacy `BindingKind::Effect` plumbing. That code is implementation debt, not surviving architecture. Because GIWRI has never had a public compatibility commitment, removal is a breaking pre-1.0 surface correction rather than a compatibility migration. The next authored Ritual-surface version that implements this correction is reserved as `giwri_schema = "0.3.0"`.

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

Capture and Publish are engine-side authority-bearing transitions with their own observations, attempts, failure/ambiguity rules, and provenance. Publish can be caused by workflow control, but it does not grant the arbitrary Waking payload a writable alias to its destination.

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

This is separate from engine-side Publish or RuntimeResolution ambiguity. Those operations have their own attempt/result records and replay rules. A Publish after a completed Waking does not retroactively make that Waking effectful.

---

## 7. Provenance records semantic authority

A Waking's durable envelope should retain the non-secret semantic authority that could have affected its behavior, not incidental POSIX representation details.

For a Runtime capability such as network, record the effective capability and the enforcement strength required by its owning semantics. For a future typed device/socket/channel interface, record the stable interface identity and behaviorally relevant parameters necessary to compare or explain Wakings.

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

No generic replacement `effect = [...]` syntax is introduced by this decision. New authority syntax appears with a concrete typed capability/interface, not before.

Because removal of an accepted key value is breaking while the major version is zero, implementation of this decision advances the Ritual authored surface to `0.3.0`. Existing pre-alpha `0.2.3` documents are not promised automatic migration; development stores/fixtures may be regenerated under the repository's accepted pre-1.0 compatibility policy.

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
- inspection can explain both the filesystem view and external-effect authority as separate dimensions of the effective Waking envelope.

---

## 10. Implementation reconciliation required

This document intentionally freezes semantics before changing implementation. The following existing pre-alpha machinery is obsolete and must be removed or repartitioned in a separately authorized implementation plan:

- `BindingKind::Effect` and its parser/canonical encoding cases;
- effect participation in path-scope/refinement validation;
- `Origin::External` as a filesystem-view origin for generic effects;
- conversion of generic effect bindings into sandbox `ScopeGrant`s or writable scope grants;
- `GIWRI_SCOPE_*` derivation for generic effects, if any path reaches it;
- `ambiguous_retry` derivation from Summon effect bindings;
- fixtures/examples whose only external authority is represented by a path-shaped effect binding.

That implementation work must preserve the existing Runtime `network` capability behavior and the Capture/Publish filesystem boundary while advancing the authored Ritual surface to `0.3.0`.
'''

write('docs/effect-authority-semantics.md', EFFECT_DOC)

# Broad vocabulary corrections that are safe everywhere they occur.
for p in [Path('README.md'), Path('CLAUDE.md'), *Path('docs').glob('*.md')]:
    text = p.read_text()
    original = text
    text = text.replace(
        '**Immutable state is shared. Mutable state is private. Shared mutable state is an explicit effect.**',
        '**Immutable state is shared. Mutable execution state is private. External authority is explicit.**',
    )
    text = text.replace(
        '**immutable state is shared; mutable execution state is private; shared mutable state is an explicit effect;**',
        '**immutable state is shared; mutable execution state is private; external authority is explicit;**',
    )
    text = text.replace('`read` / `edit` / `create` / `scratch` / `effect`', '`read` / `edit` / `create` / `scratch`')
    text = text.replace('Publish is an explicit effect.', 'Publish is an explicit engine-side external transition, not Waking effect authority.')
    text = text.replace('Publish is an effect.', 'Publish is an engine-side external transition, not Waking effect authority.')
    text = text.replace('Publish/effect attempts', 'Publish attempts and Waking-effect-authority observations')
    if text != original:
        p.write_text(text)

# Authoritative index and public summary.
replace(
    'CLAUDE.md',
    '- `docs/effect-ambiguity-and-retry-semantics.md` — external-effect safety, ambiguous Waking policy',
    '- `docs/effect-authority-semantics.md` — Waking external-effect authority; effects are not filesystem bindings; Capture/Publish own persistent filesystem crossings\n- `docs/effect-ambiguity-and-retry-semantics.md` — external-effect safety and ambiguous Waking policy',
)
replace(
    'README.md',
    '- **GIWRI is semantically opaque to node purpose.** It governs inputs, outputs, resources, capabilities, effects, reuse, gates, notifications, scheduling, and provenance; workflow authors decide what nodes mean.',
    '- **GIWRI is semantically opaque to node purpose.** It governs inputs, outputs, private filesystem scopes, external-effect authority, resources, reuse, gates, notifications, scheduling, and provenance; workflow authors decide what nodes mean.',
)
replace(
    'README.md',
    '- **Immutable state is shared. Mutable execution state is private. External authority is explicit.**',
    '- **Immutable state is shared. Mutable execution state is private. External authority is explicit.** Persistent filesystem state crosses through Capture/Publish; Waking effects such as network or device authority are modeled separately from filesystem bindings.',
)

# Roadmap.
replace(
    'docs/roadmap.md',
    '- `read` / `edit` / `create` / `scratch` semantics;',
    '- `read` / `edit` / `create` / `scratch` private-filesystem semantics plus explicit Waking external-effect authority;',
)
replace(
    'docs/roadmap.md',
    '- Implement the first execution-view backend and `read` / `edit` / `create` / `scratch` bindings.',
    '- Implement the first execution-view backend and `read` / `edit` / `create` / `scratch` bindings. Waking effects are a separate authority dimension; persistent filesystem mutation leaves through Capture/Publish.',
)
insert_after(
    'docs/roadmap.md',
    '### Milestone 2: V1 transactional shell execution and private state\n\n',
    '**Effect-model correction (2026-08-29).** The pre-alpha path-shaped `effect` binding is retired. Filesystem bindings are the closed four-kind private-view algebra `read` / `edit` / `create` / `scratch`; Waking external-effect authority is modeled separately, with Runtime `network` as the first implemented member. Persistent filesystem mutation is an engine-side Publish transition. The next breaking Ritual surface implementing this correction is reserved as `giwri_schema = "0.3.0"`; current `0.2.3` implementation plumbing is not a compatibility constraint. See [`effect-authority-semantics.md`](effect-authority-semantics.md).\n\n',
    '**Effect-model correction (2026-08-29).**',
)

# Technical snapshot.
replace(
    'docs/technical-spec.md',
    'GIWRI governs declared inputs, outputs, filesystem bindings, resources, capabilities, effects, reuse, scheduling, gates, attention, and provenance.',
    'GIWRI governs declared inputs, outputs, private filesystem bindings, resources, external-effect authority, reuse, scheduling, gates, attention, and provenance.',
)
replace(
    'docs/technical-spec.md',
    'A source tree or prior workflow state normally enters execution as immutable content-addressed state. An action that edits existing state receives a private descendant. Sibling actions may edit the same parent concurrently without sharing writes. Mutable host state such as a live checkout, database, device, or external service is an explicit effect.',
    'A source tree or prior workflow state normally enters execution as immutable content-addressed state. An action that edits existing state receives a private descendant. Sibling actions may edit the same parent concurrently without sharing writes. Mutable host filesystem state enters through Capture and leaves through Publish. Other externally observable authority available to a Waking — such as network, hardware/device access, sockets, or service/process channels — is explicit Waking effect authority and is not part of the filesystem binding algebra.',
)
regex('docs/technical-spec.md', r'^\| `effect` \|[^\n]*\n', '', flags=re.M)
replace(
    'docs/technical-spec.md',
    '`create` is therefore not "edit plus permission to create." Both are writable: `edit` begins from inherited immutable state, while `create` begins fresh. Scratch is also fresh and writable, but its content never becomes an artifact or retained failure evidence.',
    '`create` is therefore not "edit plus permission to create." Both are writable: `edit` begins from inherited immutable state, while `create` begins fresh. Scratch is also fresh and writable, but its content never becomes an artifact or retained failure evidence.\n\nEffects are not filesystem bindings. The closed filesystem algebra above describes only the Waking\'s private view. Waking external-effect authority is modeled separately under [`effect-authority-semantics.md`](effect-authority-semantics.md); persistent host-filesystem mutation uses engine-side Capture/Publish rather than a writable host alias.',
)

# Storage/execution-view semantics.
regex('docs/storage-and-execution-view-semantics.md', r'^\| `effect` \|[^\n]*\n', '', flags=re.M)
replace(
    'docs/storage-and-execution-view-semantics.md',
    '`create` is not “edit plus permission to create.” Both are writable. `edit` begins from existing immutable state; `create` begins from a fresh namespace.',
    '`create` is not “edit plus permission to create.” Both are writable. `edit` begins from existing immutable state; `create` begins from a fresh namespace.\n\nThe filesystem algebra ends here. External-effect authority is not a fifth origin/lifecycle mode: it grants access to non-dataflow external interfaces and is modeled under [`effect-authority-semantics.md`](effect-authority-semantics.md). Persistent external filesystem mutation is an engine-side Publish transition, never an ordinary Waking binding.',
)
replace(
    'docs/storage-and-execution-view-semantics.md',
    '- Publish is an engine-side external transition, not Waking effect authority and has preservation-first merge/force semantics.',
    '- Publish is an engine-side external transition with preservation-first merge/force semantics; it is not Waking effect authority.',
)

# Authored surface.
regex(
    'docs/authored-surface-schema.md',
    r'^- \*\*`binding`\*\* — filesystem bindings:.*$',
    '- **`binding`** — filesystem bindings only: `kind` is one of the closed four (`read` / `edit` / `create` / `scratch`); `path` names one node and its descendant scope under the settled path algebra. A trailing slash is insignificant. Equal scopes do not establish priority; the defined equal-scope composition remains `read + edit = edit`. **`effect` is not a binding kind in the settled V1 model.** Waking external-effect authority is declared through effect-capable Runtime capabilities and future typed effect interfaces, never a generic path-shaped binding. See [`effect-authority-semantics.md`](effect-authority-semantics.md).',
    flags=re.M,
)
replace(
    'docs/authored-surface-schema.md',
    'the union of two declarations: any `effect` binding on the Summon, and any effect-capable capability on the **resolved** Runtime definition.',
    'the effective Waking external-effect authority. Today that means the effect-capable capabilities of the **resolved** Runtime definition; future typed effect interfaces join the same effective-authority set when they exist.',
)
replace(
    'docs/authored-surface-schema.md',
    '- non-filesystem `effect` addressing (network, databases, services);',
    '- typed Waking-effect interfaces beyond the current Runtime capability vocabulary (for example selected devices, sockets, service/process channels, and hardware adapters);',
)
insert_after(
    'docs/authored-surface-schema.md',
    '| `0.2.3` | `0.2.3` | `0.0.1` | `0.1.0` |\n',
    '\n**Accepted next breaking Ritual-surface correction (2026-08-29):** `effect` leaves the filesystem binding vocabulary entirely. The currently implemented parser remains `0.2.3`; when the implementation catches up, this breaking pre-1.0 Ritual-domain change advances the authored surface to reserved `giwri_schema = "0.3.0"`. The row is not added to the published mapping table above until that parser/normalizer implementation lands, because the table records released build behavior rather than architecture intent. No backward-compatibility decoder or migration shim is required before 1.0.\n',
    '**Accepted next breaking Ritual-surface correction (2026-08-29):**',
)

# Retry semantics.
replace(
    'docs/effect-ambiguity-and-retry-semantics.md',
    'A Summon may execute an arbitrary shell command. Its declared effects and capabilities may therefore be broad access policies such as network access or authority to interact with effect-causing hardware.',
    'A Summon may execute an arbitrary shell command. Its effective Waking effect authority may therefore be broad, such as Runtime-granted network access or a future typed hardware/device/service interface.',
)
RETRY_SECTION = '''## 3. Defaults follow declared external authority

The default is derived from whether the effective Waking contract grants authority capable of causing externally observable change outside GIWRI's private dataflow state.

```text
no Waking external-effect authority
    -> ambiguous_retry = safe

one or more Waking external-effect authorities
    -> ambiguous_retry = unsafe
```

The authority model is defined by [`effect-authority-semantics.md`](effect-authority-semantics.md). In the currently implemented vocabulary, capabilities live exclusively on the named Runtime definition a Summon selects, and `network` is effect-capable. Elaboration resolves the Runtime first, so the default is derived from the effect-capable capabilities of that exact resolved Runtime definition.

There is no filesystem `effect` binding in the settled model. When future typed effect interfaces are introduced — for example selected hardware, sockets, service/process channels, or IPC adapters — they join the same effective Waking effect-authority set. Each interface must define its own delivery/enforcement contract; POSIX pathname or file-descriptor representation does not make it a filesystem scope.

The workflow author may explicitly override the default on the Summon.

The reason is mechanical rather than interpretive. With no external-effect authority, non-authoritative mutable process state is confined to the Waking's private execution view and can be abandoned before another Waking is created. Once external mutable authority is granted, GIWRI cannot determine what arbitrary code may already have changed before observation was lost.

> **Private execution is replayable by construction. External mutation is replayable only by declaration.**

The existence of any effect-capable authority makes the conservative default `unsafe`; GIWRI does not attempt to infer which granted interface the process exercised or what semantic operation it performed before a crash.

Engine-side Publish and RuntimeResolution are separate authority-bearing operations with their own attempt/result and ambiguity semantics. They do not become Waking effect authority merely because they may cause external change.
'''
regex(
    'docs/effect-ambiguity-and-retry-semantics.md',
    r'## 3\. Defaults follow declared external authority\n.*?\n---\n\n## 4\.',
    RETRY_SECTION + '\n---\n\n## 4.',
    flags=re.S,
)
replace('docs/effect-ambiguity-and-retry-semantics.md', 'A Summon declares no `effect` binding and selects a Runtime declaring no capability.', 'A Summon selects a Runtime declaring no effect-capable capability.')
replace('docs/effect-ambiguity-and-retry-semantics.md', 'A Summon selects a Runtime declaring `network`, or declares an `effect` binding of its own,', 'A Summon selects a Runtime declaring `network`,')
replace('docs/effect-ambiguity-and-retry-semantics.md', 'A Summon with no `effect` binding, selecting a Runtime with no capability,', 'A Summon selecting a Runtime with no effect-capable capability,')
replace('docs/effect-ambiguity-and-retry-semantics.md', "That authority is the union of the Summon's `effect` bindings and the effect-capable capabilities of the Runtime definition the Summon resolves to.", 'Today that authority is the effect-capable capability set of the Runtime definition the Summon resolves to; future typed Waking-effect interfaces join the same effective-authority set.')

# Waking host filesystem boundary.
replace('docs/waking-host-filesystem-boundary.md', '**Non-goals:** changing the current binding syntax; defining a future direct-host-filesystem capability; changing Capture or Publish codecs; defining non-filesystem effects such as network or hardware access', '**Non-goals:** defining the full future typed effect-interface vocabulary; defining a future direct-host-filesystem capability; changing Capture or Publish codecs')
replace('docs/waking-host-filesystem-boundary.md', 'The current execution-view implementation already follows this rule. `read` and `edit` are materialized from immutable values, `create` and `scratch` are fresh, and the current `effect` origin materializes no external host object into the view. OCI Runtime extraction likewise produces an executor-local userspace realization that is projected into the sandbox rather than exposing the host root.', 'The settled execution-view model follows this rule: `read` and `edit` are materialized from immutable values and `create` and `scratch` are fresh. The pre-alpha implementation still contains a legacy `Effect`/`Origin::External` filesystem-plumbing case; [`effect-authority-semantics.md`](effect-authority-semantics.md) retires that case rather than granting it new meaning. OCI Runtime extraction likewise produces an executor-local userspace realization that is projected into the sandbox rather than exposing the host root.')
replace('docs/waking-host-filesystem-boundary.md', 'Publish is an engine-side effect with its own attempt/history semantics; it is not a Waking receiving a writable alias to the destination.', 'Publish is an engine-side external transition with its own attempt/history semantics; it is not Waking effect authority and it is not a Waking receiving a writable alias to the destination.')
HOST_EFFECT_SECTION = '''## 3. Waking effects are outside the filesystem binding algebra

Waking external-effect authority is modeled separately from the private filesystem view. The owning semantics are [`effect-authority-semantics.md`](effect-authority-semantics.md).

The filesystem binding vocabulary is exactly `read`, `edit`, `create`, and `scratch`. Effects such as network access, selected hardware/device interaction, sockets, service/process channels, or future IPC adapters may be realized by Linux through namespaces, file descriptors, device nodes, or path-addressed sockets, but those mechanisms do not turn them into filesystem scopes.

> **A pathname used by an effect adapter is not a host-filesystem binding. A file descriptor used by an effect adapter is not filesystem state.**

A concrete effect adapter may deliberately add a selected process-visible facility to the private root or descriptor table. That adapter must define the authority and delivery mechanism explicitly. Generic Waking effect authority never implies a raw host path, arbitrary bind mount, harvestable filesystem scope, or `GIWRI_SCOPE_*` address.

Persistent external filesystem mutation is different again: Capture imports mutable host state and Publish exports selected immutable state. Publish remains engine-side and does not retroactively make the Waking that produced its source value effectful.
'''
regex('docs/waking-host-filesystem-boundary.md', r'## 3\. Effect authority is not raw-path authority\n.*?\n---\n\n## 4\.', HOST_EFFECT_SECTION + '\n---\n\n## 4.', flags=re.S)
replace('docs/waking-host-filesystem-boundary.md', '- an `effect` declaration alone cannot cause an arbitrary external host path to be mounted into the Waking;\n- an `effect` declaration alone does not guarantee that a filesystem object exists at its path-shaped spelling;', '- Waking external-effect authority is not represented as a filesystem binding or raw host-path grant;\n- a concrete typed effect adapter may expose only the process surface its own authority contract specifies;')

# Portable tree.
replace('docs/portable-tree-and-effect-semantics.md', 'An effect declaration does not silently convert a host pathname into a sandbox bind mount.', 'Waking effect authority is not a filesystem binding and cannot silently convert a host pathname into a sandbox bind mount.')
PORTABLE_EFFECT = '''### 1.1 Effect authority is not filesystem aliasing

Portable tree codecs govern immutable filesystem state. They do not define Waking effect authority.

Persistent mutable filesystem changes cross through Capture and engine-side Publish. Waking effects — network, selected hardware/devices, sockets, service/process channels, and future typed adapters — are modeled separately under [`effect-authority-semantics.md`](effect-authority-semantics.md), regardless of whether a particular Linux mechanism happens to use a pathname or file descriptor.

A future effect adapter may deliberately project a selected device node or socket into the private root, but that is adapter-specific delivery of typed authority. It is not a fifth tree/binding mode and does not expand the Capture/Materialize/Publish codec into a generic host-filesystem aliasing system.
'''
regex('docs/portable-tree-and-effect-semantics.md', r'### 1\.1 Effect authority is not filesystem aliasing\n.*?\n## 2\.', PORTABLE_EFFECT + '\n## 2.', flags=re.S)
replace('docs/portable-tree-and-effect-semantics.md', '- An `effect` declaration alone cannot create an arbitrary raw-host-filesystem alias inside a Waking.', '- No Waking effect authority is represented as an arbitrary raw-host-filesystem alias; effect adapters expose only their explicitly typed process surface.')

# Sandbox.
replace('docs/execution-sandbox-isolation.md', '| 2 | Process-visible filesystem scopes honour the declared read-only / private-writable split: `read` inputs read-only, `edit` working copies and `create`/`scratch` namespaces read-write. An `effect` declaration does not by itself materialize a host object or guarantee that a filesystem node exists at its path-shaped spelling. | Enforced for materialized filesystem scopes; effect authority is separate |', '| 2 | Process-visible filesystem scopes honour the declared read-only / private-writable split: `read` inputs read-only, `edit` working copies and `create`/`scratch` namespaces read-write. Waking external-effect authority is a separate dimension and may add only the typed process surface its adapter defines. | Filesystem half enforced; legacy generic-effect `ScopeGrant` plumbing pending removal |')
replace('docs/execution-sandbox-isolation.md', '| **`landlock` crate** | Official upstream Rust binding for the Landlock LSM (Linux 5.13+), used at ABI V5. Unprivileged, no-root filesystem access control applied after the root is constructed: read-only on `/`, read-write on `/tmp`, `/dev`, and each materialized writable filesystem scope. An `effect` authority label does not acquire filesystem authority merely by being path-shaped. **Load-bearing, not defense in depth** — see below. Official project from the Landlock kernel maintainers. |', '| **`landlock` crate** | Official upstream Rust binding for the Landlock LSM (Linux 5.13+), used at ABI V5. Unprivileged, no-root filesystem access control applied after the root is constructed: read-only on `/`, read-write on `/tmp`, `/dev`, and each materialized writable filesystem scope. Waking effects are not generic filesystem scopes; a typed effect adapter that needs a device/socket mount must add only that selected facility. **Load-bearing, not defense in depth** — see below. Official project from the Landlock kernel maintainers. |')
replace('docs/execution-sandbox-isolation.md', 'A path-shaped `effect` declaration is not a materialized filesystem scope merely by declaration. If a future concrete effect adapter exposes a process-visible facility, that adapter must add the facility to the private root explicitly and define its authority; the generic `effect` spelling does not manufacture a bind source.', 'Waking external-effect authority is not a materialized filesystem scope. If a concrete typed effect adapter exposes a process-visible facility, that adapter must add the selected facility to the private root, descriptor table, namespace, or broker configuration explicitly and define its authority; the generic filesystem scope machinery does not manufacture an effect surface.')
insert_after('docs/execution-sandbox-isolation.md', 'This document has two halves, and the separation is load-bearing. ', '**Implementation reconciliation note (2026-08-29).** The accepted effect-authority remodel removes generic `BindingKind::Effect` from the filesystem algebra. The current pre-alpha sandbox path still converts that legacy variant through generic `ScopeGrant` plumbing; this is now explicit implementation debt and must be removed before the reserved `0.3.0` authored surface is implemented. The measured network capability path remains valid and is the first real Waking-effect mechanism. See [`effect-authority-semantics.md`](effect-authority-semantics.md).\n\n', '**Implementation reconciliation note (2026-08-29).**')

# Runtime.
replace('docs/runtime-environment-and-secret-semantics.md', '- which external mutable paths are explicit effects.', '- what Waking external-effect authority is granted; this is separate from the filesystem view.')
replace('docs/runtime-environment-and-secret-semantics.md', 'Waking execution view\n    semantic inputs\n    private edit/create/scratch state\n    explicit effect bindings', 'Waking execution view\n    semantic inputs\n    private read/edit/create/scratch filesystem state\n              +\nWaking external-effect authority\n    effect-capable Runtime capabilities\n    future typed devices/sockets/service channels')
replace('docs/runtime-environment-and-secret-semantics.md', '- capabilities and effect authority;', '- Runtime capabilities and Waking external-effect authority;')
insert_after('docs/runtime-environment-and-secret-semantics.md', '> **Runtime machinery is not workflow input merely because the process depends on it.**\n', '\nThe same separation now applies to effects: a Runtime may grant ambient external authority such as `network`, but that authority is not a filesystem binding even when Linux exposes a future device/socket effect through a path or file descriptor. See [`effect-authority-semantics.md`](effect-authority-semantics.md).\n', 'The same separation now applies to effects:')

# State transition and Publish vocabulary.
replace('docs/state-transition-and-dataflow-semantics.md', 'Publish is an explicit engine-side external transition, not Waking effect authority. It is never implied by preserving output values or recording workflow results.', 'Publish is an explicit engine-side external transition. It is never implied by preserving output values or recording workflow results, and it is not Waking effect authority.')
replace('docs/state-transition-and-dataflow-semantics.md', 'A message declared on a Publish effect in a Ritual derives its source/authorship from the pinned RitualRevision/effect site rather than from the runtime principal that happens to execute the effect.', 'A message declared on a Publish operation in a Ritual derives its source/authorship from the pinned RitualRevision/Publish site rather than from the runtime principal that happens to authorize or execute the transition.')
replace('docs/state-transition-and-dataflow-semantics.md', '- capabilities, network/effect permissions, and resource/runtime constraints that can change behavior;', '- Runtime capabilities, typed Waking-effect authority, and resource/runtime constraints that can change behavior;')

# Persistence freeze.
replace('docs/persistence-schema-freeze-requirements.md', '- **immutable state is shared; mutable execution state is private; external authority is explicit;**', '- **immutable state is shared; mutable execution state is private; external authority is explicit; filesystem mutation crosses through Capture/Publish rather than Waking bindings;**')
replace('docs/persistence-schema-freeze-requirements.md', '- `ambiguous_retry` is a closed Summon-level `safe` / `unsafe` policy, defaulting to `safe` when no external-effect authority is declared and `unsafe` when any external-effect authority is declared; an explicit declaration overrides the default;', '- `ambiguous_retry` is a closed Summon-level `safe` / `unsafe` policy, defaulting to `safe` when no Waking external-effect authority is granted and `unsafe` when any is granted; today that authority is the effect-capable capability set of the resolved Runtime, with future typed effect interfaces joining the same set; an explicit declaration overrides the default;')
replace('docs/persistence-schema-freeze-requirements.md', '- **Publish** applies selected immutable state to an external mutable filesystem and is an explicit effect; Promotion does not imply Publish and Publish does not imply Promotion;', '- **Publish** applies selected immutable state to an external mutable filesystem as an engine-side external transition; it is not Waking effect authority. Promotion does not imply Publish and Publish does not imply Promotion;')
replace('docs/persistence-schema-freeze-requirements.md', '- [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md)', '- [`effect-authority-semantics.md`](effect-authority-semantics.md)\n- [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md)')

# Control overview.
replace('docs/control-execution-semantics.md', '- declared inputs, bindings, resources, capabilities, effects, reuse/retry policy, and result contract;', '- declared inputs, private filesystem bindings, resources, effective Waking external-effect authority, reuse/retry policy, and result contract;')
replace('docs/control-execution-semantics.md', 'and [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md).', '[`effect-authority-semantics.md`](effect-authority-semantics.md), and [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md).')

# Architecture synthesis surviving principle.
replace('docs/architecture-freeze-synthesis.md', '- **Immutable shared artifacts, private mutable state, and explicitly declared effects.** Authority over recorded evidence remains engine-owned.', '- **Immutable shared artifacts, private mutable execution state, and explicitly declared external authority.** Filesystem mutation crosses through Capture/Publish; Waking effects are a separate authority dimension. Authority over recorded evidence remains engine-owned.')

# Operation-message terminology.
replace('docs/operation-message-semantics.md', '## Ritual-declared effect messages', '## Ritual-declared external-transition messages')
replace('docs/operation-message-semantics.md', 'A Ritual may supply an optional message to an explicit authority-bearing infrastructure effect such as Publish either as a literal or through an ordinary immutable binding.', 'A Ritual may supply an optional message to an explicit authority-bearing engine transition such as Publish either as a literal or through an ordinary immutable binding.')
replace('docs/operation-message-semantics.md', "the effect's message input", "the operation's message input")
replace('docs/operation-message-semantics.md', 'When the effect creates a `PublishAttempt`', 'When the Publish operation creates a `PublishAttempt`')
replace('docs/operation-message-semantics.md', 'the pinned RitualRevision/effect site', 'the pinned RitualRevision/Publish site')
replace('docs/operation-message-semantics.md', 'Message source provenance and effect authority provenance remain distinct.', 'Message source provenance and Publish-operation authority provenance remain distinct.')
replace('docs/operation-message-semantics.md', 'principal = principal exercising effect authority, where known', 'principal = principal authorizing the Publish transition, where known')
replace('docs/operation-message-semantics.md', 'literal messages and ordinary message bindings in Ritual effects', 'literal messages and ordinary message bindings in Ritual external transitions')

# Broad old retry-derivation wording that can occur in several docs.
for p in [Path('README.md'), Path('CLAUDE.md'), *Path('docs').glob('*.md')]:
    text = p.read_text()
    original = text
    text = text.replace(
        'the union of any `effect` binding on the Summon and any capability on the **resolved** Runtime definition whose class is effect-capable',
        'the effect-capable capabilities of the **resolved** Runtime definition; future typed Waking-effect interfaces join the same effective-authority set when they exist',
    )
    text = text.replace(
        "the Summon's `effect` bindings and the effect-capable capabilities of the Runtime definition the Summon resolves to",
        'the effect-capable capabilities of the Runtime definition the Summon resolves to, plus future typed Waking-effect interfaces when such interfaces exist',
    )
    if text != original:
        p.write_text(text)

# Audit all Markdown for stale legacy binding-model language. Historical migration
# references are allowed, but the log makes every remaining occurrence reviewable.
patterns = [
    re.compile(r'kind\s*=\s*["\']effect["\']'),
    re.compile(r'\|\s*`effect`\s*\|'),
    re.compile(r'`effect` binding'),
    re.compile(r'`effect` bindings'),
    re.compile(r'path-shaped `effect`'),
    re.compile(r'declared effect path', re.I),
    re.compile(r'read` / `edit` / `create` / `scratch` / `effect`'),
]
print('\n=== remaining effect-binding-model references ===')
for p in [Path('README.md'), Path('CLAUDE.md'), *sorted(Path('docs').glob('*.md'))]:
    if p == Path('docs/effect-authority-semantics.md'):
        continue
    for lineno, line in enumerate(p.read_text().splitlines(), 1):
        if any(rx.search(line) for rx in patterns):
            print(f'{p}:{lineno}: {line}')

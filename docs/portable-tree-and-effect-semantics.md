# Portable tree and effect semantics

**Status:** Accepted architecture, 2026-08-29.
**Scope:** What an immutable GIWRI tree may say about the access state of the entries it names, how that statement is read from and written to a real filesystem, and how a Publish over existing destination state treats access bits the tree does not speak to. This is the boundary at which GIWRI is deliberately *not* a POSIX system.
**Non-goals:** the Waking payload contract, which remains Linux (natively, or inside a guest on a non-Linux host — `execution-sandbox-isolation.md` keeps macOS-native isolation as a non-goal for that reason); direct raw-host-filesystem access from a Waking, whose default prohibition is normative in [`waking-host-filesystem-boundary.md`](waking-host-filesystem-boundary.md); ownership, ACL, or timestamp fidelity; the file-level merge algorithm of `--merge` Publish; any change to tree identity in this document — the V1 flag set is stated, and widening it is its own layout decision.

> **The tree records intent. Each operating system has a codec. Nothing an operating system invented enters identity.**

---

## 1. Why GIWRI is not wedded to POSIX

GIWRI's immutable content model exists so that equal work converges to equal identity across replicas, executors, and time. A tree whose identity carried the POSIX mode word would fail that purpose twice over. Within one operating system, two payloads that produced identical bytes under different `umask` values would produce two artifacts; across operating systems, a mode word has no meaning at all — NTFS carries an ACL, APFS carries a mode plus flags plus an ACL, and neither can be round-tripped through a 12-bit integer without invention.

The intended trajectory is that GIWRI runs on Windows and macOS hosts, even where that requires a dedicated Linux guest for the Waking itself. That trajectory divides the system into two layers with different portability obligations:

- **The Waking payload contract is Linux and private-view based.** `/proc`, `/dev`, `/tmp`, the sandbox identity, Landlock, the helper protocol — all of it is Linux and stays Linux. A non-Linux host supplies a Linux guest; the contract does not bend toward the host. Ordinary Wakings consume materialized immutable state and Runtime projections rather than raw mutable host filesystem paths.
- **Capture and Publish are the cross-OS mutable-filesystem boundary.** They are the normal places where a real host filesystem meets an immutable tree. They therefore carry the whole portability obligation, and they carry it as a *codec*: a total reading of host state into portable flags, and a rendering of portable flags into host state that refuses rather than degrades.

The stronger Waking-side boundary is normative in [`waking-host-filesystem-boundary.md`](waking-host-filesystem-boundary.md): Capture imports mutable filesystem state, Materialize presents immutable state privately, and Publish exports selected immutable state. Waking effect authority is not a filesystem binding and cannot silently convert a host pathname into a sandbox bind mount.

The tree model already satisfies this. `giwri-domain/src/tree.rs` names four entry kinds — `File`, `ExecutableFile`, `Symlink`, `Directory` — with entry names as raw bytes sorted bytewise and exactly one access flag. That is the same abstraction Git has run on every major operating system for two decades, and for the same reason. This document states the principle the model has so far only embodied, so that the next change to `TreeEntryKind` is measured against it.

### 1.1 Effect authority is not filesystem aliasing

Portable tree codecs govern immutable filesystem state. They do not define Waking effect authority.

Persistent mutable filesystem changes cross through Capture and engine-side Publish. Waking effects — network, selected hardware/devices, sockets, service/process channels, and future typed adapters — are modeled separately under [`effect-authority-semantics.md`](effect-authority-semantics.md), regardless of whether a particular Linux mechanism happens to use a pathname or file descriptor.

A future effect adapter may deliberately project a selected device node or socket into the private root, but that is adapter-specific delivery of typed authority. It is not a fifth tree/binding mode and does not expand the Capture/Materialize/Publish codec into a generic host-filesystem aliasing system.

## 2. The four laws

### 2.1 Identity carries intent flags only

An immutable tree entry records its kind and a closed set of **intent flags**. An intent flag names something the *author of the artifact* meant — "this is a program", "this is private" — never something the host filesystem happened to hold. POSIX mode bits, ownership, ACLs, extended attributes, timestamps, immutability flags, and every other host-specific property are outside identity, permanently. Two entries with equal content, equal kind, and equal flags are one entry.

The flag set is closed. Widening it is a tree-layout change under the independent-record-family law of `gather-population-record-encoding.md` — `TREE_RECORD_SCHEMA` advances — and is decided as its own architecture step, never as a side effect of a codec noticing something new on disk.

### 2.2 Codecs are total on read

Capture must map *any* host entry to some kind and flag set, deterministically, from the host's own vocabulary. It never refuses because a host property has no portable expression; it drops that property, which is the whole point. On POSIX the rule is stated below; on another operating system the codec states its own rule for the same flags, and the two rules are independently documented and independently tested.

Determinism is per-host-vocabulary, not cross-host: the same POSIX file reads to the same flags on every POSIX host, and the same NTFS file reads to the same flags on every NTFS host, but the two hosts are not required to agree about a file that crossed between them by some path GIWRI did not control.

### 2.3 Codecs refuse rather than degrade on write

Materialize and Publish render kind and flags into host state. Where the target filesystem cannot represent an entry — a name it forbids, a name that collides case-insensitively with a sibling, a symlink it cannot create with the authority available — the operation **refuses, naming the entry**, before it has changed anything it could not have changed anyway. It never publishes an approximation, renames an entry, or silently omits it. The tree's identity is not the host's problem, and the host's limits are not the tree's; a refusal is the truthful meeting of the two.

Materialize writes into an engine-constructed private execution view. This codec law does not authorize it to render directly onto an arbitrary mutable host path visible to the payload; that would be a different execution authority under [`waking-host-filesystem-boundary.md`](waking-host-filesystem-boundary.md).

This is the same shape as safe Publish's all-or-nothing collision refusal (`state-transition-and-dataflow-semantics.md` §13.1) and is reported the same way.

### 2.4 On mutation, codecs adjust only the bits their flags govern

When Publish writes over an **existing** destination node — which only the `--merge` and `--force` modes do; safe Publish never mutates — GIWRI owns exactly the access state its flags speak to, and the host owns everything else.

- Host state that is **narrower than or equal to** what the flags require is preserved unchanged. A destination file at `0750` that receives a non-private executable update stays `0750`: the host has already declared a narrower audience, and GIWRI has no opinion about group and other bits.
- Host state that **contradicts** a flag is corrected on the governed bits only. The same `0750` file receiving a non-executable update becomes `0640`; receiving a private update it becomes `0700`. The correction touches only the bits the flag names.
- A flag's absence is a value, not a silence. "Not executable" clears owner-execute on a destination that has it; otherwise a stale `+x` would survive a Publish that deliberately removed it and the flag would stop meaning anything.
- Ownership is never touched. The engine has no authority to change it, and preservation-first replacement cannot carry it, so a destination owned by another identity is refused before anything is displaced rather than replaced by a node owned by the publisher.

This law has an implementation consequence the merge and force designs carry: preservation-first replacement (§15 of the state-transition document) creates a new node and renames it into place, which would lose the old node's access state. The codec therefore reads the existing state first, merges it with the flags under the rules above, and applies the result to the replacement **before** the rename. The same holds for an ACL-bearing filesystem: read, merge, re-apply.

The re-apply restores the mode onto a node whose identity is already the destination's own, because that is the only case Publish will replace. Preservation-first replacement necessarily builds a new inode owned by the publisher, so the ownership rule above is enforced *before* anything is displaced: a destination whose owner is not the publishing process is a recorded refusal, root included, and the destination is never moved. Where the destination stands under a group the publisher is not its own but does belong to, the group is set on the staged replacement before the rename — an owner handing a node it owns to a group it belongs to, which preserves the destination's group rather than exercising any authority over it — and a group the publisher cannot set is likewise a refusal taken before the displacement. A `setuid`/`setgid` bit is therefore preserved onto a node standing under the same owner and the same group it stood under before, which is what makes preserving it safe: every preserved bit names the identity it always named. Stripping the bits instead would silently disarm a `setuid` binary on every content update, a real functional regression traded for nothing. A node the destination did not already hold is built at the fresh mode instead, so no destination ever *gains* such a bit through Publish.

The V1 flag vocabulary is one bit — executable — so the arithmetic is: executable sets owner-execute and leaves group and other exactly as the host declared them; not-executable clears every execute bit, since an owner who may not execute a file above a group that may states nothing anybody meant. An existing **directory** is left as found: a tree records no flag about one. A **symbolic link** carries no access state to merge. A node this process may not read the mode of, or may not chmod, is a recorded refusal — never a `chown`.

`--merge` and `--force` remain engine-side Publish semantics. Their implementation does **not** reopen the Waking host-filesystem boundary merely because they operate on existing external nodes.

## 3. The V1 flag set and its POSIX codec

V1 has one flag, `executable`, carried as the entry kind `ExecutableFile`.

| Flag | Meaning | POSIX read | POSIX write, new node | POSIX write, existing node |
|---|---|---|---|---|
| *(none)*, `File` | ordinary content | owner-execute clear | `0644` | clear owner-execute; preserve the rest |
| `executable` | the artifact is a program | owner-execute set (`mode & 0o100`) | `0755` | set owner-execute; preserve the rest |
| `Directory` | — | — | `0755`; an existing directory is left as found | preserve |
| `Symlink` | raw target bytes | `readlink` | `symlink`, verbatim, unresolved | — (no access state) |

The read rule looks at the *owner* execute bit only, so a file executable by group or other but not by its owner reads as ordinary content; the codec is deciding what the author meant, and the owner bit is the author's. Materialize applies the same table with the read-only variants `0444`/`0555` where the covering scope denies write authority (`view_assembly.rs`), because materialization renders authority as well as intent, and authority is a scope property rather than a tree property.

Publish sets modes with `set_permissions` after creation, independent of the process `umask`. That is required by §2.1: the rendered state is a function of the flag, never of ambient host state.

## 4. The first candidate flag: `private`

The one intent V1 cannot express is *owner-only access*. A workflow that produces a private key writes it at `0600` and Publish renders it at `0644`, because the tree cannot tell a private artifact from an ordinary one. That is a security-relevant loss, and it is exactly the kind of thing an intent flag is for: "private" is something the author means, it is expressible on every operating system GIWRI intends to reach (`0600`/`0700` on POSIX; an owner-only ACL on NTFS), and it does not depend on the `umask`.

`private` is therefore the first candidate widening of the flag set, recorded in `DEFERRED.md`. It must be decided — adopted or refused — before `TREE_RECORD_SCHEMA` carries any stability promise, because under the pre-1.0 policy the layout advance is cheap now and a migration obligation later. It is not adopted by this document.

What is settled here is the standard a candidate flag must meet: it names an author's intent, not a host's state; it has a deterministic reading and a refusing-not-degrading rendering on every target operating system; and its absence is itself a meaningful value under §2.4.

## 5. Conformance

- A tree containing entries at `0600`, `0644`, `0664`, and `0640` with equal content has one `tree` digest.
- Capture of a file executable by group but not owner yields `File`, not `ExecutableFile`.
- Publish of an `ExecutableFile` yields owner-execute set on the destination regardless of the process `umask`.
- Safe Publish into an existing directory of mode `0750` leaves that directory at `0750`.
- When `--merge` or `--force` land: publishing a non-executable update over a `0750` file yields `0640`; publishing an executable update over it yields `0750`; publishing over a node the process does not own is a recorded refusal, not a `chown`.
- Materialize renders into a private Waking view rather than exposing the host path it may have been captured from.
- No Waking effect authority is represented as an arbitrary raw-host-filesystem alias; effect adapters expose only their explicitly typed process surface.
- A codec for a second operating system ships with its own reading and rendering table for the same flags, and its own refusal cases (forbidden names, case collisions, unavailable symlink authority), each tested.

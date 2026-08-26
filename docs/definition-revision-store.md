# The definition revision store (`giwri-lore`, M1)

This is the as-built guide to GIWRI's workflow-definition history store: what
`giwri-lore` actually keeps, how `giwri ritual …` talks to it, and how to read
what it tells you. It documents the M1 implementation, not a plan — for the
longer design rationale, open questions, and the vocabulary this store
implements, see [`workflow-definition-lineage.md`](workflow-definition-lineage.md).
The durable record shape is also normatively pinned in
[`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md) §17.

> **Nothing is dead. It is merely cached incorrectly.**

Necroburough's own record-keepers draw a hard line between what a body of
remains proves and who everyone agrees came back:

> **"The ledger can establish what happened to the body. It cannot make
> everyone agree on who came back."**

`giwri-lore` draws the identical line for workflow definitions. An exact
definition revision — these bytes, at this moment, from this author — is
always knowable. Whether that revision *continues* an earlier one, replaces
it, or is something new wearing an old name is a separate question, and this
store refuses to answer it by guessing.

An exact-content match is deliberately weaker still. It proves only that two
revision observations name the same authored bytes. It does not prove which
observation supplied those bytes to another author, import, or machine and
therefore does not establish historical origin or lineage.

## What this is, and is not

`giwri-lore` is the authoritative history of every Ritual definition that has
ever been registered through GIWRI: an append-only sequence of immutable
authoring events, independent of the artifacts those Rituals produced when
run.

It is **not**:

- workflow-visible artifact state (the content-addressed artifact CAS is a
  different authority, with different retention rules);
- execution provenance (what a graph instance actually did belongs to Mori's
  Index, not here);
- a reconciliation engine. Two independently authored revisions that both
  descend from one parent are recorded as siblings, permanently, and nothing
  in this crate infers which one is the "real" continuation. That is
  deliberately out of scope for M1 and remains an open question in
  `workflow-definition-lineage.md`.

## The on-disk shape

Everything the store keeps lives beneath the engine-private `.giwri/`
subtree, as three kinds of file:

```text
.giwri/lore/revisions/<revision-uuid>.json   immutable authoring events
.giwri/lore/rituals/<lineage-uuid>.json      one head pointer per tracked Ritual
.giwri/lore/snapshots/<definition-text-hex>  the exact authored bytes
```

Only one of these three is mutable: the ritual registration's `head` field.
Revision records never change once written — writing a revision that's
already stored is a harmless no-op, and writing different bytes under an
identity the store already knows is treated as store corruption, never an
update. A registration's head moves only by compare-and-set against the
revision the caller expected to find there, so two authors working from the
same parent produce sibling revisions instead of one silently overwriting the
other.

A **`DefinitionRevisionRecord`** is one immutable authoring event, keyed by an
opaque `DefinitionRevisionId` (a UUIDv7 observation identity, never a content
digest — two authors independently recording byte-identical text remain two
distinct historical facts). It carries:

- `revision` / `lineage` — its own identity, and the Ritual lineage it was
  observed against;
- `parents` — zero or more exact expected parent `DefinitionRevisionId`s;
- `binding` — `bound` or `unbound` (below);
- `origin` — how the revision came to exist: `registered`, `authored`,
  `unbound_snapshot`, or `apocryphal_import`;
- `definition_text` — the exact authored bytes of the whole root document,
  digested under the `definition-text` domain;
- `normalized_definition`, and optionally `normalized_fault_overlay` and
  `normalized_run_metadata` — the per-domain normalized content identities
  used for semantic comparison;
- `definition_schema_version` — the authored-surface schema version the
  normalization contract applied;
- `provenance_note` — free text, present only when one was supplied.

Content correspondence is not stored as a `RevisionOrigin`. It is derived by
looking up every revision carrying the same `definition_text` digest. A future
provenance record may establish an actual historical relationship, but M1 does
not manufacture one from equality.

A **`RegisteredRitual`** is the one mutable pointer: `lineage`, `name`,
`tracked_path`, and `head`. A project may track any number of Rituals; one
tracked path is registered at most once, and lookups by path always resolve
through the lineage-keyed record underneath.

Snapshots are addressed purely by the hex of their `definition-text` digest —
content-addressed, because an unbound or apocryphal revision has to preserve
the *definition itself*, not merely a digest of it. As `giwri-lore`'s crate
doc puts it: execution may proceed with unbound lineage; it should not
proceed without preserving the definition.

## Two-level divergence

Comparing a working file against its registered head is not a single
yes/no question, because the whole-document snapshot and the per-domain
normalized identities answer different things:

1. the working text digests to exactly the head's snapshot: **clean**;
2. the snapshot differs, but every normalized domain identity still matches:
   **textually diverged, semantically identical** — a comment, a reordered
   key, reflowed whitespace. There is nothing to reconcile;
3. at least one normalized domain identity differs: the store names exactly
   which domains changed (`ritual`, `fault_overlay`, `run_metadata`).

At level 3 the human summary reserves the phrase **unregistered workflow
changes** for a divergence set that includes the `ritual` domain, because that
is the only one in which the *workflow* changed. A fault-overlay or metadata
edit alone reports **registered identity changed** instead, naming the same
domains. The `--json` payload does not distinguish them: it reports
`semantically_diverged` with `diverged_domains` either way, and callers branch
on the domain list rather than on prose.

Level 3 is reported, never silently absorbed into an invented revision.
Nothing about `giwri ritual status` writes anything; it only tells you where
you stand. For an untracked path, status may report the revision observations
whose exact authored bytes match the working bytes. Those are correspondence
candidates only, never an origin claim.

## Worked walkthrough

The commands below use the actual clap surface: one positional document path,
`giwri ritual <subcommand>`, the global `--json` and `--project <dir>` flags
(project root defaults to the current directory, and must be a directory that
already exists — `ritual` never invents a project root on the way to creating
a store in it). Output shown is the one-line human summary unless `--json` is
given.

| Subcommand | What it does | Needs an existing store |
| --- | --- | --- |
| `track <path> --name <name>` | register a Ritual and record its root revision | no — creates one |
| `status <path>` | report head divergence or exact-content correspondence | yes |
| `record <path> [--expect-head <id>] [--allow-identical]` | record a new revision and move the head | yes |
| `snapshot <path> [--note <text>]` | preserve the exact working definition, unbound | yes |
| `import <path> [--new-root --name <name>] [--note <text>]` | take in a definition of incomplete provenance | no — creates one |
| `verify` | audit everything the store holds | yes |

### 1. Track

```console
$ giwri ritual track rituals/ci.toml --name ci
tracked: ci (0198f2c4-...-a1b2) at 0198f2c4-...-c3d4
```

This creates the store on first use (or adopts one already there), registers
`rituals/ci.toml` under a fresh lineage identity, and writes a root revision
with `origin: registered`, `binding: bound`, `parents: []`. `track` fully
graph-validates the document first — an invalid Ritual is never registered.

### 2. A comment edit

Edit only a comment or reflow whitespace, then:

```console
$ giwri ritual status rituals/ci.toml
tracked: ci (0198f2c4-...-a1b2) -- textually diverged, semantically identical
```

The snapshot digest changed; every normalized domain digest didn't. Nothing
to record.

### 3. A semantic edit, then record

Add a retry, reorder a Summon's inputs, anything that changes the `[ritual]`
domain:

```console
$ giwri ritual status rituals/ci.toml
tracked: ci (0198f2c4-...-a1b2) -- unregistered workflow changes: ritual

$ giwri ritual record rituals/ci.toml
recorded: 0198f2c9-...-e5f6 (1 parent(s))

$ giwri ritual status rituals/ci.toml
tracked: ci (0198f2c4-...-a1b2) -- clean
```

`record` reads the current head at call start as the default expected
parent, records a new `authored` revision with `parents: [<old head>]`, and
moves the head — a compare-and-set, not a blind append.

### 4. A stale `--expect-head`

Two authors working from the same head is the case `--expect-head` exists
for. Suppose author A recorded (as above) while author B was still holding
the *old* head:

```console
$ giwri ritual record rituals/ci.toml --expect-head 0198f2c4-...-c3d4
error: the tracked head is 0198f2c9-...-e5f6, not the expected
0198f2c4-...-c3d4; re-read the head and create a sibling revision
```

Nothing is written — the compare-and-set fails before any revision record is
even constructed, so a losing racer leaves no trace of its own attempt. B
simply retries, this time against the head the store actually has (or omits
`--expect-head`, which defaults to a fresh read):

```console
$ giwri ritual record rituals/ci.toml
recorded: 0198f2ce-...-a7b8 (1 parent(s))
```

This local store never lets two records against the same expected head both
succeed, and that holds against genuine concurrency, not merely against one
author typing twice. Every mutating operation — `track`, `record`, `snapshot`,
`import`, and record absorption — takes one operating-system advisory lock on
`.giwri/lore/mutation.lock` and holds it across its whole read-check-write
sequence, so the compare and the set cannot be separated by another process's
write. The lock is store-wide on purpose: authoring events are rare, and one
lock is far easier to be sure of than a per-lineage scheme. It lives on an open
file description, so a process that dies holding it releases it — there is no
stale lock to clean up. Read paths (`status`, `verify`, and every listing) take
no lock at all.

Genuine sibling revisions — two authoring events that legitimately
share one parent — only arise across independently-authored histories (for
example, two clones recording offline against the same head, later brought
together). Reconciling those is deliberately out of scope here; see
"Unbound lineage" below. Necro-engineering's records people have a name for
the shape of that problem when two histories converge without agreeing which
one is live: **resurrection ambiguity** — one history continues a lineage
unaware that another already treated it as settled elsewhere. `giwri-lore`
does not resolve that automatically; it keeps every sibling revision it's
shown, permanently, and reconciliation is explicitly deferred (an open
question in `workflow-definition-lineage.md`).

### 5. An unbound snapshot

Sometimes the working file was edited by hand, outside GIWRI, and you want
the exact bytes preserved without pretending you know how they relate to
history yet:

```console
$ giwri ritual snapshot rituals/ci.toml --note "raw edit, unreconciled"
snapshot: 0198f2d0-...-b9c0 (unbound) -- raw edit, unreconciled
```

This preserves the exact working definition as a new revision with
`binding: unbound` and `origin: unbound_snapshot`, `parents: []` — the head
does **not** move. `status` will still report unregistered workflow changes
against the tracked head; `snapshot` records history, it does not resolve
divergence. Unlike `record` and `track`, `snapshot` only needs to parse and
compute identity — it does not require a valid graph, because preserving what
was actually written matters more here than judging it.

### 6. Import

`import` brings in a definition with no local tracking history at all. Exact
content identity is useful here, but only for correspondence:

```console
# The exact bytes are already known to the store (e.g. copied from
# rituals/ci.toml above):
$ giwri ritual import copied/ci.toml
exact content matches 1 recorded revision(s): 0198f2c4-...-c3d4

# Genuinely unknown bytes, preserved without claiming a lineage:
$ giwri ritual import external/borrowed.toml --note "pasted from another organization"
apocryphal: 0198f2d4-...-e1f2

# Unknown provenance, but you want this project to start tracking the bytes
# as their own lineage from here on:
$ giwri ritual import external/borrowed.toml --new-root --name borrowed-ci
new root: borrowed-ci (0198f2d5-...-a3b4) at 0198f2d6-...-c5d6
```

A preservation-only import of bytes already represented in local revision
history can report those matches without manufacturing another historical
origin claim. The matches answer only "where have these exact bytes also been
observed?"

`--new-root` requires `--name` (clap enforces this before the store is ever
asked). `EstablishNewRoot` always creates a fresh local root observation. If
its bytes equal an existing revision, the two observations share content
identity but not provenance. In the M1 bare-text import path the root remains
`origin: apocryphal_import` unless some separate authoritative provenance
mechanism is introduced later.

### 7. Verify

`verify` is the only command that reads the whole store and says whether what
it holds still hangs together:

```console
$ giwri ritual verify
audited: 4 revision(s), 1 tracked Ritual(s), 3 preserved definition(s) -- sound
```

It orchestrates the same trusted storage primitives that ordinary reads and
absorption use, applied exhaustively across every namespace in the store.
Each revision record and registration is read through the same keyed reader
ordinary lookups use — proving that embedded identities agree with their
storage keys, that records decode, and that every parent and registered head
resolves to a record actually present. Each preserved definition is verified
through the same content-addressed reader, and each revision's derivable
identity claims (normalized definition, fault overlay, run metadata, schema
version) are validated through the same shared semantic validator that
`absorb_revision` calls. The snapshot namespace is walked independently so
valid unreferenced preserved definitions are accepted as residue rather than
reported as corruption. A revision-parent cycle, if representable in the file
format, is detected. A broken file does not stop the walk: an audit that gave
up at the first problem would leave the rest of the store unexamined, which is
the opposite of what it is for.

```console
$ giwri ritual verify
audited: 4 revision(s), 1 tracked Ritual(s), 2 preserved definition(s) -- 1 problem(s)
  snapshot_digest_mismatch: lore/snapshots/9f3c…: the preserved snapshot bytes are not the bytes their content digest names
```

Each problem carries the same stable machine code the equivalent command
failure would have carried, and `--json` reports the counts and the whole
problem list in the ordinary success payload. `verify` is the one command
whose *report* decides its exit code: 0 for a sound store, 1 for one with
problems, the way a linter reports lint. The audit itself succeeded either
way — what it found is the answer, not a failure to produce one. The one thing
that does fail `verify` outright is having no store to audit at all
(`store_not_initialized`).

## Unbound lineage and apocryphal imports, plainly

**Unbound** means: the exact revision is fully preserved, but its
relationship to the rest of a tracked lineage has not been reconciled.
`snapshot`'s raw edits and `import`'s provenance-incomplete preservations are
both unbound. This is not an error state and not a lesser kind of history —
it is a true statement that reconciliation hasn't happened yet. The rule
this store enforces mechanically is the same one stated in
`workflow-definition-lineage.md`:

> Execution may proceed with unbound lineage. It should not proceed without
> preserving the definition.

**Apocryphal** describes provenance, never quality or trust. A definition
`giwri ritual import` marks apocryphal may be perfectly valid, well-formed,
and executable — the word says only that this store cannot locally verify
where it came from. An exact-content match does not make an apocryphal origin
known; it only says those bytes have also been observed elsewhere in recorded
history.

Necro-engineering's own genealogical framing is useful here: an authored
revision that is preserved forever but never joins a maintained tracked
lineage is an **extinct branch** of the record, not an unresolved thread and
not a failure — permanently true, permanently un-continued, unless someone
later does the work of reconciling it. That is a different state from unbound
lineage, which is *pending* reconciliation rather than abandoned to it.

## Deliberately out of scope (for now)

- **Cross-replica reconciliation.** Two independently authored revisions that
  share a parent are both kept; nothing here decides which one is the
  accepted continuation. `absorb_revision` lets a copied record and its
  definition merge in idempotently by **revision observation identity** — a
  `LoreStore` can accept a revision record it did not itself create, as long
  as every parent it names is already known. That is categorically different
  from seeing equal bytes: the copied record carries the historical identity
  being replicated. It is still transport, not reconciliation policy. A
  copied record is not taken on trust: every identity it declares (the
  snapshot digest, each normalized domain digest, the schema version) is
  recomputed from the definition that arrived with it, and a record whose
  claims do not hold is refused rather than absorbed, because an absorbed
  forgery would go on answering every later divergence comparison with a lie.
- **Entity-lineage correspondence** (rename/split/merge of a Summon across
  revisions) is not recorded by this store at all yet. This crate only knows
  whole-document revision identity and lineage.
- **CLI vocabulary for binding an unbound sequence back into established
  lineage** is intentionally unsettled — `workflow-definition-lineage.md`
  lists it as an open question, and nothing in this guide should be read as
  answering it early.
- **Physical reclamation.** This store never deletes or rewrites what it has
  recorded; that is a different authority, entirely out of `giwri-lore`'s
  reach by design.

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
digest — two authors independently committing byte-identical text remain two
distinct historical facts). It carries:

- `revision` / `lineage` — its own identity, and the Ritual lineage it was
  observed against;
- `parents` — zero or more exact expected parent `DefinitionRevisionId`s;
- `binding` — `bound` or `unbound` (below);
- `origin` — how the revision came to exist: `registered`, `authored`,
  `unbound_snapshot`, `apocryphal_import`, or `recovered(revision)`;
- `definition_text` — the exact authored bytes of the whole root document,
  digested under the `definition-text` domain;
- `normalized_definition`, and optionally `normalized_fault_overlay` and
  `normalized_run_metadata` — the per-domain normalized content identities
  used for semantic comparison;
- `definition_schema_version` — the authored-surface schema version the
  normalization contract applied;
- `provenance_note` — free text, present only when one was supplied.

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
3. at least one normalized domain identity differs: **unregistered workflow
   changes**, and the store names exactly which domains changed (`ritual`,
   `fault_overlay`, `run_metadata`).

Level 3 is reported, never silently absorbed into an invented revision.
Nothing about `giwri ritual status` writes anything; it only tells you where
you stand.

## Worked walkthrough

The commands below use the actual clap surface: one positional document path,
`giwri ritual <subcommand>`, the global `--json` and `--project <dir>` flags
(project root defaults to the current directory). Output shown is the
one-line human summary unless `--json` is given.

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
to commit.

### 3. A semantic edit, then commit

Add a retry, reorder a Summon's inputs, anything that changes the `[ritual]`
domain:

```console
$ giwri ritual status rituals/ci.toml
tracked: ci (0198f2c4-...-a1b2) -- unregistered workflow changes: ritual

$ giwri ritual commit rituals/ci.toml
committed: 0198f2c9-...-e5f6 (1 parent(s))

$ giwri ritual status rituals/ci.toml
tracked: ci (0198f2c4-...-a1b2) -- clean
```

`commit` reads the current head at call start as the default expected
parent, records a new `authored` revision with `parents: [<old head>]`, and
moves the head — a compare-and-set, not a blind append.

### 4. A stale `--expect-head`

Two authors working from the same head is the case `--expect-head` exists
for. Suppose author A committed (as above) while author B was still holding
the *old* head:

```console
$ giwri ritual commit rituals/ci.toml --expect-head 0198f2c4-...-c3d4
error: the tracked head is 0198f2c9-...-e5f6, not the expected
0198f2c4-...-c3d4; re-read the head and create a sibling revision
```

Nothing is written — the compare-and-set fails before any revision record is
even constructed, so a losing racer leaves no trace of its own attempt. B
simply retries, this time against the head the store actually has (or omits
`--expect-head`, which defaults to a fresh read):

```console
$ giwri ritual commit rituals/ci.toml
committed: 0198f2ce-...-a7b8 (1 parent(s))
```

This local store never lets two commits against the same expected head both
succeed. Genuine sibling revisions — two authoring events that legitimately
share one parent — only arise across independently-authored histories (for
example, two clones committing offline against the same head, later brought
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
divergence. Unlike `commit` and `track`, `snapshot` only needs to parse and
compute identity — it does not require a valid graph, because preserving what
was actually written matters more here than judging it.

### 6. Import

`import` brings in a definition with no local tracking history at all.
Exact content identity is always consulted first, whatever plan you asked
for — transport is not provenance:

```console
# The exact bytes are already known to the store (e.g. copied from
# rituals/ci.toml above):
$ giwri ritual import copied/ci.toml
recovered origin: 0198f2c4-...-c3d4

# Genuinely unknown bytes, preserved without claiming a lineage:
$ giwri ritual import external/borrowed.toml --note "pasted from another organization"
apocryphal: 0198f2d4-...-e1f2

# Genuinely unknown bytes, but you want this project to start tracking
# them as their own lineage from here on:
$ giwri ritual import external/borrowed.toml --new-root --name borrowed-ci
new root: borrowed-ci (0198f2d5-...-a3b4) at 0198f2d6-...-c5d6
```

`--new-root` requires `--name` (clap enforces this before the store is ever
asked). If the exact content is already known, `EstablishNewRoot` still
succeeds, but the new root's `origin` is `recovered(<known revision>)`
rather than `apocryphal_import` — recovered origin is evidence attached to
the new root, not an attachment to the *old* lineage; the two lineages stay
distinct.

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
where it came from. Necro-engineering's own genealogical framing is useful
here: an authored revision that is preserved forever but never joins a
maintained tracked lineage is an **extinct branch** of the record, not an
unresolved thread and not a failure — permanently true, permanently
un-continued, unless someone later does the work of reconciling it. That is
a different state from unbound lineage, which is *pending* reconciliation
rather than abandoned to it.

## Deliberately out of scope (for now)

- **Cross-replica reconciliation.** Two independently authored revisions that
  share a parent are both kept; nothing here decides which one is the
  accepted continuation. `absorb_revision` lets a copied record and its
  definition merge in idempotently by identity — a `LoreStore` can accept a
  revision record it did not itself create, as long as every parent it names
  is already known — but that is transport, not reconciliation policy.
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

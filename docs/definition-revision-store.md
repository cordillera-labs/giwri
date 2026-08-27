# The Ritual history facade (`giwri-lore`)

This is the as-built guide to GIWRI's workflow-definition history: what
`giwri-lore` records, how `giwri ritual …` talks to it, and how to read what it
tells you. It documents the M2 implementation. For the accepted vocabulary see
[`history-identity-vocabulary.md`](history-identity-vocabulary.md); for the
authority laws it implements see
[`bloodline-advancement-semantics.md`](bloodline-advancement-semantics.md) and
[`ritual-revision-tethering-semantics.md`](ritual-revision-tethering-semantics.md);
for the storage boundary see
[`history-persistence-freeze-reconciliation.md`](history-persistence-freeze-reconciliation.md).

> **Nothing is dead. It is merely cached incorrectly.**

Necroburough's own record-keepers draw a hard line between what a body of
remains proves and who everyone agrees came back:

> **"The ledger can establish what happened to the body. It cannot make
> everyone agree on who came back."**

`giwri-lore` draws the identical line for workflow definitions. An exact
RitualRevision — these bytes, at this moment, from this author — is always
knowable. Whether that revision *continues* an earlier one, replaces it, or is
something new wearing an old name is a separate question, and the model refuses
to answer it by guessing.

An exact-content match is deliberately weaker still. It proves only that two
revision observations name the same authored bytes. It does not prove which
observation supplied those bytes to another author, import, or machine, and
therefore does not establish historical origin or ancestry.

## What this is, and is not

`giwri-lore` is the Ritual-facing view of workflow-definition history. It keeps
nothing of its own: every durable fact it records is a `giwri-history` authority
record, and every one of those is an ordinary canonical value in the one logical
CAS, named by a `RecordId` the one `RecordRegistry` admits.

```text
LoreStore          track, status, record, snapshot, import, verify, migrate
      |
      v
giwri-history      Grimoire, RitualRevision, TetherResolution,
                   Bloodline, BloodlineAdvance, GrimoireDerivation
      |
      v
RecordRegistry     RecordId -> ContentDigest, transactionally
      |
      v
ContentStore       all immutable content, including record bodies and the
                   exact authored definition bytes
```

It is **not**:

- workflow-visible artifact state (that content shares the same CAS but is a
  different authority, with different retention rules);
- execution provenance (what a graph instance actually did belongs to Mori's
  Index, not here);
- a reconciliation engine. Two independently authored revisions that both
  descend from one parent are recorded as siblings, permanently, and nothing
  here infers which one is the "real" continuation. Divergent selection is
  *representable* rather than resolved.

## Where a project says which history it consumes

A Grimoire is a portable historical entity. It floats across projects: a project
**consumes** one and never owns its identity. The binding is therefore ordinary
`giwri.toml` configuration rather than a history-authority record:

```toml
[ritual.ci]
path = "rituals/ci.toml"
grimoire = "grimoire:0198f2c4-…"
default_bloodline = "bloodline:0198f2c4-…"
```

The IDs are the durable references; the alias and any Bloodline name are display
affordances that carry no identity. `default_bloodline` is optional: a project
may consume a Grimoire for inspection without maintaining a continuation through
it, in which case `snapshot` still works and `record` and `status` say plainly
that there is no continuation to use.

One document is bound at most once — two aliases claiming one file would make
every path-addressed command ambiguous, and the parser refuses it.

`ritual track` **reports** the stanza to add rather than writing it. The
alternative would be for a history command to rewrite the author's own
configuration file, discarding its comments and formatting to save a paste.

## What replaced the head pointer

The M1 store kept one mutable `head` per tracked Ritual and moved it by
compare-and-set under a store-wide advisory lock. Both are gone.

Selection is now **derived** from immutable `BloodlineAdvance` observations, each
recording the exact frontier it observed. An advance is superseded only by an
advance that explicitly observed it — never by one that merely arrived later or
carries a larger UUID. A named Bloodline therefore resolves to one of three
states, and two of them are valid preserved history rather than errors:

```text
Unselected     the Bloodline exists and has recorded no selection
Scion R        one maximal advance, and therefore one revision
Rival {R, R'}  several rival maximal advances after convergence
```

There is no writer that could win a race, so there is nothing to serialize. The
one place atomicity is genuinely required — a Grimoire and its affirmative Root
— is a registry transaction, so ordinary creation can never finalize a rootless
Grimoire.

## Ancestry: Root, Parents, Unresolved

A RitualRevision belongs to exactly one Grimoire, and its ancestry is one of
three settled variants:

```text
Root         an affirmative claim that this revision is the Grimoire root
Parents      authored parentage, authoritative in this observation
Unresolved   the revision belongs to the Grimoire; its placement is unresolved
```

`Unresolved` carries no partial parent set, structurally — an encoded
`unresolved` ancestry naming `parents` fails closed as an unclaimed member. That
is deliberate: the open-world reading "these parents are known, but perhaps more
are missing" would weaken `Unresolved` into evidence. Later discovery of ancestry
is additive, through a `TetherResolution`, and never rewrites the original
observation.

An untethered revision cannot participate in a Bloodline. It remains valid
preserved history that may be inspected, compared, and reconciled; what it lacks
is the authoritative ancestry needed for maintained continuation.

## Two-level divergence

Comparing a working file against the revision its Bloodline selects is not a
single yes/no question, because the whole-document snapshot and the per-domain
normalized identities answer different things:

1. the working text digests to exactly the Scion's snapshot: **clean**;
2. the snapshot differs, but every normalized domain identity still matches:
   **textually diverged, semantically identical** — a comment, a reordered key,
   reflowed whitespace. There is nothing to reconcile;
3. at least one normalized domain identity differs: the model names exactly
   which domains changed (`ritual`, `fault_overlay`, `run_metadata`).

At level 3 the human summary reserves the phrase **unrecorded workflow changes**
for a divergence set that includes the `ritual` domain, because that is the only
one in which the *workflow* changed. A fault-overlay or metadata edit alone
reports **recorded identity changed** instead, naming the same domains. The
`--json` payload does not distinguish them: it reports `semantically_diverged`
with `diverged_domains` either way, and callers branch on the domain list rather
than on prose.

Level 3 is reported, never silently absorbed into an invented revision. Nothing
about `giwri ritual status` writes anything. For an unbound path, status may
report the revision observations whose exact authored bytes match the working
bytes. Those are correspondence candidates only, never an origin claim.

## Command surface

The command spelling is deliberately transitional and is **not** frozen;
Grimoire/Bloodline-oriented spelling waits until the authority split has been
exercised. One positional document path, the global `--json` and `--project`
flags (the project root defaults to the current directory and must already
exist).

| Subcommand | What it does | Needs an existing substrate |
| --- | --- | --- |
| `track <path> --name <name>` | establish a Grimoire, its Root, a Bloodline, and its first selection; report the binding | no — creates one |
| `status <path>` | report divergence against the Scion, or content correspondence | yes |
| `record <path> [--expect-head <id>] [--allow-identical] [--accept-rival]` | record a RitualRevision and, separately, advance the Bloodline | yes |
| `snapshot <path> [--note <text>]` | preserve the exact working definition with ancestry unresolved | yes |
| `import <path> [--new-root --name <name>] [--note <text>]` | take in a definition of incomplete provenance | no — creates one |
| `migrate` | read the retired pre-M2 layout once and record an equivalent history | no — creates one |
| `verify` | verify everything the project holds | yes |

### Porcelain composes primitives; it never fuses them

Recording an immutable revision and advancing a maintained continuation are
separate authorities, and the CLI keeps them separate even while offering them as
one action.

`track` performs three finalizations: the atomic Grimoire + Root pair, then the
Bloodline, then its first selection. `record` records the revision, then attempts
the advance. Either may complete only partly, and a partial completion is a valid
history rather than corruption — so the command *says so* and exits nonzero
rather than pretending the whole thing happened or rolling back a truthful fact
to tidy the report.

### `--expect-head` and stale authoring context

`--expect-head R` states the revision the author observed as selected. It is
**not** a compare-and-set. A stale expectation does not make the newly authored
revision false, so:

- the RitualRevision is recorded either way, with its *actual* parent preserved
  rather than rewritten around whatever is selected now;
- only the selection is governed by the stale-frontier rules. By default a stale
  frontier refuses the advance and reports `stale_observed_frontier`; the
  revision stands, nothing is selected, and the command exits 1;
- `--accept-rival` proceeds from the stale frontier knowingly, creating a rival
  Scion claimant.

> **Preserve what happened; do not repair history by lying about its parentage.**

Naming a revision this Bloodline never selected is a different thing and is
refused before anything is recorded (`expected_head_mismatch`).

Once a succession has rival claimants, ordinary advancement is unavailable until
it is explicitly reconciled — a reconciliation must observe the *entire* rival
frontier it resolves, which is not a choice an ordinary authoring command may
make on the author's behalf. `record` reports `divergent_bloodline`, and `status`
says:

> **The bloodline has rival scions. Its succession must be settled before
> invocation.**

### Import

`import` brings in a definition with no locally verifiable history. Exact content
identity is useful here, but only for correspondence: a preservation-only import
of bytes already present reports those matches without manufacturing another
origin claim.

Where no trustworthy prior Grimoire identity exists, an import establishes a
*fresh* Grimoire root — which is what "the origin is not known" honestly looks
like in a model where every revision belongs to exactly one Grimoire. A bare
`import` establishes that root and no continuation: the revision is preserved
forever and continued by nothing. `--new-root --name N` additionally maintains a
continuation through it and reports a binding to declare.

Importing into an *existing, identified* Grimoire as an untethered revision is
the other branch the tethering document allows. The transitional CLI has no
spelling for naming that Grimoire, so it is not offered; `snapshot` covers the
in-project case.

**Apocryphal** describes provenance, never quality or trust. A definition marked
apocryphal may be perfectly valid, well-formed, and executable — the word says
only that this history cannot locally verify where it came from.

## Verification

`verify` composes three walks and re-implements none of them:

- `giwri_store::verify` establishes that every registry admission's body is
  present and verifies under the identity that named it;
- `giwri_history::verify_history` decodes each body through the one decoder and
  assembles them through the one validator, so intra-Grimoire ancestry, root
  singularity, tether subjects, acyclicity, frontier canonicality, and
  frontier-relative selection monotonicity are all checked by the same code
  ordinary reads use;
- this crate adds the one check neither can make: that each RitualRevision's
  *derived* identity claims — its normalized digests and normalization schema —
  still recompute from the definition it names. A record whose claims do not hold
  would otherwise go on answering every later divergence comparison with a lie.

Each problem carries the same stable machine code the equivalent command failure
would have carried, and `--json` reports the counts and the whole problem list in
the ordinary success payload. `verify` is the one command whose *report* decides
its exit code: 0 for a sound project, 1 for one with problems, the way a linter
reports lint. The audit itself succeeded either way — what it found is the
answer, not a failure to produce one.

## Migrating a pre-M2 project

The retired layout was:

```text
.giwri/lore/revisions/<revision-uuid>.json   immutable authoring events
.giwri/lore/rituals/<lineage-uuid>.json      one head pointer per tracked Ritual
.giwri/lore/snapshots/<definition-text-hex>  the exact authored bytes
```

Nothing writes it any more. `giwri ritual migrate` reads it once and records an
equivalent history. Three properties make that safe:

**Identity is derived, never minted.** Copied authoritative facts must reconverge
idempotently, so two replicas migrating one retired layout must produce the same
history — same identities, same record bodies, byte for byte:

```text
lineage uuid    -> grimoire:<uuid>   and   bloodline:<uuid>
revision uuid   -> ritual_revision:<uuid>
head uuid       -> bloodline_advance:<uuid>
```

A `RecordId` is a record family plus a UUID, so reusing one UUID under two
families yields two distinct identities rather than a collision. The record
*bodies* must match too, so the observation time is recovered from the UUIDv7
that identifies the observation rather than stamped as "now", and the principal
is recorded as unknown, because it is. The retired `binding` and `origin` map as
`bound`+no parents → `Root`, `bound`+parents → `Parents`, `unbound` →
`Unresolved`; the head pointer becomes one first selection; `provenance_note`
becomes the observation's message and `origin` becomes source evidence.

**Durability is granted at import, never claimed retroactively.** The M1 store
never issued a durability barrier — it staged into a pending file and renamed —
so nothing claims the imported history was durable before now. Imported records
get their durability from the substrate at import time, through the same
Preserve-then-Record ordering every other record crosses. The recovered
timestamps date the *observation*, not its durability.

**It fails closed, and it never writes back.** The whole translation is assembled
and validated as one closure, and every derived identity claim is re-checked
against the definition that arrived with it, before any of it becomes
authoritative. A retired layout that would produce a false history admits nothing
at all. Every legacy path is opened read-only, so a failed migration leaves the
old history exactly as it found it and can simply be run again. Migrating twice
reconverges rather than duplicating.

One retired shape has no faithful expression: a revision recorded `unbound` while
naming parents. `Unresolved` carries no partial parent set by construction, and
truncating such a record's parentage would assert something the old record never
said, so the importer refuses it and names the mismatch.

## Deliberately out of scope (for now)

- **Cross-replica absorption beyond identity convergence.** Copied observations
  reconverge by identity, and a record admitted with a different body is an
  integrity failure that changes nothing. Deciding which of two divergent
  histories is the accepted continuation is not something this layer does.
- **Recording a `TetherResolution` or a `GrimoireDerivation`.** Their storage,
  validation, and derived queries exist and are exercised; no facade or CLI
  operation authors one yet.
- **Grimoire/Bloodline CLI vocabulary**, Bloodline rename, and the
  operation-message authoring surface. See `DEFERRED.md`.
- **Physical reclamation.** This layer never deletes or rewrites what it has
  recorded; that is a different authority.

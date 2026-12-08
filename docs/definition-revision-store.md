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
LoreStore          track, status, record, snapshot, import, verify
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

The bound document remains ordinary project content: its path must also be
covered by the effective `[capture].include` grant. Binding a history never
expands the project's Capture authority.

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

`grimoire` is optional too (owner, 2026-12-05). A binding with only a `path` is
**untracked**: the alias names the file and nothing else. A shipped example or a
new project has no history store, so a mandatory Grimoire could not be satisfied
there. Runs of an untracked binding are unlinked, exactly as for an unbound
path: `invoke` never opens the history store for one. `status`, `record` and
`snapshot` need a Grimoire, so they refuse an untracked binding with
`binding_untracked` and a hint to run `track`. `track` works on it as on any
path, and still only reports the stanza. A `default_bloodline` without a
`grimoire` is refused (`bloodline_without_grimoire`).

Nothing provisions a Grimoire lazily. A locally minted ID would fork history
per clone, because `track` never rewrites the configuration. A Grimoire ID
chosen in the configuration would raise the question of how independently
created Roots converge. Both are deliberately left open.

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

**Across a schema change.** A Bloodline may span an authored-schema change
(owner decision 2026-11-27, [workflow-definition-lineage.md](workflow-definition-lineage.md)).
Each revision records the normalization schema of the surface it was normalized
under, and normalized identities are schema-scoped, so a working file on
another schema than its Scion is always at level 3 in the `ritual` domain.
`status` says so: the summary adds `schema <scion> -> <working>`, and the
`--json` payload carries `schema_change: { scion, working }`, absent when the
schemas agree. Recording the file is the ordinary way across: the new revision
descends from the older-schema Scion, and nothing older is re-recorded.

That rule is general, but this build parses and normalizes exactly one
schema, `0.6.0`, for Ritual documents and `giwri.toml` alike. A working file
on any other `giwri_schema` is refused with `unsupported_schema_version`
before any comparison, and a recorded revision on any other normalization
schema fails `verify` (below).

Level 3 is reported, never silently absorbed into an invented revision. Nothing
about `giwri ritual status` writes anything. For an unbound path,
`giwri ritual status` may
report the revision observations whose exact authored bytes match the working
bytes. Those are correspondence candidates only, never an origin claim.

## Command surface

The `ritual` mutation-command spelling is deliberately transitional and is
**not** frozen; a later renaming decision is separate from the implemented
read-only workflow-history query nouns below. Document-taking commands use one
positional path, with global `--json` and `--project` flags (the project root
defaults to the current directory and must already exist).

| Subcommand | What it does | Needs an existing substrate |
| --- | --- | --- |
| `track <path> --name <name>` | establish a Grimoire, its Root, a Bloodline, and its first selection; report the binding | no — creates one |
| `status <path>` | report divergence against the Scion, or content correspondence for an unbound path; refuses an untracked binding | yes |
| `record <path> [--expect-head <id>] [--allow-identical] [--accept-rival]` | record a RitualRevision and, separately, advance the Bloodline; refuses an untracked binding | yes |
| `snapshot <path> [--note <text>]` | preserve the exact working definition with ancestry unresolved; refuses an untracked binding | yes |
| `import <path> [--new-root --name <name>] [--note <text>]` | take in a definition of incomplete provenance | no — creates one |
| `verify` | verify everything the project holds | yes |

What `track` and `record` validate depends on the document
([`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md)):

- A **plain Ritual**, and an imported Ritual that **fills an Alcove**, are
  validated on their own; a fill runs standalone with its contract inputs
  read from its `standalone` sources.
- A **parent whose binding fills its Alcoves** (`fill` in `giwri.toml`) is
  validated composed with those fills, read from their bound paths.
- A **parent with no fill bound**, as in a shared parent's own repository,
  passes only its parent-local checks: the grammar, its Alcove references,
  its acknowledgements and Alcove input bindings against each contract, and
  the validator's reference checks over its own nodes, with each Alcove
  standing in as an abstract producer of its contract. The recorded revision
  claims no graph-level validity; that needs a fill, which is why `invoke`,
  `validate`, `graph` and `check` refuse such a parent with `missing_fill`.

Composition is a reference across Grimoires, never ancestry: a parent's
revision records nothing of its fills, and a fill's revision nothing of its
parents.

The three read-only workflow-history questions use typed record IDs and no
document positional:

```text
giwri --project . why grimoire grimoire:<uuid>
giwri --project . why ritual-revision ritual_revision:<uuid>
giwri --project . why bloodline bloodline:<uuid>
```

These query the project's admitted local `HistoryClosure`, not the current
binding or Ritual file. A missing local history identity is reported as
unknown in this closure. A `RitualRevision` report keeps explicit ancestry,
authorship, source, and derivation evidence separate from content identity; a
Bloodline report preserves every advancement and its observed frontier, even
when converged replicas leave rival Scion claimants. IDs are rendered in
canonical identity order for deterministic output, never as a timeline, and
timestamps are advisory only. The actual binary exercises all three forms in
`cargo test -p giwri-cli --test why_workflow_history`.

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
  still recompute from the definition it names, on whichever surface that
  definition declares (the normalization schema is the surface's normalizer
  version, so a revision keeps verifying when the build's executed version
  moves). A record whose claims do not hold
  would otherwise go on answering every later divergence comparison with a lie.
  This build carries only the `0.6.0` normalizer, so a revision whose recorded
  normalization schema is any other version cannot be re-derived and is
  reported as a problem with the code `unsupported_normalization_schema`, naming
  the revision and its recorded schema. Verification fails closed: such a
  revision is never skipped or counted as sound (owner decision 2026-11-27).
  An explicit, recorded migration of an older revision to a newer schema, as
  a new revision linked to the original and never a rewrite of it, is future
  work recorded in `DEFERRED.md`.

Each problem carries the same stable machine code the equivalent command failure
would have carried, and `--json` reports the counts and the whole problem list in
the ordinary success payload. `verify` is the one command whose *report* decides
its exit code: 0 for a sound project, 1 for one with problems, the way a linter
reports lint. The audit itself succeeded either way — what it found is the
answer, not a failure to produce one.

## The pre-M2 layout

`.giwri/lore/{revisions,rituals,snapshots}` was the transitional Milestone-1
JSON layout for definition history. Nothing has written it since M2 slice S7.
The one-way importer that once read it (`giwri ritual migrate`) is deleted by
owner decision on 2026-09-09, recorded in
`agent-plans/2026-09-09-project-identity.md`: no data in that layout mattered,
so the path closed rather than being carried forward. A project still holding
only the pre-M2 layout has no way into this build; nothing reads it.

## Deliberately out of scope (for now)

- **Cross-replica absorption beyond identity convergence.** Copied observations
  reconverge by identity, and a record admitted with a different body is an
  integrity failure that changes nothing. Deciding which of two divergent
  histories is the accepted continuation is not something this layer does.
- **Recording a `TetherResolution` or a `GrimoireDerivation`.** Their storage,
  validation, and derived queries exist and are exercised; no facade or CLI
  operation authors one yet.
- **Mutation-command renaming**, Bloodline rename, and the operation-message
  authoring surface. The read-only `why grimoire`, `why ritual-revision`, and
  `why bloodline` query nouns are implemented; see
  [`history-identity-vocabulary.md`](history-identity-vocabulary.md) for their
  deliberately narrow naming decision and `DEFERRED.md` for the remaining
  authoring surface.
- **Physical reclamation.** This layer never deletes or rewrites what it has
  recorded; that is a different authority.

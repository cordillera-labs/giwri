# Bloodline advancement semantics

**Status:** accepted architecture companion as of 2026-08-26. Exact CLI spelling, persisted record field names, actor/time schema, and implementation layout remain subject to their own freezes.

This document defines how a named Bloodline advances through one Grimoire's immutable RitualRevision graph. It extends the accepted history vocabulary in `history-identity-vocabulary.md` and preserves the existing separation among Capture, Record, Advance, and Publish.

The central laws are:

> **Advance is an immutable selection event against an exact observed Bloodline frontier.**

> **RitualRevision ancestry records authoring derivation. Bloodline advancement ancestry records selection causality. Neither may be inferred from the other.**

> **Tethering may make new revisions eligible for Bloodline selection, but it never advances a Bloodline or moves a Scion by itself.**

> **The happy-path CLI may infer ancestry only from trustworthy authoring context that proves the relationship. If that context is absent or stale, the CLI must surface the missing choice rather than invent ancestry.**

> **Ordinary Bloodline advancement is ancestry-monotonic. Divergent succession requires explicit reconciliation.**

---

## 1. Advance is a boundary operation

GIWRI uses explicit boundary operations when moving among mutable external state, immutable recorded state, and maintained historical selection.

Conceptually:

```text
Capture
external mutable state
    -> observe and canonicalize
immutable value
    -> Preserve
record Capture fact

Advance
immutable RitualRevision
    -> select against observed Bloodline frontier
named maintained history
    -> record advancement fact

Publish
immutable value
    -> apply against observed external pre-state
external mutable state
    -> record effect/result
```

Capture, Advance, and Publish are not the same operation, but they share a discipline: authority is established against explicitly observed state rather than against an ambient notion of what is "current" later.

Advance therefore does not mutate a single last-writer-wins Scion pointer. It records a durable selection fact from which the Bloodline's current selection frontier is derived.

---

## 2. RitualRevision ancestry and Bloodline ancestry are different facts

Authoring history and selection history answer different questions.

```text
RitualRevision ancestry
    What authored revision(s) was this definition derived from?

Bloodline advancement ancestry
    What Bloodline selection frontier did this selection observe?
```

A future persisted shape may resemble:

```text
RitualRevision R43
    grimoire = G
    parents = [R42]

BloodlineAdvance A18
    bloodline = B
    target = R43
    observed_frontier = [A17]
```

The exact type names and field layout remain schema work. The semantic distinction is frozen.

A RitualRevision parent edge is historical authoring ancestry and, by the strict Grimoire rule, never crosses a Grimoire boundary. A Bloodline advancement edge is selection causality within one named Bloodline. One relation must never be synthesized from the other.

---

## 3. Working-authoring context makes the ordinary CLI path safe

The ordinary editing path should be convenient without guessing ancestry.

When GIWRI materializes or otherwise establishes a working Ritual from known history, engine-private authoring context should retain enough information to prove both relevant bases:

```text
WorkingRitualContext
    grimoire = G
    based_on_revision = R42
    bloodline = stable
    observed_frontier = [A17]
```

This is a semantic requirement, not a frozen persisted record name.

A normal edit can then produce:

```text
R43.parents = [R42]

A18
    target = R43
    observed_frontier = [A17]
```

The CLI may infer those facts because it has trustworthy context establishing them. It must not instead read whichever Scion happens to be current at command time and silently rewrite the author's ancestry around that later state.

---

## 4. A convenience action may compose Record and Advance

Recording a RitualRevision and advancing a Bloodline remain distinct authorities, but the user-facing CLI may compose them on the happy path.

Conceptually:

```text
Preserve authored content
    -> Record RitualRevision
    -> Record Bloodline advancement
```

This is analogous to Capture composing preservation and observation recording without collapsing those semantic roles.

If the RitualRevision is successfully recorded but Bloodline advancement cannot proceed, the recorded revision remains valid history. Failure or refusal to advance must never erase a truthful authoring observation merely to preserve a cleaner selection history.

The CLI should therefore support both:

- recording a revision without advancing a Bloodline; and
- advancing an already-recorded RitualRevision when the ancestry requirements are satisfied.

Exact command names remain deliberately unfrozen.

---

## 5. Tethering may enable a separate Bloodline disposition

An ancestry tether is not a Bloodline operation. Its only authority is to establish previously unresolved RitualRevision ancestry according to `ritual-revision-tethering-semantics.md`.

A successful tether may nevertheless change which RitualRevisions are eligible targets for Bloodline operations. When a previously untethered component becomes root-connected beneath a revision that participates in one or more Bloodlines, GIWRI should inspect the resulting graph and surface the meaningful selection choices rather than silently adopting the component into those Bloodlines.

For a simple continuation:

```text
Bloodline "stable" -> Scion R3

R1 -> R2 -> R3 -> D4 -> D5
```

newly tethered `D4` and `D5` may become valid advancement targets. The legitimate choices include leaving `stable` at `R3` or explicitly advancing it to an eligible descendant.

If the newly tethered component branches:

```text
           D5
          /
R3 -> D4
          \
           D6
```

GIWRI must not guess which branch tip should become the Scion. The exact eligible candidates should be surfaced for explicit selection.

If the tether attaches a component beneath an older revision in a Bloodline whose current Scion has already advanced elsewhere, the component may represent a divergent maintained continuation. Leaving the existing Bloodline unchanged remains valid. An explicit attempt to select the new branch is governed by the normal stale-frontier/rival-Scion rules below, and creating a separate Bloodline may also be appropriate.

A revision may be relevant to several Bloodlines. Each Bloodline disposition is a separate selection authority; tethering does not cause a component to inherit every Bloodline that passes through its attachment point.

The command-line interaction may compose these operations ergonomically while retaining their durable separation:

```text
record tether
    -> discover affected Bloodline choices
    -> optionally record one or more explicit Bloodline Advances
```

Interactive mode may present selectors for those choices. Machine-readable or otherwise non-interactive operation should expose the available explicit follow-up actions, with enough structured information to select or construct a complete valid invocation, but must not choose automatically.

If the post-tether interaction is declined, cancelled, exited, fails, or reaches non-interactive completion without an explicit Bloodline selection, **no Bloodline advancement observation is recorded and every Scion remains unchanged**. The already-recorded tether remains truthful history and is not rolled back. If a follow-up Advance is attempted but fails to record, that failure likewise does not undo the tether.

This is the same authority-separation principle as Record followed by Advance: a newly established historical fact can survive without any corresponding maintained-history selection.

---

## 6. Stale authoring context preserves what actually happened

Suppose a working Ritual was based on:

```text
Bloodline stable
    A17 -> R42
```

and the author's durable context says:

```text
based_on_revision = R42
observed_frontier = [A17]
```

While that work is in progress, another authority advances the Bloodline:

```text
A18 -> R44
```

When the original author finishes, GIWRI must not pretend the work descended from R44 merely because R44 is now selected.

The truthful authoring record is still:

```text
R45.parents = [R42]
```

and the intended selection ancestry is still against the frontier the author observed:

```text
observed_frontier = [A17]
target = R45
```

If GIWRI already knows that the observed frontier is stale, the CLI should explain the consequence before recording a new selection claim. The safe choices include:

- record R45 without advancing the Bloodline;
- explicitly proceed from the stale observed frontier, knowingly creating a rival Scion claimant;
- reconcile against the newer history first and record a revision with truthful reconciled authoring ancestry;
- create another Bloodline from the appropriate revision.

GIWRI must not offer ancestry rewriting as a convenience substitute for actual reconciliation.

> **Preserve what happened; do not repair history by lying about its parentage.**

---

## 7. Ordinary advancement is ancestry-monotonic

For a resolved Bloodline with one Scion, ordinary advancement continues that maintained line.

If Bloodline B resolves to R10, an ordinary advancement may nominate R10 itself where idempotent behavior is useful, or an intra-Grimoire descendant of R10.

It must not ordinarily move the Bloodline sideways to an unrelated sibling or backward to an ancestor merely because that revision exists.

If a user wants to maintain a different sibling independently, that is a new Bloodline. If a user wants old semantics again, a new descendant may carry semantic content equivalent to an older revision while preserving truthful ancestry.

This keeps Bloodline meaningful as maintained continuation rather than as an arbitrary movable label.

---

## 8. Concurrent advancement creates rival Scion claimants

Two legitimate advances from the same observed frontier do not overwrite one another.

```text
A17 -> R42

A18 -> R44
A19 -> R45
```

After convergence:

```text
Bloodline stable
    rival Scion claimants = {R44, R45}
```

This is valid divergent authority state, not corruption.

A named Bloodline in this state does not resolve to one RitualRevision for ordinary invocation. The canonical explanation is:

> **The bloodline has rival scions. Its succession must be settled before invocation.**

More playful duel/heir/throne language belongs to optional lore or porcelain, not persisted semantics.

---

## 9. Reconciliation observes the full rival frontier

Once a Bloodline has rival Scion claimants, ordinary advancement is unavailable until the succession is explicitly reconciled.

A reconciliation selection must observe the entire current rival frontier it resolves.

It may either select one existing claimant:

```text
A20
    observed_frontier = [A18, A19]
    target = R44
```

or select a newly recorded intra-Grimoire reconciliation revision:

```text
R46.parents = [R44, R45]

A20
    observed_frontier = [A18, A19]
    target = R46
```

The advancement layer does not claim that R46 is a textual merge. Its RitualRevision parentage records authoring derivation; the advancement record says only that the disputed Bloodline frontier was explicitly resolved in favor of R46.

---

## 10. CLI ancestry affordances

The user-facing surface should follow one rule:

> **Infer only from durable context that proves the relationship; otherwise require or surface the relationship explicitly.**

Expected behavior by situation:

| Situation | RitualRevision ancestry | Bloodline frontier |
| --- | --- | --- |
| Working Ritual established from known Scion | infer exact base revision | infer frontier captured with authoring context |
| Advance an already-recorded descendant | already recorded | current resolved frontier observed by the advance action |
| Raw or untracked edited file | do not infer | none until explicitly associated |
| Newly tethered simple descendant | ancestry established by separate tether authority | offer explicit Advance or leave Bloodline unchanged |
| Newly tethered branch with several eligible tips | ancestry established by separate tether authority | surface exact candidates; do not guess a Scion |
| Newly tethered divergence below historical Bloodline revision | ancestry established by separate tether authority | leave unchanged, explicitly create divergence under stale-frontier rules, or create another Bloodline |
| Known stale working context | preserve actual old parent | preserve old observed frontier; surface divergence consequence |
| Divergent Bloodline reconciliation | supplied by the actual revision/reconciliation operation | require the full rival frontier |
| New Bloodline from existing revision | no new revision required | create a new Bloodline selection root at that revision |
| New Grimoire from existing revision | new Grimoire root has no cross-Grimoire parent | separate fork/derivation provenance, not Bloodline ancestry |

The current `giwri ritual {track,status,record,snapshot,import,verify}` surface remains transitional and is not frozen by this document.

---

## 11. Difference from optimistic external mutation

Advance and Publish both act against observed pre-state, but stale state has different consequences.

For external mutable publication, a stale expected pre-state normally means the destination should not be overwritten without reconciliation.

For Bloodline history, a stale observed frontier does not make the newly authored RitualRevision false. It may represent legitimate concurrent history. Therefore:

```text
known stale external pre-state
    -> Publish normally refuses or reconciles

known stale Bloodline frontier
    -> RitualRevision remains valid
    -> selection requires explicit acknowledgement/reconciliation
    -> proceeding may create rival Scion claimants
```

This is intentional. GIWRI preserves decentralized historical disagreement rather than collapsing it with last-writer-wins behavior.

---

## 12. Schema boundary

The following semantics are accepted and should guide the history-model implementation:

- Bloodline advancement is represented by immutable selection events, not one mutable Scion field;
- each advancement records the exact Bloodline and exact observed selection frontier;
- advancement targets an exact RitualRevision in the same Grimoire;
- RitualRevision ancestry and advancement ancestry are independent relations;
- tethering may make revisions eligible for selection but never records selection authority implicitly;
- post-tether Bloodline disposition is optional and separate from the tether authority;
- failure, cancellation, exit, or non-interactive omission of post-tether disposition leaves Bloodline history and Scions unchanged while preserving the recorded tether;
- branching newly tethered history requires explicit target selection rather than inferred Scion choice;
- several affected Bloodlines are handled independently;
- ordinary advancement is ancestry-monotonic;
- concurrent advancement may create a representable rival-Scion frontier;
- divergent named Bloodlines fail closed for ordinary invocation until reconciliation;
- reconciliation observes the entire rival frontier it resolves;
- truthful RitualRevision recording survives a failed or refused advancement;
- trustworthy authoring context may drive safe CLI inference, while missing or stale context must be surfaced rather than guessed.

Still open are the exact `BloodlineAdvance` record name and field encoding, actor/origin and chronology fields, storage layout, command spelling, authoring-context persistence mechanics, the exact atomicity boundary of convenience commands, and the exact interactive/structured rendering of post-tether Bloodline choices.
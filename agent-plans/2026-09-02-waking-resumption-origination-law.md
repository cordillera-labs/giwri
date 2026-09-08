# Design sketch: the origination law for resuming interrupted work

**Date:** 2026-09-02
**Status:** Not Started — semantics design for a future slice; no implementation is scheduled by this document
**Scope:** Record the owner's decided law (2026-09-03) that **only the instance that initiated an in-flight operation or Waking may resume or complete it**. Every other instance treats an inherited in-flight record as abandoned-ambiguous history and, where it needs the same work done, mints a fresh operation with its own identity. This makes operation-level result rivalry (`ProviderRecoveryError::Contradictory`) structurally unrepresentable rather than merely rare, without restricting synchronization, hiding any record, or deleting anything. It also lays the identity groundwork for a future distributed-worker topology, where workers are not on the machine coordinating the Ritual and resumption affinity must be decided by recorded identity rather than local possession.

## 1. The law

1. An in-flight record (a `RuntimeResolution` without its result; a `Waking` without its `WakingResult`) may be completed only by the instance that recorded it. Completion by any other instance is refused, not raced.
2. Any instance may *see* inherited in-flight records — synchronization is unrestricted. An inherited interrupted Waking remains exactly what the effect-ambiguity semantics require it to be: visible, ambiguous, and reasoned about, because its external effects may be real. The restriction is on **resumption**, never on visibility.
3. An instance needing the work an inherited in-flight operation describes starts its **own** operation with a fresh identity. Parallel results and parallel Wakings then carry unique ids and pin their own references, which is already the ordinary shape of decentralized history; nothing at the digest or installable level ever needs reconciling.
4. `Contradictory` remains in the vocabulary as a defensive refusal for histories written before this law (or by defective writers), but a conforming engine can no longer produce it.

## 2. What this requires

- A durable **initiating-instance attribution** on in-flight records, so "mine to resume" is decided by recorded identity, not by which disk the record sits on. Reconcile with `docs/execution-identity-and-environment.md` (run identity, environment cohorts) and `docs/principal-and-invocation-provenance.md` before inventing a new identifier; the future distributed-worker case is the sizing test — a worker must recognize its own records after reconnecting.
- Recovery-path changes: inherited in-flight operations classify as abandoned-ambiguous rather than resumable; local recovery of one's own records is unchanged.
- Reconciliation of `docs/effect-ambiguity-and-retry-semantics.md` (unchanged obligations, narrowed resumption), `docs/decentralized-project-state.md`, and the provider-recovery prose in `giwri-engine`.

## 3. What was considered and declined

- **Restricting synchronization of in-flight records** — declined: for Wakings it would hide possibly-real external effects from exactly the instances that must reason about them.
- **Obliteration** (permanent deletion of records and references as if the action never happened) — **declined; the term is formally reserved in `docs/lore.md` (operational vocabulary and the Reliquarians section) precisely so nothing else can claim it.** The owner judged it a dangerous precedent with no present need: the origination law removes the motivating state without deleting anything, and post-synchronization erasure is close to incoherent in a merging system (deletion does not reach copies; convergence resurrects them; true erasure would need tombstones, which are themselves records). The only foreseen circumstance that could reopen the question is an extremely long-lived Ritual where even tombstone-scale storage of trivial history is itself the cost — if that ever becomes real, it arrives as its own explicitly owner-approved design with a pre-synchronization boundary, and it stays banned from workflow reach in line with the lore's reclamation-authority rules.

## 4. Relation to existing work

`agent-plans/2026-09-02-provider-cache-reclamation.md` is unaffected: its union-over-claimants eligibility already treats rivalry as irrelevant, and under this law that arm simply becomes belt-and-suspenders for pre-law history.

## 5. Checklist

This sketch is not an implementation plan. Before implementation, expand into a dated plan with red-first tests per CLAUDE.md; the first slice must settle the initiating-instance attribution against the identity documents named in §2.
- [ ] Expand into an implementation plan when scheduled. _(not scheduled)_

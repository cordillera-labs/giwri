# Plan: Train-top wave 2 — anchoring and CLI confirmation findings

**Date:** 2026-09-04
**Status:** Complete
**Scope:** Close the second wave of confirmed review findings at the top of the
six-PR boundary train. The wave has one shape and several small neighbours. The
shape is *project identity*: every command that touches engine state resolves
the project by pathname more than once — resolution, configuration, substrate,
cache, history, reclamation, publication — and a component renamed between any
two of those resolutions makes the stages describe different directories. The
anchor already exists and already carries the descriptor; this wave makes the
anchor the thing that is *carried*, so a pathname is resolved once per
invocation rather than once per stage. The neighbours are an execution seam that
can run a program the observed project supplied, a recovery projection that
skips full body validation, two containment predicates that admit more than
their contract, a durable record that can carry unconstrained text, and the
documentation and deferral records the wave owes.

**Consumes:** the descriptor-anchored walk, `ProjectAnchor`,
`EnginePrivateLocation`, and `AnchoredDirectory::{open,create}_engine_private_beneath`
landed by wave 1 and the PR #64/#65 train.
**Unblocks:** a train top whose confirmation rounds no longer re-raise the
pathname-substitution family.
**Does not implement:** least-authority network policy (BSA-S1, deferred), a
shared definition-layer capture relation (DAC-M1, deferred), the duplication and
coverage tooling findings, the Nix attestation family, or the reclamation lock
family — those belong to other waves of this train.

## 1. Tests first (red)

- [x] `git_provenance`: a `PATH` whose first component is `.` (and one that is
      empty) with an executable named `git` sitting in the observed project must
      not be executed — the observation resolves the trusted absolute program or
      reports no provenance.
- [x] `git_provenance`: an absolute program pathname passes resolution through
      unchanged, and a relative one that is not a bare name is refused.
- [x] `capture_refinement`: grant `include = ["a/b"]`, source `a`, selection
      include `a` is `IncludeOutsideGrant`; the existing `a/c` case and the
      source-above-grant acceptance both stay.
- [x] `scheduler::traverse`: a Ritual with a selected ordinary branch and an
      unselected Gather branch traverses; selecting the Gather branch still
      refuses with `UndecidableProducer`.
- [x] `instance_recovery`: a `WakingResult` body that projects but does not
      validate (an unknown member) surfaces as `RecoveryFailure::Undecodable`.
- [x] `terminal`: the canonical `WakingResult` detail of a `SecretUnresolved`
      pre-launch failure carries only the declared reference and a closed reason
      keyword, whatever free diagnostic the live value also carries.
- [x] `project_resolution`: the marker is validated through the held descriptor —
      an explicit root that is not a directory, and one that is a directory with
      no marker, keep their existing machine codes.
- [x] `content_substrate` / `capture_command` / `awaken_command` /
      `why_execution_command` / `reclaim_command`: each anchored entry point
      opens engine-private state beneath the held descriptor, and each retained
      path-based wrapper still behaves as before.

## 2. The invocation's trusted Git program (IPH-S1)

- [x] Resolve the program to an absolute trusted pathname in the parent before
      any child is spawned, searching only absolute `PATH` components; pass an
      already-absolute program through unchanged.
- [x] Hand the resolved absolute pathname to every question — version,
      hash-object, status, symbolic-ref, rev-parse.
- [x] State back to the child a `PATH` filtered to its absolute components.

## 3. The anchored resolution (AUTH-S1)

- [x] Open the `ProjectAnchor` first and validate `giwri.toml` through it.
- [x] Add the anchored resolution entry point; keep the pathname-returning form
      for the surfaces that only display a root.
- [x] Thread the anchor from dispatch into every command that opens engine state.

## 4. The anchored engine-private seams (BSE-F1/M2, CRDI-S1/S2/F1, CDP-S1/F1, CAP-F1, BSA-F1)

- [x] Give `ProjectAnchor` a descriptor-relative pathname for the stages that
      can take nothing but a path.
- [x] Anchored content substrate; the path-based form opens an anchor once and
      delegates.
- [x] Anchored materialization cache and provider cache root.
- [x] Anchored recorded-history read.
- [x] Anchored reclamation flow.
- [x] The boundary Publish destination: confirm the held anchor immediately
      around the crossing, and say why the recorded destination stays the
      operator's own pathname.

## 5. Containment and validation (AGDM-M1, BND-F1, BSE-S1)

- [x] Selection includes are accepted only when the grant covers them.
- [x] The undecidable-producer refusal is restricted to the selected reachable
      closure.
- [x] Recovery validates each `WakingResult` body before projecting it.

## 6. The durable pre-launch detail (BCAT-S1)

- [x] Constrain the durable representation to a closed reason; free diagnostics
      stay in the live value and its rendering.

## 7. Documentation, minors and deferrals

- [x] Capture coherence: the descriptor walk guarantees containment, not
      point-in-time atomicity (DAC-F1).
- [x] Reconcile the plan's contradictory feature-manifest rationale (RTP-F1).
- [x] Collapse the duplicate keyword-parsing API (BSA-M1).
- [x] Move the publication transition model into a shared module (CRDI-M1).
- [x] `DEFERRED.md`: the all-or-nothing network grant (BSA-S1).
- [x] `DEFERRED.md`: the duplicated capture boundary algebra (DAC-M1).

## 8. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh` to completion, including the coverage gate and the
      duplication ratchet. Run twice consecutively, because existing tests were
      adjusted: functions 100%, regions 99.25% (against the documented 99 floor),
      zero uncovered lines in the lcov export, duplication steady at 0.55%
      production against the 0.58% baseline.

## 9. Rejected

- **IPH-F1 (PR #65 r4, Major) — rejected.** The finding claims `git hash-object
  -t tree /dev/null` writes the empty tree into the observed repository's object
  database. It does not: `hash-object` stores only with `-w`. Measured against a
  real repository, `.git/objects` holds zero files before and zero after the
  question; the same question with `-w` writes one. It also answers with the
  object database made read-only (exit 0), and answers correctly in a
  `sha256`-format repository — which is the whole reason the name is asked of the
  repository rather than written as a constant. The module's stated non-mutation
  contract is intact, and no change was made.

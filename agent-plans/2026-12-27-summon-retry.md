# Plan: Retry a Summon after a known failure

**Date:** 2026-12-27
**Status:** Complete
**Scope:** Give a command Summon an authored retry policy, so that a failure its author calls temporary is followed by another Waking of the same Activation. The semantics are already decided and the engine already has the seam; this plan adds the authored key, the scheduling, the resume, and the reporting.
**Consumes:** `docs/state-transition-and-dataflow-semantics.md` §6, `docs/effect-ambiguity-and-retry-semantics.md` §4, `docs/control-execution-semantics.md` (Summons, Activations, Wakings, retries, and revenance), `docs/bounded-recurrence-v1-contract.md` §4.
**Unblocks:** Removing the shell retry loop from the reviewer in `examples/real-codex/implement.ritual.toml`.
**Does not implement:** Retry of a Publish or a Capture, any change to `ambiguous_retry`, exponential backoff, a Ritual-wide or Runtime-wide default, a retry budget from an invocation argument, or retry of a failed output contract.

## What is already decided

A retry is another Waking of the **same Activation**, with exactly the same resolved inputs and resource ceilings. A loop visit is a new Activation with inputs resolved again. "Retries execute again. Revenances revisit." So a retry never sees newer state, never uses exact reuse, and is not a visit in any loop.

The engine already records an attempt's ordinal and predecessor (`AttemptCoordinates`). `AttemptAuthority::AnotherPermitted` makes a failed attempt record its `WakingResult` and leave the Activation unresolved, and recovery reports that state as `AttemptObserved`. No production path uses either: every attempt is given `AttemptAuthority::Final`.

## The authored key

```toml
[ritual.summon.review]
retry = { on = { kind = "exited", exit_code = 75 }, attempts = 3, delay = "1m" }
```

- **`on`** names the temporary failures: one test, or a list of them, in the vocabulary a condition's `attempt` already uses (`exited` with its `exit_code`, `signalled`, `timed_out`, `never_launched`). It is required, so a real defect is not run several times by default.
- **`attempts`** is the total number of Wakings, 2 to 10, and is required.
- **`delay`** is the wait before each retry, in the grammar of `timeout`. Omitted, there is none.

The key belongs to command Summons only. Validation refuses exit code 0, and an exit code that one of the Summon's own outcomes claims, because that attempt resolves and can never be retried. The key is optional and enters the normalized definition only when present, so existing Rituals keep their identities and `giwri_schema` does not change.

## Behavior

1. **Settling.** A failure that `on` matches, on any attempt but the last, records its `WakingResult` alone. Every other end settles the Activation as it does today. The last attempt's failure is an ordinary `execution_failed` with its own detail, so conditions, evidence and `why` read the governing attempt as they do now. This needs a third `AttemptAuthority`, one that permits another attempt only after the named failures, because the decision is made in the transaction that records the result.
2. **Scheduling.** A waiting retry holds no worker slot, and the scheduler sleeps no longer than the earliest due retry. A failure the policy does not match settles at once.
3. **Fail-fast groups.** A member between attempts is not settled, so it does not count toward `stop-on`. A stop cancels it, whether an attempt is running or it is waiting.
4. **Resume.** An Activation in `AttemptObserved` continues at the next ordinal without repeating the delay, whose clock is not durable. An attempt with no `WakingResult` is still ambiguous, and `ambiguous_retry` alone governs it. A replay after ambiguity counts toward `attempts`.
5. **Loops.** Each visit's Activation has a fresh count.
6. **Reporting.** The overlay's Activation gains an optional attempt count, present when there was more than one. `giwri report` shows `try 2 of 3` on an unsettled step and `3 tries` on a settled one. `why activation` already lists each attempt.

## Step 1: tests first (red)

- [x] Grammar and validation: the accepted form with one test and with a list; each refused case above; `retry` on a boundary Summon; an unchanged identity for a Ritual without the key.
- [x] Engine: a matching failure records alone; an unmatched one settles; the last attempt settles; a success after a failure resolves with the later attempt as its basis.
- [x] Runs through the real scheduler: fail, fail, succeed; all attempts fail; identical input sets on every attempt while another branch moves on; the delay is observed and holds no slot; a fresh count in each loop visit.
- [x] Fail-fast: a matching failure does not stop the group; a stop during an attempt and during the delay cancels the member and starts nothing more.
- [x] Crash and resume: after a retryable `WakingResult`, before the next Waking, and during a retry with `ambiguous_retry` safe and unsafe. The resumed run makes no more attempts than the policy allows.
- [x] Reporting: the tree and the overlay for a waiting, a running and a settled step.

## Step 2: implementation

- [x] Grammar, vocabulary, normalization, validation and composition renaming.
- [x] The third attempt authority and its settlement.
- [x] Scheduling, group arbitration and resume.
- [x] The overlay's attempt count and the report.

## Step 3: use it

- [x] The reviewers in `examples/real-codex/implement.ritual.toml` exit 75 when the model fails to answer and declare `retry`. The Claude writer keeps its own loop: it continues its session after an error, and a retry starts again from the same inputs by definition.
- [x] Update `docs/authored-surface-schema.md`, the two `docs/bounded-recurrence-v1-contract.md` and `docs/effect-ambiguity-and-retry-semantics.md` passages that speak of an ordinary retry policy, and `docs/cli-presentation-and-machine-contract.md`.

## Step 4: validation

- [x] Formatting, pedantic Clippy, the rules check, the full workspace tests, `scripts/dylint.sh`, `scripts/portable-check.sh`, and the example suite with `GIWRI_GRAPH_TESTS=1`.
- [x] The implement Ritual in the real sandbox with a stand-in model: a reviewer that exits 75 and then answers, and one that never answers.

The coverage gate runs in CI, which must pass before this merges.

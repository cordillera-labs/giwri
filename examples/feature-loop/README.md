# feature-loop

A design-and-implement loop on the consumer-declared (`0.6.0`) surface, with
every decision made by a gate. It is the feature loop of the
[consumer-declared admission plan](../../agent-plans/2026-11-07-consumer-declared-admission.md)
(§2.3), with shell commands standing in for the agents and scripted so that
one feature round plays out the same way every time.

| Question | Answered by | Consumed by |
| --- | --- | --- |
| Is the plan ready? | `plan_check` | `plan`'s `again` (`revise`); `implement`'s visit 1 (`ready`) |
| Do the tests pass? | `test_shards`: three suites in one fail-fast group | `split` (`pass`); `implement`'s `again` (`fail`) |
| Does one group of files look right? | `code_review`, run once per group `split` finds | the `code_review_results` Gather |
| Did every review approve? | `code_review_results`, a Gather with count outcomes | `review` (`approved`); `implement`'s `again` (`changes`) |
| Is the feature acceptable? | `review` | `deliver` (`accept`); `prep`'s `again` (`revise`) |

Three loops nest: `prep` is one feature round per visit, and in each round
`plan` and then `implement` loop with their own budgets. When the outer
`review` asks for another round, `prep` runs again with the review's feedback
as its state, and both inner loops restart at visit 1 with fresh budgets and
no previous-visit inputs.

The code reviews **fan out**. `split` writes a collection with one element per
group of files, the `code_reviews` Expansion runs the `code_review` template
once per element, and the `code_review_results` Gather waits for all of them.
The outer `review`, and the next `implement` visit, read the whole population
as one directory: an `index.json` with every review's key and outcome, and a
numbered folder per review with its notes.

The Gather counts the reviews that object. If `split` finds no groups, nothing
objects, so `code_review_results` is `approved` and the round goes on to
`review` instead of asking `implement` for changes nobody requested.

## Running it

From this directory, with the installed `giwri` and the normal sandbox:

```sh
giwri --json invoke ritual.toml --unlinked
```

The payloads are shell, so the Runtime names `busybox`. The first run pulls
it from `docker.io` and caches it under `.giwri/`; later runs reuse it.

With the defaults, one feature round runs:

| Event | What runs |
| --- | --- |
| Feature round 1 | `prep#1` |
| Planning | `plan#1` (no notes) → `plan_check: revise` → `plan#2` (receives `plan#1`'s notes) → `plan_check: ready` |
| Attempt 1 | The integration suite fails; fail-fast stops the group, and `test_shards: fail` |
| Attempt 2 | Receives attempt 1's suite reports. All suites pass; the review of `core` asks for changes, so `code_review_results: changes` |
| Attempt 3 | Receives attempt 2's reports and reviews. Suites pass, and both reviews approve, so `code_review_results: approved` |
| Outer review | `review: accept` → `deliver`, the run's one `success` leaf |

Which suites attempt 1 runs before the stop depends on completion order; what
is admitted next does not.

Other runs:

```sh
# A second feature round: `prep#2` receives round 1's feedback, and
# `prep#2/plan#1` starts again with no notes and a fresh budget.
giwri --json invoke ritual.toml --argument accept_round=2 --unlinked

# Implementation runs out of attempts: `escalate` claims the exhaustion.
giwri --json invoke ritual.toml --argument impl_rounds=1 --unlinked

# Planning runs out of rounds: `implement` starts from the last draft.
giwri --json invoke ritual.toml --argument plan_rounds=1 --unlinked

# The outer loop runs out of rounds. Nothing handles that, so the run ends
# in an `exhausted` leaf and fails.
giwri --json invoke ritual.toml --argument accept_round=2 --argument feature_rounds=1 --unlinked
```

The `--json` outcome names every leaf with its visit path (for example
`prep#1/implement#3`) and the fact it is a leaf of. `giwri why activation
<uuid>` explains how one Activation was admitted, and which visit each of its
inputs came from; it also names the GraphInstance that `giwri report` takes.

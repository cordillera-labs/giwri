# feature-loop

A design-and-implement loop on the consumer-declared (`0.6.0`) surface, with
every decision made by a gate. It is the feature loop of the
[consumer-declared admission plan](../../agent-plans/2026-11-07-consumer-declared-admission.md)
(§2.3), with shell commands standing in for the agents and scripted so that
one feature round plays out the same way every time.

| Question | Answered by | Consumed by |
| --- | --- | --- |
| Is the plan ready? | `plan_check` | `plan`'s `again` (`revise`); `implement`'s visit 1 (`ready`) |
| Do the tests pass? | `test_shards`: three suites in one fail-fast group | `review_api` and `review_core` (`pass`); `implement`'s `again` (`fail`) |
| Does the change look right? | `review_api`, `review_core` | the `code_reviews` group |
| Did every review approve? | `code_reviews`, a group with count outcomes | `review` (`approved`); `implement`'s `again` (`changes`) |
| Is the feature acceptable? | `review` | `deliver` (`accept`); `prep`'s `again` (`revise`) |

Three loops nest: `prep` is one feature round per visit, and in each round
`plan` and then `implement` loop with their own budgets. When the outer
`review` asks for another round, `prep` runs again with the review's feedback
as its state, and both inner loops restart at visit 1 with fresh budgets and
no previous-visit inputs.

Two parts of the plan's specimen are not in this example yet:

- **Fan-out.** The specimen splits the change into review groups and fans one
  review out per group through an Expansion and a Gather. Expansion is not
  implemented, so this example reviews with a static group of two reviewers.
- **Value selectors.** The specimen's gates select their labels from a JSON
  verdict. The runtime does not run value selectors yet, so each gate here
  claims exit codes for its labels instead, and still writes its verdict.

## Running it

From this directory:

```sh
giwri --json awaken ritual.toml --unlinked
```

With the defaults, one feature round runs:

| Event | What runs |
| --- | --- |
| Feature round 1 | `prep#1` |
| Planning | `plan#1` (no notes) → `plan_check: revise` → `plan#2` (receives `plan#1`'s notes) → `plan_check: ready` |
| Attempt 1 | The integration suite fails; fail-fast stops the group, and `test_shards: fail` |
| Attempt 2 | Receives attempt 1's suite reports. All suites pass; `review_core` asks for changes, so `code_reviews: changes` |
| Attempt 3 | Receives attempt 2's reports and reviews. Suites pass, and both reviews approve |
| Outer review | `review: accept` → `deliver`, the run's one `success` leaf |

Which suites attempt 1 runs before the stop depends on completion order; what
is admitted next does not.

Other runs:

```sh
# A second feature round: `prep#2` receives round 1's feedback, and
# `prep#2/plan#1` starts again with no notes and a fresh budget.
giwri --json awaken ritual.toml --argument accept_round=2 --unlinked

# Implementation runs out of attempts: `escalate` claims the exhaustion.
giwri --json awaken ritual.toml --argument impl_rounds=1 --unlinked

# Planning runs out of rounds: `implement` starts from the last draft.
giwri --json awaken ritual.toml --argument plan_rounds=1 --unlinked

# The outer loop runs out of rounds. Nothing handles that, so the run ends
# in an `exhausted` leaf and fails.
giwri --json awaken ritual.toml --argument accept_round=2 --argument feature_rounds=1 --unlinked
```

The `--json` outcome names every leaf with its visit path (for example
`prep#1/implement#3`) and the fact it is a leaf of. `giwri why activation
<uuid>` explains how one Activation was admitted, and which visit each of its
inputs came from; it also names the GraphInstance that `giwri report` takes.

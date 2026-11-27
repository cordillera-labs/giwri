# bounded-review

A deterministic specimen of a bounded review loop on the consumer-declared
(`0.6.0`) surface. It is the review loop of the
[consumer-declared admission plan](../../agent-plans/2026-11-07-consumer-declared-admission.md)
(§2.2), with shell commands standing in for the reviewers.

No Summon names a successor. Each one declares what it reads and, where it
needs one, the condition under which it runs:

- `prepare` selects the plan from the captured project.
- `review` is the loop entry. Its `state.plan` is the plan each visit
  receives: `prepare.plan` on visit 1, the previous visit's `fold.plan`
  afterwards. `max_visits` comes from the invocation's `max_rounds`.
- `summarize` and `check` both read the visit's notes, so they run in
  parallel; `decide` reads both, so it waits for both.
- `decide` is the gate. It answers `revise` or `done` with an outcome label,
  and writes its assessment either way.
- `fold` runs only on `revise`, and only when another visit can follow: its
  output feeds nothing but the next visit, so it is *continuation-only*.
- `report` is the loop's exit. It runs on `done`, or on the loop's
  `Exhaustion` when the last round still said `revise`.

The plan's specimen selects `decide`'s label from `assessment.verdict` with a
value selector. The runtime does not run value selectors yet, so this
example's `decide` claims exit codes for its labels instead (`done` is exit 0,
`revise` exit 10). The control flow is the specimen's.

Run it from this directory with the built `giwri` binary and the normal
sandbox:

```sh
giwri --json awaken ritual.toml --argument max_rounds=3 --unlinked
```

`decide` says `revise` on rounds one and two and `done` on round three, so the
run ends with one `success` leaf, `report`. Two other runs are worth making:

```sh
# Out of rounds: round two still says `revise`. The scheduler records an
# `Exhaustion` when `decide` settles, `fold` is not admitted, and `report`
# claims the exhaustion with the final plan.
giwri --json awaken ritual.toml --argument max_rounds=2 --argument approve_round=3 --unlinked

# The immediate stop: one round, `done` on it.
giwri --json awaken ritual.toml --argument max_rounds=1 --argument approve_round=1 --unlinked
```

The `--json` outcome lists every terminal leaf with the fact it is a leaf of,
and every claimant that was not admitted, with the reason (`fold` on the last
visit, and `review`'s next visit closed by its budget). Ask the history about
any leaf:

```sh
giwri why activation <uuid-of-the-leaf-activation>   # its AdmissionDecision, alternative and pinned inputs
giwri report 'graph_instance:<uuid>'                  # named by `why activation`
giwri why graph-instance 'graph_instance:<uuid>'
```

`why activation` shows which alternative admitted `report` (`decide` said
`done`, or `review` exhausted) and exactly which `fold` and `decide`
Activations its inputs resolved to.

This example is intentionally deterministic: it demonstrates the control and
provenance mechanics without a model provider. It is not the plan-review
process's trusted finalization ritual; that remains a later workflow
integration.

# bounded-review

A deterministic specimen of a bounded review loop. The `review` Summon carries
the current plan tree into each visit. `summarize` and `check` run as parallel
branches, `decide` joins their outputs and routes on its typed JSON result, and
`fold` creates the next plan only when the evaluator requests revision. The
invocation's `max_rounds` value is frozen into the GraphInstance and exposed to
the decision Summon together with the one-based `visit.number`.

Run it from this directory with the built `giwri` binary and the normal
sandbox:

```sh
giwri awaken ritual.toml --argument max_rounds=3 --unlinked --events
```

The evaluator revises on visits one and two, then selects `report` on visit
three. The run therefore finishes successfully on the last admitted visit; it
does not request a fourth visit or create an exhaustion occurrence. Set
`max_rounds=1` to exercise the immediate-stop case. The default is three.

The command-event stream includes the typed GraphInstance identity (for
example, `graph_instance:0192…`). Use that full identifier to inspect the
durable, reconstructed outcome:

```sh
giwri report 'graph_instance:<uuid>'
giwri why graph-instance 'graph_instance:<uuid>'
```

This example is intentionally deterministic: it demonstrates the control and
provenance mechanics without a model provider. It is not the plan-review
process's trusted finalization ritual; that remains a later workflow
integration.

# Runnable examples

Each directory holds one complete Ritual document and a README explaining what
it demonstrates, how to run it, and which questions to ask the recorded history
afterward. Every example is written on the consumer-declared `0.6.0` surface:
a Summon declares what it reads and when it runs, and no Summon names its
successors. The walkthroughs that share project state are ordered;
`bounded-review` and `feature-loop` are standalone.

| Example | Demonstrates |
|---|---|
| [`bounded-review/`](bounded-review/) | An invocation-bounded review loop: loop state selected by the engine, parallel branches joined by their consumer, a gate's outcome labels admitting the next visit or the exit, a continuation-only Summon, and a handled exhaustion |
| [`feature-loop/`](feature-loop/) | Three nested loops with fresh budgets per outer round, a fail-fast test group, a review group with count outcomes, previous-visit inputs, and handled and unhandled exhaustion |
| [`hermetic-hello/`](hermetic-hello/) | An OCI-realized Runtime executing under the real sandbox, with retained provenance |
| [`secret-delivery/`](secret-delivery/) | A declared payload secret resolved through engine-private authority, and the truthful refusal when none is configured |
| [`least-authority/`](least-authority/) | Three Runtimes with three authority envelopes: each Summon receives only what its own Runtime declares |
| [`boundary-summons/`](boundary-summons/) | The mutable/immutable boundary: instance `project.capture` feeds ordinary work, a later explicit Capture re-observes mutable state, a Vigil checks the selected immutable artifact, and Publish is a no-Waking sink |

The Boundary Summons example is intentionally causal rather than merely a
syntax sampler. The graph distinguishes the GraphInstance admission snapshot
from a later explicit Capture, keeps the build artifact immutable through the
Vigil, and orders Publish after that check without turning mutable filesystem
state into an implicit data dependency. That later Capture's slot is
deliberately never consumed as data — a causal-only checkpoint, in contrast to
the dual-input Vigil in the `ci-pipeline` example in
`docs/authored-surface-schema.md`, which consumes both of its immutable
inputs.

## Prerequisites

- `giwri` installed from the Debian package (which also installs the sandbox
  helper and its AppArmor profile), or a workspace build with the helper
  reachable. Verify the host can sandbox at all before starting:

  ```sh
  giwri awaken --help   # the binary is installed
  ```

- Network access to `docker.io` for the first run of each example. The
  realization is cached under the project's engine root afterward, and later
  runs reuse it without touching the registry.

Each example directory is its own initialized project: it ships the
`giwri.toml` that marks a project root (your own projects get one from
`giwri init`). Run the commands from inside an example — or any directory
beneath it — and the nearest initialized root is resolved upward, the way
version control finds its repository. Each example accumulates its own
durable history in a local `.giwri/` you can inspect, and delete,
independently.

No example is a tracked Ritual, so each run answers the history-association
question with `--unlinked`. Run interactively without it, `giwri awaken` asks.
To link runs to a revision history, `giwri ritual track ritual.toml --name <alias>`
and declare the binding it prints in `giwri.toml`; later runs of a semantically
identical file then link automatically.

## Checking before running

`giwri check ritual.toml` lists what each example leaves unhandled — a
Summon failure no Summon of the Ritual repairs, an exhaustion no Summon
claims — and
every example acknowledges those reports in its `[ritual.acknowledge]`
table, so `giwri check --strict ritual.toml` passes (it exits 3 on any
report that is not acknowledged).

## Asking about what happened

Every example ends with recorded history, and the point of GIWRI is that the
history answers questions:

```sh
giwri --json awaken ritual.toml --unlinked        # the outcome names every leaf and the fact it is a leaf of
giwri why activation <activation-uuid>            # how it was admitted, what it read, which Waking resolved it
giwri report 'graph_instance:<uuid>'              # the recorded outcome, named by `why activation`
giwri graph 'graph_instance:<uuid>'               # the run overlaid on the definition it pinned
giwri graph 'definition-text:b3:<hex>'            # that definition's static topology, from the store
giwri why graph-instance 'graph_instance:<uuid>'  # every Activation and Waking of the run
giwri why waking <waking-id>                      # everything one attempt's records say
giwri why runtime-resolution <record-id>          # what one provider operation recorded
```

An interrupted run is not quiescent until `giwri resume` finishes it: its
outcome lists a settled fact that a waiting Summon may still consume as
`unclaimed`, not as a leaf, and classifies it once nothing more can run.

`why activation` takes the bare UUID of an `activation:<uuid>` leaf. No
event stream is defined for this surface (`awaken --events` is refused with a
usage error), so the `--json` outcome's leaves and `why activation` are the
way in. Nothing in these reports is
reconstructed from the live run: it is all read back from the durable
records.

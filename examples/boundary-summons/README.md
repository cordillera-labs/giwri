# boundary-summons

The mutable/immutable boundary: instance `project.capture` feeds
ordinary work, a later explicit Capture re-observes mutable state, a Vigil
checks the selected immutable artifact, and Publish is a no-Waking sink.

```sh
cd examples/boundary-summons
giwri invoke ritual.toml --unlinked
```

The checked-in `src/input.txt` is admitted by the grant; the nested
`src/generated/` file is deliberately excluded. The `published/` directory
is present because safe file publication creates the destination file but
does not synthesize its parent directory.

The graph performs its initial project Capture, runs `build-report`, takes a
fresh explicit Capture at `reobserve-source`, gates publication with the
Vigil, and publishes `published/report.txt`. Capture and Publish are
engine-side boundary operations, so neither creates a Waking. The command
Summons do.

The selected Runtime uses the OCI `busybox:latest` image. The first run may
need network access to resolve and cache that image.

## Why `reobserve-source`'s slot is never consumed

`reobserve-source` declares `slots.snapshot`, and `vigil-report` is wired to
it only through `after = ["reobserve-source"]` — `vigil-report`'s only
declared `input` is `build-report.report`, the original build artifact. The
`snapshot` value is produced and recorded but never read by anything.

This is deliberate, not an oversight. `reobserve-source` exists to place a
causal checkpoint — a fresh, explicit re-observation of mutable project state
— between the original build and the Vigil, without turning that mutable
filesystem crossing into an implicit data dependency. Contrast this with the
`ci-pipeline` example in `docs/authored-surface-schema.md`, where the
analogous Vigil explicitly consumes two immutable values as dual inputs. Both
patterns are legitimate: a Capture used purely for ordering, and a Capture (or
built artifact) whose value is itself consumed as data. This example
demonstrates the first; `ci-pipeline` demonstrates the second.

## Ask the history

```sh
giwri --json invoke ritual.toml --unlinked   # the outcome's leaf is the Publish Activation
giwri why activation 'activation:<uuid>'     # its admission and the GraphInstance it belongs to
giwri why graph-instance 'graph_instance:<uuid>'   # every Activation and Waking of the run
giwri why waking 'waking:<uuid>'
```

`why waking` reports the resolved inputs each command Summon's Waking ran
under, read from durable records.

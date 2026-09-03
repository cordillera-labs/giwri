# boundary-summons

The `0.3.0` mutable/immutable boundary: instance `project.capture` feeds
ordinary work, a later explicit Capture re-observes mutable state, a Vigil
checks the selected immutable artifact, and Publish is a no-Waking sink.

```sh
cd examples/boundary-summons
giwri awaken ritual.toml
```

Expected: `awakened: 1/1 summon(s) resolved` — only `build-report` and
`vigil-report` are command Summons with a Waking to report on.

## Current engine capability (read this before running)

Under `0.3.0`, the parser accepts, normalizes, and elaborates both boundary
Summon kinds (`capture` and `publish`), and every GraphInstance is admitted
through a real project Capture — `build-report`'s `project.capture` input is
that admission Capture, not a placeholder. What has **not** landed yet is the
engine-side execution of a boundary Activation: when the awakened graph
reaches `reobserve-source` (an explicit Capture) or `publish-report`
(a Publish), there is no engine behavior to run for those nodes. They elaborate
and order correctly, but produce no Waking and no observable effect in this
example today.

Only the command Summons — `build-report` and `vigil-report` — produce
observable Waking behavior. See `DEFERRED.md` for the tracked follow-up work
and its prerequisites.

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
giwri awaken ritual.toml --events   # note the waking id on the terminal line
giwri why waking <waking-id>
```

`why waking` reports the resolved inputs each command Summon's Waking ran
under, read from durable records.

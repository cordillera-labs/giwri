# Runnable examples

Each directory holds one complete Ritual document and a README explaining what
it demonstrates, how to run it, and which questions to ask the recorded history
afterward. The walkthroughs that share project state are ordered; `bounded-review`
is standalone.

| Example | Demonstrates |
|---|---|
| [`bounded-review/`](bounded-review/) | An invocation-bounded plan-review loop with parallel review branches, a typed join, evaluator routing, and visit-scoped carried state |
| [`hermetic-hello/`](hermetic-hello/) | An OCI-realized Runtime executing under the real sandbox, with retained provenance |
| [`secret-delivery/`](secret-delivery/) | A declared payload secret resolved through engine-private authority, and the truthful refusal when none is configured |
| [`least-authority/`](least-authority/) | Three Runtimes with three authority envelopes: each Summon receives only what its own Runtime declares |
| [`boundary-summons/`](boundary-summons/) | The 0.3.0 mutable/immutable boundary: instance `project.capture` feeds ordinary work, a later explicit Capture re-observes mutable state, a Vigil checks the selected immutable artifact, and Publish is a no-Waking sink |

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

## Asking about what happened

Every example ends with recorded history, and the point of GIWRI is that the
history answers questions:

```sh
giwri awaken ritual.toml --events        # one NDJSON line per authoritative fact
giwri why waking <waking-id>             # everything one attempt's records say
giwri why runtime-resolution <record-id> # what one provider operation recorded
```

The Waking and resolution identities appear in the `--events` stream and in
`why waking` output. Nothing in these reports is reconstructed from the live
run: it is all read back from the durable records.

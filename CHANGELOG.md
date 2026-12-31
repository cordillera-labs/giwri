# Changelog

GIWRI is an early alpha: any release may change commands, file formats and
recorded history.

## 0.3.2

- `giwri report` marks each step that reused an earlier result, and `report`,
  `invoke` and `resume` count them. `giwri show` says when nothing ran, and names
  the step that made the result. `--json` carries both.

## 0.3.1

- Shell scripts that use `<(...)`, `/dev/fd`, `/dev/stdin`, `/dev/stdout` or
  `/dev/stderr` work in a sandboxed step.
- A crash while publishing no longer makes later publishes to the same place
  fail with "File exists", which containers made likely.
- Steps with `reuse = "exact"` run once more after upgrading, because what they
  can see has changed.

## 0.3.0

- A sandboxed step has its own `/dev/shm`, so Python's `multiprocessing.Pool` and
  other programs that use shared memory work. It holds 64 MiB; a step that needs
  more says so with `shared_memory = "1GiB"`.
- Steps with `reuse = "exact"` run once more after upgrading, because what they
  can see has changed.

## 0.2.1

- On a machine with no CA certificates, a step that needs a container image fails
  and says so. In 0.2.0 the run hung for good.
- If GIWRI itself crashes while running a step, the run ends with an error that
  names the step, rather than hanging.

## 0.2.0

**Fan out and gather**

- An Expansion runs one step per item of a list, and a Gather waits for them all
  and decides on the results together. A resumed run keeps the same items and
  repeats none that finished. See `examples/parallel-tests`.

**When things go wrong**

- `retry` runs a step again after a failure you name as temporary.
- `giwri check` reports steps with network access that do not say whether
  running them twice is safe. Interrupting one holds its run for good.
- A run that cannot be resumed says which step holds it and what to do.

**Seeing what happened**

- `giwri report` draws a run as a tree, and `--latest` finds the last one.
- `giwri show` prints what a step printed and produced.
- `giwri status` and `giwri list runs` say how each run stands, and history can
  be read while a run is going.

**Getting results out**

- A result can be merged into the project's own files, by hand or as the last
  step of a Ritual. Edits made during the run are kept.

**Examples and packaging**

- The Codex and Claude Code loop checks and reviews each attempt, then merges
  the accepted change.
- Caches work on kernels that mount overlays with `nofollow` by default.
- Documentation starts at `docs/using-giwri.md`.

## 0.1.0

First release.

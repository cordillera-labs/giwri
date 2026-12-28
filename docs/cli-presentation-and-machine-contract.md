# CLI presentation and machine output

GIWRI's human reports keep their labels meaningful without color. Terminal
color and Unicode markers are presentation aids: color is appropriate only on
an interactive terminal that supports it, and Unicode markers are used only
when the terminal reports UTF-8 support. `NO_COLOR`, `TERM=dumb`, redirected
output, and `--json` disable terminal styling; non-UTF-8 or redirected output
uses plain ASCII text.

`giwri report <graph-instance>` draws the run as a tree of its loops, their
visits, and the Activations and groups inside them, from the same runtime
overlay that `giwri graph <graph-instance>` serializes. A finished visit folds
to one line naming the facts that sent its loop round again, consecutive visits
with the same reason share a line, and only the latest visit of a loop is open.
Below the tree, every leaf that is not a success is named. `--verbose` adds the
leaves, unclaimed facts and claimants with their record identities, which
`--json` always carries.

`giwri report --latest` reports the project's most recent run without its ID:
it is the run that `giwri list runs` lists first, and its output, with or
without `--verbose` and with `--json`, is exactly what `giwri report <that-id>`
prints. `--latest` and an ID are mutually exclusive. `--verbose` needs a run,
an ID or `--latest`; without one it is a usage error (exit status 2). A project
with no recorded run is refused with exit status 1 and the `no_recorded_run`
error code, and nothing is created. Bare `giwri report` lists recent runs.

Each symbol and color in the tree stands for something GIWRI recorded, never
for an outcome's authored name, which is printed as written:

| Symbol | ASCII | Meaning |
|---|---|---|
| `●` | `*` | admitted and not settled, including a held step (running or interrupted) |
| `✓` | `+` | resolved, whatever outcomes it declared |
| `⊘` | `-` | cancelled |
| `✗` | `x` | any other failed disposition, or an unsuccessful end |
| `?` | `?` | a Publish whose effect is ambiguous, or an unfinished branch |
| `↻` | `<-` | the evidence on which the loop's next visit was admitted |

"In progress" says that work remains in the recorded history. It does not say
that a process is alive: an interrupted run reads the same until it is resumed.
"Running or interrupted" says the same of a held step: its records cannot tell
whether it is still running or was interrupted. A step with an external effect
is not run again automatically after an interruption.

A step that was attempted more than once says so: `try 2 of 3` while it is not
settled, and `3 tries` once it is. The first number counts recorded Wakings, so
a step that waits to try again shows the attempts it has made. The second is
the total its Summon's `retry` permits. It is left out without a policy, and
when the replay of an ambiguous last attempt goes past it. In the overlay the
Activation carries them as `attempts`, `{ "made": 2, "permitted": 3 }`, which is
absent when there was only one attempt.

`giwri status` and `giwri list runs` (and a bare `giwri report`, which lists the
same runs) show each recent run on one line, newest first: the standing that
`report` gives the run's headline, with the same symbol, words and color, then
the Ritual's name, then the run's identity. A run with several branches gives
`N branches` in place of a standing, as the headline does, since the standing
of a run with several branches is given by each branch's own section.
The standing comes from the same code that draws the headline, and an outcome's
authored name never affects it. The line is placed as drawn: a color terminal
shows its colors unchanged, and neither the Ritual's name nor the identity
restyles it. A run whose recorded history cannot be read
keeps its line, with `(recorded history could not be read)` in place of the
standing, and the list still succeeds. The history is read once for the whole
list. A project with no history lists nothing, and listing creates no state.
The `--json` output of these commands carries the identities alone and is
unchanged.

The machine-readable `--json` envelope is currently protocol version 2,
versioned by `protocol_version`.
Consumers should reject or explicitly handle versions they do not support.
JSON contains no terminal control sequences. Project-state payloads identify
the absolute resolved project root and whether it came from upward discovery
or an explicit `--project` argument. A failure before project resolution has
no resolved-project context; a failure after resolution retains it.

The top-level field is `project`, for example:

```json
{
  "protocol_version": 2,
  "project": { "root": "/work/product", "resolution": "discovered" },
  "payload": {}
}
```

Project discovery starts at the process working directory and walks upward to
the nearest initialized root. An explicit `--project` path takes precedence
and must itself be initialized. Project-state commands include `status`,
`capture status`, `list`, `report`, bare `invoke`, and `ritual status`.

`giwri ritual status <parent>` describes the current parent and imported fill
definitions. Contract members are compared structurally and differences are
reported with the affected fill path. Existing definition identities identify
whole definitions; they are not contract digests. This view is read-only and
does not change the composition refusal. Historical runs remain pinned to
their recorded composition.

Each `alcove_fills` entry names its `alcove`, the `parent` (`path`,
`normalized_definition_identity`, `contract`), and the `fill`. The fill's
`state` decides its other members; a member that does not apply is absent, not
null:

| `state` | Other members |
|---|---|
| `untracked`, `unselected` | none |
| `missing_binding` | `alias` |
| `missing`, `unavailable` | `path` |
| `malformed` | `path`, `reason` (`invalid_definition`, or `no_contract` with `normalized_definition_identity`) |
| `matches` | `path`, `normalized_definition_identity`, `contract`, `history` |
| `mismatch` | as `matches`, and `differences` |

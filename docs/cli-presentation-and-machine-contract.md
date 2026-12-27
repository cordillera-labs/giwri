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
to one line naming the facts that sent its loop round again, consecutive
visits with the same reason share a line, and only the latest visit of a loop
is open. Below the tree, every leaf that is not a success is named.
`--verbose` adds the leaves, unclaimed facts and claimants with their record
identities, which `--json` always carries.

Each symbol and color in the tree stands for something GIWRI recorded, never
for an outcome's authored name, which is printed as written:

| Symbol | ASCII | Meaning |
|---|---|---|
| `●` | `*` | admitted and not settled |
| `✓` | `+` | resolved, whatever outcomes it declared |
| `⊘` | `-` | cancelled |
| `✗` | `x` | any other failed disposition, or an unsuccessful end |
| `?` | `?` | held, or a Publish whose effect is ambiguous |
| `↻` | `<-` | the evidence on which the loop's next visit was admitted |

"In progress" says that work remains in the recorded history. It does not say
that a process is alive: an interrupted run reads the same until it is resumed.

A step that was attempted more than once says so: `try 2 of 3` while it is not
settled, and `3 tries` once it is. The first number counts recorded Wakings, so
a step that waits to try again shows the attempts it has made. The second is
the total its Summon's `retry` permits. It is left out without a policy, and
when the replay of an ambiguous last attempt goes past it. In the overlay the
Activation carries them as `attempts`, `{ "made": 2, "permitted": 3 }`, which is
absent when there was only one attempt.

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

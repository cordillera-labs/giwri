# CLI presentation and machine output

GIWRI's human reports keep their labels meaningful without color. Terminal
color and Unicode markers are presentation aids: color is appropriate only on
an interactive terminal that supports it, and Unicode markers are used only
when the terminal reports UTF-8 support. `NO_COLOR`, `TERM=dumb`, redirected
output, and `--json` disable terminal styling; non-UTF-8 or redirected output
uses plain ASCII text.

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

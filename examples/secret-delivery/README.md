# secret-delivery

A declared payload secret, resolved from the invocation environment through
engine-private authority and delivered as an environment variable inside the
sandboxed payload.

## The truthful refusal first

Run it with no secret configured:

```sh
cd examples/secret-delivery
giwri awaken ritual.toml --unlinked
```

Expected: `ritual failed: 0/1 terminal occurrences succeeded`, with the live
reason inline — `greet (execution_failed: the required secret 'api' could not
be delivered: …)`.
This is a **known** result: the Waking exists, the payload never launched, and
the durable record says so under the registered `secret_unresolved` detail
code. No fabricated exit status, no ambiguity.

## Then deliver it

`--secret <reference>=<VARIABLE>` selects one named variable of the
environment `giwri` itself was invoked with — an explicit selection, never an
ambient search:

```sh
EXAMPLE_TOKEN=open-sesame giwri awaken ritual.toml --unlinked --secret api=EXAMPLE_TOKEN
```

Expected: `ritual succeeded: 1 successes out of 1 terminal occurrences`, and the harvested `witness.txt` reads
`delivered` — the payload saw `$API_KEY`, and the value itself appears in no
record, no environment provenance, and no artifact.

For file delivery, declare `{ ref = "api", file = "api-token" }` instead: the
file arrives 0600 inside a GIWRI-owned 0700 facility outside every declared
scope, and the payload learns its absolute path from the companion non-secret
variable `GIWRI_SECRET_FILE_API`.

## Ask the history

```sh
giwri why activation <activation-uuid>   # the leaf of `giwri --json awaken`; names its Waking
giwri why waking <waking-id>
```

Both attempts are retained: the never-launched one with its `secret_unresolved`
result, and the resolved one whose secret provenance names the requirement,
the delivery class, and the source — never the value.

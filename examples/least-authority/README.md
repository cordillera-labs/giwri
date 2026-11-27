# least-authority

The agent/test/publish separation specimen as a runnable workflow: three
Summons chained by their artifacts, each executing under a different named
Runtime, each receiving only the credentials its own Runtime declares.

```sh
cd examples/least-authority
MODEL_TOKEN=model-credential PUBLISH_TOKEN=publish-credential \
  giwri awaken ritual.toml --unlinked \
    --secret model=MODEL_TOKEN \
    --secret publish=PUBLISH_TOKEN
```

Expected: `ritual succeeded: 1 successes out of 1 terminal occurrences` — the
one leaf is `publish`, at the end of the chain.

## What the witnesses say

Each harvested artifact records what its payload could and could not see:

- `repair` (Runtime `agent`): `model=present publish-token=absent` — its own
  env-delivered credential arrived; the publish Runtime's file, and even the
  variable naming that file's path, simply do not exist here.
- `offline-test` (Runtime `test`, the Ritual default): both `absent` — it
  declared no secrets and no network, so it has neither, while still reading
  `repair`'s artifact through an ordinary declared input.
- `publish` (Runtime `publish`): `publish=readable model=absent` — its
  file-delivered credential is readable at the path the companion variable
  `GIWRI_SECRET_FILE_PUBLISH` names, inside a GIWRI-owned facility outside
  every declared scope; the agent's credential is not present.

The `absent` lines are the substance: separation is a property of what GIWRI
constructed for each Waking, not of payload restraint. What this deliberately
does not claim: that a payload cannot leak a credential it legitimately
received, or — under the weak unsandboxed fallback — that it cannot find
equivalent ambient credentials on the host by its own means.

## Ask the history

```sh
giwri why activation <activation-uuid>              # the `publish` leaf of the --json outcome
giwri why graph-instance 'graph_instance:<uuid>'    # named by `why activation`: all three Wakings
giwri why waking <waking-id>
```

Each Waking names the exact Runtime definition it was pinned to (three
different identity digests), the resolution result it used, and its secret
provenance — requirement names, delivery classes, sources, cleanup — with no
values anywhere.

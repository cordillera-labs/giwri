# hermetic-hello

One Summon executing inside a real kernel sandbox whose entire userspace comes
from an OCI image, not from this host.

```sh
cd examples/hermetic-hello
giwri awaken ritual.toml --unlinked
```

Expected: `ritual succeeded: 1 successes out of 1 terminal occurrences`. The first run pulls
`busybox:latest`, records an authoritative `RuntimeResolution` before any
registry traffic, verifies and materializes the rootfs into the local engine
cache, and only then authorizes the Waking. Later runs reuse the materialized
realization without touching the registry.

## What the artifact proves

The harvested `report.txt` (a `file-content` object under
`.giwri/store/objects/`) holds two lines:

1. the authored `GREETING` — the payload environment is composed explicitly
   from the Runtime definition and the image's own `Env`; nothing ambient from
   the engine process reaches the payload;
2. the payload's own listing of `/` — exactly the image's tree plus the
   GIWRI-created facilities (`dev` `proc` `tmp`) and the one declared `/dist`
   scope. No host `/usr`, no host `/etc`.

## Ask the history

```sh
giwri --json awaken ritual.toml --unlinked   # the outcome's leaf names the Activation
giwri why activation <activation-uuid>        # names the Waking that resolved it
giwri why waking <waking-id>
```

`why waking` reports the pinned Runtime-definition identity, the resolution
records, the realization class and its exact platform-manifest digest, the
image provenance (index digest, config digest, layer count, tools), and the
envelope the attempt ran under. All of it is read from durable records.

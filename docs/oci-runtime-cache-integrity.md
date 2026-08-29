# OCI Runtime cache integrity boundary

## Status

Normative for the M2.2 OCI Runtime provider.

## Purpose

The OCI provider retains two different classes of local derived state beneath the engine-private Runtime cache:

1. downloaded OCI blobs, whose names are content digests supplied by the registry; and
2. materialized root filesystems derived from a successfully verified manifest/config/layer set.

Those two classes have different verification obligations.

## Blob verification

A cached OCI blob is trusted only after its bytes are re-hashed against the digest that names it. A mismatching entry is discarded and reacquired. A partial transfer is never published under the final digest name.

This is required because the blob itself is provider input to later materialization and its digest directly claims the content of that individual file.

## Published materialized root filesystems

A materialized root filesystem is **engine-private derived cache state**. GIWRI constructs it completely in a staging directory and atomically renames that directory into its published cache location only after materialization succeeds.

After publication, GIWRI treats that tree as immutable. GIWRI does not mutate a published Runtime root filesystem in place. Workflow processes see it through read-only Runtime projections and receive no alias to the engine-private cache location.

For V1, local reuse therefore asks whether the previously published tree is still present as a published tree. It does **not** recursively hash the extracted filesystem before every Waking.

The trust boundary is explicit:

> **Arbitrary out-of-band mutation or corruption of GIWRI's engine-private Runtime cache is outside the V1 execution-integrity threat model, just as arbitrary out-of-band corruption of other engine-private authoritative storage is outside the process-isolation contract. GIWRI must not itself create mutable aliases to that state.**

If the published tree is absent or no longer has the structural shape of a published realization, the provider treats the realization as unavailable and performs a new authoritative `RuntimeResolution` rather than silently substituting host userspace.

This trust boundary does not strengthen the recorded OCI identity. The strong realization identity remains the exact provider-native platform-manifest digest. Executor-local cache paths and publication state remain non-durable physical mechanism.

## Future hardening

A future storage-hardening milestone may add a derived tree-integrity digest, filesystem-verification metadata, or immutable filesystem mechanisms if protection against arbitrary local cache tampering becomes a requirement. Such a digest would verify the executor-local materialization; it would not replace the provider-native OCI realization identity or change the per-Waking `RuntimeResolutionResult` provenance model.

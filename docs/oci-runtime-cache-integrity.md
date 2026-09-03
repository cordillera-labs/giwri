# OCI Runtime cache integrity boundary

## Status

Normative for the M2.2 OCI Runtime provider.

This document **owns the cache-verification rule that §4.2 of `runtime-environment-and-secret-semantics.md` summarizes and defers to**. An earlier revision of §4.2 described both acquired blobs and materialized root filesystems as being re-hashed against the digest that names them. That sentence conflated two different objects. An OCI blob digest directly hashes that blob's bytes; a platform-manifest digest identifies the manifest and the userspace it selects, but is not a hash of the extracted root filesystem byte-for-byte. The two cache classes therefore cannot truthfully use the same verification rule.

## Purpose

The OCI provider retains two different classes of local derived state beneath the engine-private Runtime cache:

1. downloaded OCI blobs, whose names are content digests supplied by the registry; and
2. materialized root filesystems derived from a successfully verified manifest/config/layer set.

Those two classes have different verification obligations.

## Blob verification

A cached OCI blob is trusted only after its bytes are re-hashed against the digest that names it. A mismatching entry is discarded and reacquired. A partial transfer is never published under the final digest name.

This is required because the blob itself is provider input to later materialization and its digest directly claims the content of that individual file.

## Published materialized root filesystems

A materialized root filesystem is **engine-private derived cache state**. GIWRI constructs it completely in a staging directory from verified provider inputs and atomically renames that directory into its published cache location only after materialization succeeds.

After publication, GIWRI treats that tree as immutable. GIWRI does not mutate a published Runtime root filesystem in place. Workflow processes see it through read-only Runtime projections and receive no alias to the engine-private cache location.

For V1, local reuse therefore asks whether the previously published tree is still present as a published tree. It does **not** recursively hash the extracted filesystem before every Waking, and it does not pretend that the platform-manifest digest is a byte digest of the extracted tree.

The trust boundary is explicit:

> **Arbitrary out-of-band mutation or corruption of GIWRI's engine-private Runtime cache is outside the V1 Runtime-cache integrity model. GIWRI itself must not create a mutable alias by which a workflow Waking can alter a published realization.**

If the published tree is absent or no longer has the structural shape of a published realization, the provider treats the realization as unavailable and performs a new authoritative `RuntimeResolution` rather than silently substituting host userspace.

This trust boundary does not strengthen the recorded OCI identity. The strong realization identity remains the exact provider-native platform-manifest digest. Executor-local cache paths and publication state remain non-durable physical mechanism.

## Releasing a published materialized root filesystem

A published tree may be released by explicit operator action — `giwri reclaim runtime-cache apply` — when the recorded history says nothing is standing on it and its newest evidence is older than an operator-stated idle threshold. That release is consistent with everything above rather than an exception to it.

The verification rule is unchanged: this document's split exists because a platform-manifest digest is not a byte digest of the extracted tree, and releasing a tree neither creates a digest of one nor asks for one. Local reuse still asks whether the published tree is present, and the answer after a release is simply "no" — the same answer an absent or malformed tree already gives, reaching the same behaviour: a new authoritative `RuntimeResolution`, never a silent substitution of host userspace.

Two boundaries are drawn deliberately:

- **`blobs/` is never released.** A durable result records the platform-manifest digest, not the layer digests beneath it, so nothing in recorded history can say which blobs a given realization needs. Releasing a tree therefore leaves every verified blob in place, and the next materialization rebuilds from bytes already verified here rather than re-fetching them. Blob reclamation waits on durable layer digests and is a `DEFERRED.md` entry.
- **The trust boundary does not move.** Release is GIWRI removing its own published tree deliberately, under its own authority, with the registry handle held; it is not the out-of-band mutation the boundary above excludes, and it creates no mutable alias by which a Waking could reach a published realization.

What that new `RuntimeResolution` re-materializes is a separate question from whether GIWRI's own storage stayed honest, and the two must not be read as one. Re-materialization from a **digest-pinned** reference obtains the identical manifest or refuses. Re-materialization from a **tag** obtains whatever the tag names now, which may not be what it named before — a property of the mutable reference the author chose, documented in [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md), and mitigated there by pinning a digest. Reclamation does not create that possibility; by releasing on an idle threshold it makes reaching it routine, which is why the plan reports each entry's `reconstruction` class and why an operator who needs exact runtime constancy pins before choosing a threshold.

A release also does not strengthen or weaken the recorded OCI identity. The strong realization identity remains the exact provider-native platform-manifest digest, whether or not the tree it selected is still resident.

## Future hardening

A future storage-hardening milestone may add a derived tree-integrity digest, filesystem-verification metadata, or immutable filesystem mechanisms if protection against arbitrary local cache tampering becomes a requirement. Such a digest would verify the executor-local materialization; it would not replace the provider-native OCI realization identity or change the per-Waking `RuntimeResolutionResult` provenance model.

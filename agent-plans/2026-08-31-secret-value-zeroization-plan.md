# Plan: Zeroizing the resolved secret value

**Date:** 2026-08-31
**Status:** Complete
**Scope:** Make a resolved credential's plaintext exist in as few places as GIWRI can arrange, and clear the places it does exist when they die. Reshapes `SecretValue` into a non-`Clone`, exact-capacity, zeroize-on-drop type; carries the same discipline through the two delivery adapters and the sandbox request the helper reads on standard input; and states, in the document that already governs secret handling, exactly where GIWRI's control of the plaintext ends. Adopts the `zeroize` crate as a direct dependency rather than hand-rolling the clearing.
**Consumes:** PR #45 review finding SEC-S1; `DEFERRED.md` "Zeroizing the resolved secret value"; `docs/runtime-environment-and-secret-semantics.md` §8.
**Unblocks:** closing SEC-S1; a truthful answer to "what happens to a credential after delivery" in the secret-handling document.
**Does not implement:** the helper's own address space (a separate process, whose memory this workspace cannot reach from the engine side); the operator's own copy in the engine process's `environ`, which GIWRI never allocated and, under edition 2024, cannot remove without `unsafe`; any change to which sources a secret may be resolved from.

## Why a dependency, and why this one

Clearing a buffer before it is freed is not sufficient on its own: a store to memory the compiler can prove is dead may be deleted, and a buffer about to be dropped is exactly that. The guaranteed defeat is a volatile write plus a compiler fence. `std::ptr::write_volatile` is `unsafe`, and this workspace carries a compiler-enforced `unsafe_code = "forbid"`; `std::hint::black_box` is safe but documented as best-effort, not a guarantee.

`zeroize` owns precisely that volatile write and fence behind a safe API, which is the whole reason the crate exists. The workspace ban applies to GIWRI's own crates, not to its dependencies — `nix`, `blake3`, and `aws-lc-rs` already carry `unsafe` — so taking the dependency buys a guarantee that hand-rolling cannot.

It also costs nothing new. `zeroize 1.9.0` is **already in the locked graph**, reached three ways through `aws-lc-rs` (`rustls`, `jsonwebtoken`, and `rcgen`), which arrived with the M2.2 OCI provider. It is `Apache-2.0 OR MIT`, already inside the `deny.toml` allow-list, and the current gate — which sets `unmaintained = "all"` and `yanked = "deny"` — passes with it present. Promoting it to a direct dependency adds no crate to the graph and no license to the policy.

## Design

**The value.** `SecretValue` becomes a wrapper over an exact-capacity byte buffer that zeroizes on drop, with `Clone` removed. Exact capacity is load-bearing: a `String` that grows reallocates and abandons the old bytes unzeroed, so clearing the final buffer while earlier ones survive in freed pages buys very little. The buffer is therefore sized once from the resolved value's length and never grown. `expose_for_delivery` keeps its signature and its comment — it borrows, so it creates no copy.

Removing `Clone` is what makes the remaining copies visible. Every place that copies a credential today does so through a derived impl nobody reads at the call site; after this, each copy is a line someone wrote deliberately.

**The carriers.** Zeroizing the value while its copies live on is theatre, so the same discipline reaches the three places a plaintext copy is currently made:

- `DeliveredSecrets`' environment map (`BTreeMap<String, String>`) in `giwri-engine`.
- `giwri_sandbox::DeliveredSecret`, which holds a `String` per delivered value.
- The encoded request in `giwri-sandbox`'s `protocol`, which interpolates every delivered secret into one JSON string written to the helper's standard input. This is the largest single copy on the path and the easiest to forget.

**The guard against regression.** Nothing in the compiler notices if a later change re-derives `Clone` or reintroduces a `String` field. This repository already answers that class of problem with a dylint rule that cites its motivating incident, so the corpus gains one: a secret-carrying type may not derive `Clone`, and its inner buffer may not be a growable `String`.

**Where GIWRI's control ends.** Stated in `docs/runtime-environment-and-secret-semantics.md` rather than implied: the operator's own copy in the engine's `environ`; the kernel's pipe buffer between engine and helper; the helper's address space; and the `tmpfs` file, which dies with the mount namespace. Naming these is the point — a reader must be able to tell what the guarantee covers from the document, not by reading `Drop` impls.

## Implementation checklist

### 1. Tests first
- [x] `SecretValue` satisfies `zeroize::ZeroizeOnDrop`, asserted by a function that requires the bound (a compile-time guarantee, exercised at run time so the gate sees it).
- [x] A resolved value's buffer capacity equals its length, so no reallocation left an unzeroed predecessor behind.
- [x] `expose_for_delivery` still yields exactly what the source resolved, through both adapters, unchanged.
- [x] Resolution, delivery, refusal, and provenance behaviour are unchanged: the existing secret-resolution suite passes untouched, including `no_durable_record_or_provenance_value_holds_the_secret_or_a_digest_of_it`.
- [x] `giwri_sandbox::DeliveredSecret` and the encoded request satisfy the same drop guarantee.
- [x] The dylint rule flags a `Clone`-deriving secret type and a `String`-backed one, with `ui/` fixtures for both the caught and the sanctioned spelling.

### 2. The value
- [x] Add `zeroize` to `[workspace.dependencies]` with a comment stating why the crate rather than a hand-rolled clear, and take it as a direct dependency of `giwri-engine` and `giwri-sandbox`.
- [x] Reshape `SecretValue` over an exact-capacity zeroizing buffer; remove the derived `Clone`.
- [x] Fix every call site the removal breaks, replacing each copy with a borrow or a deliberate, commented re-resolution.

### 3. The carriers
- [x] `DeliveredSecrets`' environment map holds a zeroizing value rather than a bare `String`.
- [x] `giwri_sandbox::DeliveredSecret` holds one too, and keeps its redacted `Debug`.
- [x] The encoded request buffer is zeroized once the helper has been written to, rather than dropped as an ordinary `String`.

### 4. The regression guard
- [x] Add the dylint rule to `lints/giwri_lints` with its motivating incident cited, per the corpus convention.
- [x] Record the sanctioned-exception spelling beside it, as the other lints do.

### 5. Documentation
- [x] `docs/runtime-environment-and-secret-semantics.md` §8 states what is cleared, what is not, and why the boundary falls where it does.
- [x] `DEFERRED.md`'s SEC-S1 entry moves to Resolved, naming this plan and the commit.

### 6. Validation
- [x] Architecture checks, `cargo fmt --check`, pedantic Clippy with warnings denied, the complete workspace test suite, `scripts/dylint.sh`, all three `cargo deny` policies, and `scripts/coverage.sh`.

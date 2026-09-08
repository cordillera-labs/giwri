# Plan: Property-based testing and fuzzing design

**Date:** 2026-08-30
**Status:** Not Started
**Scope:** A design for property-based testing (proptest) and byte-oriented fuzzing (cargo-fuzz/libFuzzer) across GIWRI's foundational invariants — codec round-trips and canonical-form uniqueness, CAS content-addressing, canonical ordering, decentralized merge idempotence/commutativity, and the crash/interruption model — together with how they fit the repository's gates (100% coverage, `forbid(unsafe_code)`, the self-hosted CI runner) without disturbing them. This is a design to be reviewed and authorized before any implementation; `docs/fault-injection-semantics-and-conformance.md` §"Those belong in GIWRI's own unit, property, fuzz, crash-injection, and integration testing" already anticipates this layer.
**Consumes:** the confirmed PR #40 findings whose whole *class* is a property, not a case — DSH-F1 (a decoder that accepted non-canonical spellings), CDD-F1/F2 (canonical-value invariants), the codec round-trips throughout `giwri-history`/`giwri-engine`/`giwri-definition`, the CAS durability contract (`docs/crash-and-power-loss-durability-contract.md`), and the decentralized merge laws (`docs/decentralized-project-state.md`).
**Does not implement:** anything — this file is the design. It also does not replace the example-based conformance suites (`run_crash_conformance`, `run_*_conformance`); property testing composes with them, it does not fork them.

## 1. Why these two tools, and the boundary between them

- **proptest** — structured, shrinkable properties over *typed* values, run inside ordinary `cargo test`. For invariants a reviewer can state as "for all values of this type, …": round-trips, ordering, merge algebra. Shrinking turns a failure into a minimal counterexample, and a committed regression file re-pins it forever. proptest and the `arbitrary`/`proptest-derive` generators are pure-safe Rust, so `forbid(unsafe_code)` is untouched.
- **cargo-fuzz / libFuzzer** — coverage-guided *byte-oriented* fuzzing of the decoders that face untrusted or storage bytes, where the input space is raw `&[u8]`/`&str` and the bug we most fear is a panic, a hang, or — the DSH-F1 class — a decoder that *accepts* a spelling the encoder would never emit. libFuzzer needs a nightly toolchain and a sanitizer, so the fuzz targets live in their **own crate outside the workspace** (the pattern `lints/giwri_lints` and the coverage instrumentation already establish), leaving the stable workspace, its `forbid(unsafe_code)`, and the coverage gate unaffected.

The dividing line: proptest generates a *value* and checks a law about it; fuzzing generates *bytes* and checks that the parser is total and canonical. The two meet at the single highest-value oracle (§3).

## 2. Property classes (proptest, in-crate)

Each becomes a `proptest!` block in the crate that owns the type, beside its existing unit tests, using an `Arbitrary`/`Strategy` for the domain type.

1. **Codec round-trip.** For every record family and canonical value with a `to_canonical_bytes`/`decode` (or `parse`) pair — `RitualRevision`, `Bloodline`, `Grimoire`, `Waking`, `WakingResult`, `RuntimeResolution(Result)`, `ResolvedInputSet`, `Capture`, tree records, `CanonicalJson`, the projection/realization records — `decode(encode(x)) == x`. This is the DSH-F1 fix generalized from three fixtures to a law.
2. **Canonical-form uniqueness (the fixpoint law).** `encode(decode(encode(x))) == encode(x)`, and — the sharp one — for a decoded value, re-encoding is a *fixpoint*: `encode(x)` decodes to something whose re-encoding is byte-identical. A decoder that admits a second spelling of one value breaks this, which is exactly what DSH-F1 (raw control chars, `-0`), CDD-F1 (duplicate keys), and CDD-F2 (out-of-range integral) each were.
3. **CAS content-addressing.** `load(preserve(bytes)) == bytes`; `digest` is a pure function of `(domain, bytes)`; equal bytes in one domain converge to one object; equal bytes in different domains never share an object; a `Preserved` names bytes that verify.
4. **Canonical ordering.** The UTF-16 code-unit key ordering (RFC 8785 §3.2.3) matches a reference oracle over arbitrary string pairs; `sort_members` is idempotent and total; `RecordId`/observation-id parse/display round-trip and reject non-v7 UUIDs.
5. **Decentralized merge algebra.** Over arbitrary sequences of authoritative records: `HistoryClosure::assemble` is order-independent (any permutation that resolves yields the same closure — the existing example asserts one case; the property asserts all); evidence merge is idempotent (`merge(a, a) == a`) and commutative (`merge(a, b) == merge(b, a)`); merging never collapses divergence by recency (rival Scions/bindings survive), which is the `giwri-decentralized-judgment-bias` invariant as a checkable law.
6. **Tree and scope algebra.** The capture path-scope algebra (`contains`/refine) is transitive and its trailing-slash insignificance holds for arbitrary paths; a publish tree round-trips through its per-OS codec preserving only the flag-governed bits (`docs/portable-tree-and-effect-semantics.md`).
7. **Timing and duration.** `ObservationDuration::between` and `utc_millis` saturate monotonically at both signed bounds over arbitrary inputs (CDD-F3 generalized), and never panic.

## 3. The one oracle both tools share

> **For arbitrary bytes `b`: if a decoder accepts `b`, then `encode(decode(b)) == b`.**

This is the differential property that turns "a decoder accepted a non-canonical spelling" from a bug found by luck into a bug found by construction. It is DSH-F1, CDD-F1, and CDD-F2 as a single law. It runs as a proptest over structured-then-serialized inputs *and* as the libFuzzer oracle over raw bytes (§4), because canonical-byte identity is the load-bearing CAS invariant: two byte spellings of one value would give one value two content addresses.

## 4. Fuzz targets (cargo-fuzz, out-of-workspace `fuzz/` crate)

Each target is a `fuzz_target!(|data: &[u8]| { … })` asserting totality (no panic/hang) and, where an encoder exists, the §3 canonical oracle:

- `CanonicalJson::parse` — raw bytes; assert total, and `parse` → `to_canonical_bytes` fixpoint.
- Every record `decode` (`Waking`, `RitualRevision`, …) — bytes under the family's domain; total + fixpoint.
- `RitualDocument::parse` and the authored-surface (`giwri.toml`) parser — total, and no panic on arbitrary UTF-8.
- `OciReference::parse` / `OciDigest::parse` — total; a parsed reference re-displays to something that re-parses equal.
- The helper protocol `decode_request` / `decode_report` — total over adversarial bytes (this is the engine↔helper trust boundary).
- The store `verify`/recovery walk over a fuzz-constructed object/registry layout — reopen-and-classify never panics and only ever reports one of the contract's valid states.

Each target ships a **seed corpus** (real canonical encodings from the unit fixtures) and a committed **regression corpus** for any crash found.

## 5. Fit with the repository gates

- **Coverage (100% line/function).** proptest tests are `#[cfg(test)]` and count toward coverage like any test; a fixed `ProptestConfig { cases, .. }` and a committed `proptest-regressions/` keep them deterministic so the gate does not flake. The fuzz crate is **excluded from the workspace** (its own `Cargo.toml`, like `lints/giwri_lints`), so it never enters `cargo llvm-cov` and cannot perturb the gate.
- **`forbid(unsafe_code)`.** proptest/arbitrary are safe; the fuzz crate — which links libFuzzer and needs a sanitizer — is outside the workspace and outside the workspace lint table, so the forbid stays absolute where it matters.
- **CI and the self-hosted runner** (`giwri-ci-runner-constraint`). proptest runs inside the existing `cargo test` step, no new job. Fuzzing does **not** join the fast gate (it is unbounded): a short bounded smoke run (`cargo fuzz run <target> -- -max_total_time=60 -runs=…`) can run as a separate, non-blocking job, and a longer campaign is manual/scheduled. cargo-fuzz needs nightly + a sanitizer; whether the self-hosted runner can provide that, or whether the smoke job pins a GitHub-hosted `ubuntu-24.04` (the runner-constraint pattern), is an open decision (§8).

## 6. Dependencies and layout

- `proptest` (+ optionally `proptest-derive`) as a `[workspace.dependencies]` dev-dependency; per-crate `[dev-dependencies] proptest.workspace = true`.
- `arbitrary` with `derive` for the fuzz value generators, shared by proptest strategies where useful.
- A top-level `fuzz/` crate (own workspace, own `Cargo.toml`, `cargo fuzz init` layout), git-tracked, excluded from the root workspace `members`/added to `exclude`, with `cargo-fuzz` documented like `cargo-dylint` is. A `scripts/fuzz.sh` mirrors `scripts/dylint.sh`.
- New deps go through the §5 `cargo deny check` gate (licenses/advisories) as part of adding them.

## 7. Hybrid fuzzing / concolic on the codec leaves — a spike, not a commitment

Coverage-guided fuzzing (§4) is the right tool for the *dispatchers* — a text
protocol like `decode_request` selects an arm by tokenizing (`split(' ')` then a
slice pattern match), and those conditions are string-structural, which pure
symbolic execution handles poorly. Where concolic (concrete + symbolic:
`SymCC`-style, which runs opaque calls concretely and reasons symbolically only
where it can) could add reach is one layer down, on the **codec leaves whose
branch conditions are numeric or character-level** — exactly where the confirmed
PR #40 bugs already lived:

- the canonical-JSON number codec — `CanonicalJson::integral` / `number` /
  `exact_integer` / `serialize_number`, the ±(2^53−1) exact-integer boundary and
  the exponential-form switch (**CDD-F2** lived here);
- the record-body scanner's number and string paths — `whole_number` (`-0`,
  leading zero, i64 fit) and `string` (the `< 0x20` control-character boundary)
  (**DSH-F1** lived here);
- the value parsers `decode_request` calls — `number`, `unescape` (escape at
  end-of-input), `absolute_path` / `view_path` (`.` / `..` / non-leading-`/`);
- `compare_utf16_code_units` — the surrogate-pair ordering edge (RFC 8785 §3.2.3).

A solver constructs these boundary inputs directly; a fuzzer finds them only
stochastically. But **Rust concolic tooling is not turnkey** — `SymCC` + Rust is
usable because it is concolic (it does not choke on the tokenizer), but building
it against heap-heavy `std` code (`String`, `BTreeMap`) is where it may fall
over, and it needs LLVM instrumentation and a toolchain the runner constraint
(`giwri-ci-runner-constraint`) may not welcome. So this is not adopted on
belief; it is **spiked and decided on evidence**.

**The spike (throwaway, time-boxed).**
- Stand up `SymCC` against a minimal Rust harness for **one** leaf (`number` or
  `unescape`) to prove the toolchain builds and runs at all.
- Re-plant the known boundary bugs (**CDD-F2**, **DSH-F1**) as regressions and
  measure whether `SymCC` **independently rediscovers** them — the sharp success
  criterion: if it finds the boundaries we found by hand, it can find the next
  one we miss.
- Run it as a **hybrid** assist to the §4 fuzzer on the number codec and the
  scanner, and measure whether it reaches branches/inputs the coverage-guided
  fuzzer plateaus on within a bounded budget.

**Go / no-go.** Commit to hybrid fuzzing only if the spike shows (a) `SymCC`
builds and runs against these Rust harnesses without disproportionate fighting,
(b) it rediscovers the planted boundary bugs or reaches branches the fuzzer
does not, and (c) the toolchain cost is bearable under the runner constraint —
otherwise the codec boundaries stay covered by property tests (§2, §3) plus
coverage-guided fuzzing, which already retire the DSH-F1/CDD-F1/CDD-F2 classes,
and concolic is recorded as tried-and-declined rather than carried as intent.
The spike itself is throwaway evidence, like the M2 sandbox spike (PR #24): its
output is a recommendation and a report, not merged tooling.

## 8. Open decisions to settle before implementation

1. **Fuzz-in-CI shape.** Smoke-run every target briefly on each PR (needs a nightly+sanitizer host — GitHub-hosted per the runner constraint), or keep fuzzing entirely manual/scheduled with only the seed/regression corpora committed and replayed as ordinary tests on the stable toolchain? The latter needs no nightly in CI and still re-pins every past crash.
2. **Generator ownership.** `Arbitrary` derives on the real domain types (a small `arbitrary` dependency in the production crates, feature-gated) versus hand-written `Strategy`/`Arbitrary` in the test modules only (no production dependency, more code). Leaning to the latter to keep the production dependency surface unchanged — consistent with the `cargo-deny` discipline just added.
3. **Scope of the first slice.** Recommend starting with the §3 oracle over the canonical-JSON and record decoders (it retires the DSH-F1/CDD-F1/CDD-F2 *classes*), plus the CAS round-trip, before the merge-algebra and crash-model properties, which are richer and need more generator machinery.

## Implementation checklist (deferred until authorized)

- [ ] _(deferred)_ Settle §7 decisions with the maintainer.
- [ ] _(deferred)_ Slice 1: proptest for the §3 canonical oracle + §2.1/§2.3 round-trips (canonical JSON, record decoders, CAS), with committed regression files; wire `proptest.workspace`.
- [ ] _(deferred)_ Slice 2: the out-of-workspace `fuzz/` crate, seed corpora for the §4 decoders, `scripts/fuzz.sh`, and the replay-as-test path on stable.
- [ ] _(deferred)_ Slice 3: merge-algebra (§2.5) and crash-model (§2 + recovery) properties.
- [ ] _(deferred, evidence-gated)_ Spike (§7): time-boxed SymCC evaluation on one codec leaf, with the CDD-F2/DSH-F1 bugs re-planted, then a go/no-go recommendation on hybrid fuzzing — throwaway, not merged unless the evidence says commit.
- [ ] _(deferred)_ Docs: an `engineering-rules.md` section placing property/fuzz beside the dylint and cargo-deny gates, and the `fault-injection` doc's existing forward reference made concrete.

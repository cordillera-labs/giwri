# Plan: Dogfood prerequisites: authored scratch, Nix CA default, rerunnable Nix refusals, a clearer unmapped warning

**Date:** 2026-12-04
**Status:** Not Started
**Scope:** Four small, independent changes that step 0 of `2026-12-02-review-fix-loop-dogfood.md` found a real workload needs. Each is an owner decision of 2026-12-04:
1. A Summon may author its scratch byte ceiling.
2. A Nix Runtime whose output carries a CA bundle exports it by default.
3. A `nix_installable_unrealized` refusal records a command short enough to survive the 256-character provider-text limit, so it can be rerun.
4. The `capture_unmapped` warning asks the author for an explicit decision and says why GIWRI won't guess.

**Consumes:** `docs/waking-resource-ceiling-semantics.md` §4, §8 (the scratch row) and §9; `crates/giwri-engine/src/resource_ceilings.rs`; `crates/giwri-grammar/src/byte_limit.rs`; `crates/giwri-engine/src/hermetic_provider.rs` (the N4 `PATH` contribution); `crates/giwri-engine/src/hermetic_store_resolution.rs` ("A refusal detail is GIWRI's own words"); `crates/giwri-engine/src/runtime_realization.rs` (`PROVIDER_TEXT_LIMIT`); `crates/giwri-cli/src/capture_warning_report.rs`; `docs/runtime-environment-and-secret-semantics.md`; `docs/authored-surface-schema.md`.
**Unblocks:** steps 1–3 of `2026-12-02-review-fix-loop-dogfood.md`.
**Does not implement:**
- an authored *entry* ceiling: the entry bound also caps the watchdog's walk cost (`waking-resource-ceiling-semantics.md` §8), so it stays engine policy;
- a Ritual- or Runtime-level scratch default;
- an operator hard maximum on authored ceilings;
- the pinned execution policy (`2026-09-06-pinned-execution-resource-policy.md`);
- recording Nix's stderr anywhere: the credential law stands;
- any CA defaulting for OCI or sourceless Runtimes;
- any change to which paths Capture admits.

## 1. Design

### 1.1 Authored scratch ceiling (owner: "the sandbox scratch limit should be configurable in the ritual")

- **Spelling:** `scratch = "<n><unit>"` on a Summon, beside `timeout`. It uses the existing `ByteLimit` grammar (`B`/`KiB`/`MiB`/`GiB`, one spelling per value, located errors), so it is a sibling of the slot `limit`, not a new grammar. It is a Summon key for the reason `timeout` is: the bound belongs to one attempt, not to the reusable environment.
- **Resolution:** an authored value replaces `DEFAULT_SCRATCH_BYTES` for that Summon's Wakings. The entry bound stays `DEFAULT_SCRATCH_ENTRIES`. The effective value is already an envelope member (`scratch_bytes`), so it is recorded and in the reuse key with no new member. A Waking that omits the key records the default exactly as today.
- **Identity:** the key joins normalized-Ritual identity only when present. Omitting it is byte-identical to today, so it is an additive field under `giwri_schema` `0.6.0` (pre-1.0 policy, #178).
- **Unsandboxed backend:** an authored value is recorded, and the dimension stays `not_established`, as for the default.
- **Tests and docs:** the grammar test `the_authored_surface_admits_no_resource_table_beyond_timeout_and_the_slot_limit` pins the absence on purpose; it is moved to admit `scratch` deliberately. §8's table row changes from "not authored in V1" to "authored per Summon (bytes), default from policy", and `authored-surface-schema.md` documents the key.

### 1.2 Nix CA bundle by default (owner: "mysterious network failures won't be clearly a config issue to users")

- **Contribution:** when the realized output contains `etc/ssl/certs/ca-bundle.crt`, the Nix provider contributes `SSL_CERT_FILE` and `NIX_SSL_CERT_FILE` pointing at it, beside `PATH`. Like `PATH`, this composes beneath the Runtime's authored `env`, so an author who states either wins.
- **Why this isn't guessing:**
  - It reads the realized *output's* own path, as `PATH` reads its `bin`, and names no other closure member.
  - `etc/ssl/certs/ca-bundle.crt` is nixpkgs' own `cacert` convention, which `NIX_SSL_CERT_FILE` exists to point at.
  - It is the realization's trust store, never the host's, so the 2026-12-03 law (GIWRI copies no host trust state) holds.
- **Docs:** the N4 comment in `hermetic_provider.rs` and the matching doc text ("the whole of what this provider contributes … `PATH`") are amended to name both contributions and the condition.
- **Absent bundle:** an output without the bundle contributes `PATH` alone, as today.
- **Identity:** the contribution is part of the realization's recorded environment, so `why` shows it.

### 1.3 Rerunnable `nix_installable_unrealized`

- **The defect:** the detail renders the full `nix build` argv, including the `--out-link` path under `.giwri/runtime/nix-held-roots/…`. For an ordinary project path that exceeds `PROVIDER_TEXT_LIMIT` (256), so the detail is cut mid-argument and the module's own promise fails: "what an operator does … is run the rendered command, which is exact". (Observed: `… --print-out-paths --no-write-l`.)
- **The fix:** the detail names what an operator reruns, not the engine's private invocation. That means the exit status, plus `nix build --no-link` and the installable, run from the project root. The installable is already its own provenance fact (`source`), so the detail can refer to it rather than repeat it.
  - If even that cannot fit (an installable near its 256-character cap), the detail says so in fixed words rather than being cut.
  - Nix's stderr stays unread: the credential law in `hermetic_store_resolution.rs` is unchanged.
- **Other refusal codes:** the same audit covers every refusal detail this module composes (`OVERDUE`, `OVERSAID`, `INTERRUPTED`, `STORE_PATH_UNREAL`, …). Any that renders the argv gets the same treatment.

### 1.4 The `capture_unmapped` warning (owner: steer the author toward a specific decision)

Owner rationale, 2026-12-04:
- **No guessing from names:** `/.*` is not a pattern that universally means "outside source control", so GIWRI does not infer exclusion from a leading dot or from `.gitignore`, and expects the project config to be explicit.
- **No casual inclusion:** persisting build directories into CAS is usually a mistake.

The message should carry both points, briefly. Proposed:

> `'<path>' is not named by this project's [capture] grant, so it was neither captured nor inspected. GIWRI does not infer this from dot-names or .gitignore. Add it to capture.include if a Ritual reads it, or to capture.exclude if it is local state or build output that should not be persisted.`

The code and location are unchanged. Only the text changes, so the machine contract holds.

## 2. Implementation checklist

### Step 1: tests first (red)

- [ ] 1.1 Grammar: `scratch = "4GiB"` parses to 4 GiB on a Summon; an invalid spelling (`"4GB"`, `"0MiB"`, `"1.5GiB"`, a bare number) is a located error at `ritual.summon.<name>.scratch`; an omitted key leaves normalized-Ritual bytes unchanged (identity pin); the absence-pin test now admits exactly `timeout`, the slot `limit` and `scratch`.
- [ ] 1.2 Engine: an authored `scratch` becomes the Waking's effective `scratch_bytes` on the envelope with entries still the default; two Summons differing only in `scratch` have different reuse keys; an omitted key resolves to `DEFAULT_SCRATCH_BYTES`.
- [ ] 1.3 Real sandbox (`GIWRI_REQUIRE_SANDBOX`): a Summon authored `scratch = "2GiB"` writes 1.5 GiB to `/tmp` and resolves; the same payload under the default is stopped `scratch_limit_exceeded`.
- [ ] 1.4 Nix provider: an output carrying `etc/ssl/certs/ca-bundle.crt` contributes `SSL_CERT_FILE` and `NIX_SSL_CERT_FILE` to that path; one without it contributes `PATH` alone; an authored `SSL_CERT_FILE` wins.
- [ ] 1.5 Nix refusal: a refusal for a project whose root path is long (over 200 characters) records a detail within `PROVIDER_TEXT_LIMIT` that names a complete, rerunnable command; no detail contains an `--out-link` engine path; an installable near the 256 cap yields the fixed-words form, not a cut one.
- [ ] 1.6 CLI: the `capture_unmapped` warning carries the new text, with code and location unchanged.
- [ ] 1.7 Confirm each new test fails for the stated reason before implementing.

### Step 2: implement (green)

- [ ] 2.1 Grammar and normalization for `scratch`; resolution in `resource_ceilings.rs`.
- [ ] 2.2 The Nix CA contribution and its comment and doc amendments.
- [ ] 2.3 The refusal-detail rewrite and audit.
- [ ] 2.4 The warning text.
- [ ] 2.5 Docs: `authored-surface-schema.md` (the `scratch` key), `waking-resource-ceiling-semantics.md` §8 and §9, `runtime-environment-and-secret-semantics.md` (Nix environment contribution), and any doc quoting the old warning text.

### Step 3: validation

- [ ] 3.1 Re-run the dogfood step 0.3 probe without the `SSL_CERT_FILE` workaround, and the step 0.4 probe with an untracked flake (to read the new refusal). Record both in the dogfood plan.
- [ ] 3.2 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`, plus `scripts/dylint.sh` and `scripts/portable-check.sh` (which `check.sh` does not run), all passing. Run `cargo clean` after.

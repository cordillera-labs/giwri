# Plan: STDIO as immutable-value adapters — `stdin`, stream slots, and default failure evidence

**Date:** 2026-09-05 (v4; v2–v4 each revised after an Opus-tier plan review the same day; v3's review verdict was "ready after listed changes", all folded in here)
**Status:** Not Started
**Scope:** Implement the frozen one-way STDIO boundary of `docs/state-transition-and-dataflow-semantics.md` §3.1 in both of its modes. **Semantic capture:** an additive authored surface at `giwri_schema = "0.3.1"` — a Summon-level `stdin = { from = "<producer>.<slot>" }` materializing one declared immutable file value as the payload's ephemeral standard input, and a second slot output adapter, `slots.<name> = { stream = "stdout" | "stderr", kind = "file" | "collection", limit = "<bytes>" }`, beside the existing `path` adapter. **Diagnostic capture:** a command Waking's stdout and stderr not claimed by a slot are drained by the engine by default into a bounded head+tail fragment that becomes failure evidence when the Waking fails and is dropped when it resolves; the authored key `diagnostic_capture = "retain" | "discard"` overrides an effective default **derived from declared authority** — `discard` when the resolved Runtime declares any `secrets`, `retain` otherwise. Both modes share one transport owned by `giwri-sandbox`: engine-created FIFOs, opened for write by the helper pre-pivot in the place `OutputRouting::File` is opened today, drained beside `Supervised` by bounded readers with `take(limit + 1)` backpressure, so every capture ceiling is enforced rather than observed and every effective ceiling is recorded in the `EnvelopeSummary`. A Waking that loses observation while the engine is alive records a diagnostic-only `StdioFragment` (its own record family, referencing the Waking) from the attempt's `finish` error paths; one lost to engine death records nothing, and `why` says so from the recorded capture modes.
**Consumes:** `docs/state-transition-and-dataflow-semantics.md` §3.1 and §3; `docs/control-execution-semantics.md` (incl. `:136`, which already authorizes diagnostic retention of partial capture); `docs/authored-surface-schema.md` (`ambiguous_retry` derivation ~172, bump rule ~97, static routability ~315); `docs/waking-resource-ceiling-semantics.md` (§4 defaults, §5 retry/reuse, §8, §9 enforce-or-refuse, §11 obligations 7 and 12); `docs/effect-ambiguity-and-retry-semantics.md`; `docs/persistence-schema-freeze-requirements.md` (~41 atomicity group; ~178 same-identity/different-body; ~400-410); `docs/runtime-environment-and-secret-semantics.md` (§8.0; ~655); `docs/packaging-and-host-integration.md` (protocol version history ~215-256; AppArmor profile); `docs/retention-residency-and-archive-semantics.md`; `docs/payload-release-and-cremation-semantics.md`; `DEFERRED.md` STDIO entry (~208-222) and the ceiling entry's STDIO clause; `crates/giwri-core/src/record.rs` (`RecordKind`, `ALL` = 25, keyword row ~315, registry-standing inventory ~341-400; `BoundaryFailure` as the annotation-family precedent ~92-95); `crates/giwri-exec/src/boundary_failure.rs` (the precedent family, end to end); `crates/giwri-sandbox` (`spec.rs` `:317-329`, `:763`; `protocol.rs` `:96`, `:1158-1171`; `supervision.rs` `:34`, `:196-262`; `boundary.rs` `:205-210`; `unsandboxed.rs`; `lib.rs` `:89-96` cfg gating; `bin/giwri-sandbox-helper.rs` `:203`, `:236`, `:274-293`); `crates/giwri-exec` (`waking.rs` `:55-60`, `:464-473`, `finish`; `activation.rs` `:57`, `:363-365`; `slot_observation.rs` `:311`; `exec_records.rs` `:132-215`; `terminal.rs` `:139-150`; `input_resolution.rs` `:275-283`; `secret_placement.rs` `:164-310`; `hermetic_store_tooling.rs` `:919-923`, `:963-990`, `:1058-1117`; `Cargo.toml` `:66`, `:89-97` posix vocabulary rule); `crates/giwri-definition` (`ritual.rs` `:590`, `:614-624`, `:861`, `:990-1017`, `:1074-1080`, `:216`; `document.rs` `:367-383`, `:904-911`; `elaborated_graph.rs` `:476`; `authored_duration.rs` `:177-183`; `worked_example.rs`); workspace `Cargo.toml` `:78-88` (`nix` features), `:111`.
**Unblocks:** command producers for expansion sites without temp files; failure analysis of any failed non-secret Waking from its retained streams; test-contract-assessment rows 18/19 STDIO clauses; ceiling doc §11 obligation 12; the M2 roadmap bullet; removal of the STDIO DEFERRED entry and the ceiling entry's STDIO clause; the forward reuse constraint M3 substitution inherits.
**Does not implement:** live streaming, pipe edges, or any inter-Waking channel; NDJSON/JSONL; `kind = "tree"` from a stream; a collection delivered as stdin bytes; `evidence-from` as a stdin source; the operator (non-durable) channel for provider tool diagnostics; the generic authored resource-ceiling vocabulary; a `limit` on `path` slots; two slots on one stream; reuse substitution (`plan_reuse` is a `const fn` `Miss`); a fault-injection family for capture overflow; the aggregate writable-storage bound (R0 of the ceiling entry); what an empty population means downstream (M4); any inherited-descriptor transport (the `spec.rs:317` decision stands); reclamation *code* for the new family beyond classing it (see D9).

## Decisions

| # | Question | Decision |
|---|---|---|
| D1 | stdin spelling | Summon-level key `stdin = { from = "<producer>.<slot>" }`, **not** an `input` entry and **not an input binding** (`ResolvedInput` mandates `target`/`access`, `input_resolution.rs:275-283`; every binding contributes a projection at its target; stdin has neither). It derives a dataflow **edge** — scheduler, `--why`, and the "`from` is routable only on `resolved`" static check (schema doc ~315) all apply — and a resolved value recorded as `ResolvedInputSet.stdin: { source: ValueSource, provenance: RecordId, slot: Name, value: ImmutableValue }`. One table, not a list. Source slot must be `kind = "file"`; `tree`/`collection` sources and the `evidence-from` form are located errors. `stdin` **and `diagnostic_capture`** on a Capture or Publish Summon join both arms of `CommandFieldOnBoundarySummon` (`ritual.rs:990-1017`). |
| D2 | Semantic byte ceiling | Slot contract field `limit` on stream slots, layered like `timeout`: normalized and elaborated records carry it only when authored (`elaborated_graph.rs:476`); the executor supplies `DEFAULT_CAPTURE_LIMIT` beside `DEFAULT_CEILING` (`activation.rs:57`) and records the effective value in `EnvelopeSummary`. Ceiling doc §4 asks defaults to come from pinned execution policy; a build constant is the same exposure the existing wall-clock default carries, and the doc update says so explicitly rather than leaving §4 apparently unmet. |
| D3 | Empty stream, `file` | Valid: the empty file value. |
| D3a | Empty stream, `collection` | Stream adapter only: zero bytes is `[]` (canonical JCS). Recorded once on `StreamFact` (`retained_bytes = 0`, `mode = semantic`); `why` joins it to the candidate. The slot-candidate map is **not** widened (freeze doc ~404). Path adapter unchanged: an existing empty file stays `contract_failed` / `SlotFailure::AdapterRefused` (keyword `slot_adapter_failed`). Asymmetry stated in the collection-slot section. |
| D4 | One stream, one slot | Validation error otherwise; `2>&1` in the command is the documented escape hatch. |
| D5 | Schema version | `0.3.1` (additive ⇒ patch). Acceptance is equality with `SCHEMA_VERSION` (`document.rs:367-383`): every fixture and test document moves to `0.3.1`; a `0.3.0` document is a located `UnsupportedSchemaVersion`; `SCHEMA_TABLE` gains a row (`len` 8 → 9, per-row assertions at `document.rs:904-911` move). |
| D6 | Failure-stream evidence | `EvidenceRetention` stays the retention **policy**, applied where `harvest_evidence` is gated today. Stream evidence is a new `WakingResult.stdio` member written by terminalization and gated by that policy. A slot-claimed stream is an output, not evidence: on failure its partial bytes are retained under `EvidenceRetention` alone; `diagnostic_capture` never touches it. |
| D7 | Unclaimed streams and the opt-out | Diagnostic capture by default for non-secret Wakings. Key `diagnostic_capture = "retain" \| "discard"`, Summon-level, optional; `[ritual] diagnostic_capture` supplies a Ritual-wide setting (this *is* new relative to `ambiguous_retry`, which is Summon-only, `ritual.rs:861` — the Ritual level exists for the storage-budget use case). **Precedence, pinned by test:** explicit Summon value > secret-derived `discard` > Ritual value > `retain`. A Ritual-level `retain` therefore cannot silently re-enable retention for a secret-declaring Runtime; only an explicit Summon value can, which is the deliberate per-command decision the rationale requires. Derivation lives beside `effective_ambiguous_retry` (`ritual.rs:1074-1080`), which already has the resolved `RuntimeDefinition` in hand (`secrets`, `ritual.rs:216`). Normalized keeps the key only when authored; elaborated records the effective value always. `discard` keeps `OutputRouting::Discard` unchanged — no FIFO, no reader. |
| D8 | Transport | **Engine-created FIFOs.** `OutputRouting::Pipe(PathBuf)`. **`giwri-sandbox` owns the whole transport**: it creates the FIFO (`nix::unistd::mkfifo`, safe — `fs` is already a workspace `nix` feature, `Cargo.toml:78-88`; the moved drain additionally needs `poll` and `fcntl`, today reachable only via `giwri-exec`'s `posix` edge (`giwri-exec/Cargo.toml:66`) — add them to the **workspace** `nix` entry explicitly), opens the read end `O_RDONLY \| O_NONBLOCK` before spawning the helper, and drains it on a reader thread living beside `Supervised` so breach, grace, and group-end are decided in one loop exactly as `HostInstallation::wait`/`settle` does (`hermetic_store_tooling.rs:963-990`). The helper opens the write end pre-pivot with **`OpenOptions::new().write(true)` — not `File::create`** (an `O_CREAT` would silently make a regular file if the FIFO were missing) at the existing `open()` site (`giwri-sandbox-helper.rs:274-291`, before `MS_PRIVATE` `:293`, pivot, Landlock, seccomp), so the "opened before the pivot" comment stays true and the `spec.rs:317-329` decision is untouched; the AppArmor profile's `file rwlkm /{**,}` already covers it. **No-writer-yet EOF:** a FIFO with zero writers reports `POLLHUP`/`read == 0`, which the existing drain treats as end of stream (`hermetic_store_tooling.rs:1104-1106`); the engine therefore also holds its own `O_WRONLY` end until the helper's `Ready`/started marker arrives, then closes it — so EOF means the payload tree closed. Pinned for both no-writer-yet and never-a-writer (spawn failure; the give-up flag ends the read). No `unsafe` (`Cargo.toml:111`). |
| D8a | Completing and ordering | Semantic readers `take(limit + 1)`; the admitted overshoot is `limit + 1` bytes plus one pipe buffer (64 KiB default on Linux), stated in the ceiling doc. **Breach outranks** (the in-repo precedent, `hermetic_store_tooling.rs:919-923`): the group was ended for it, so the recorded exit is the engine's doing; the reader **keeps the read end open until the group has ended** so the payload never takes `SIGPIPE` and a `Signalled(13)` is never misattributed to it. "First cause wins" from v3 is withdrawn. Stream completion: stage 2 is PID 1 of the PID namespace (stage 1 unshares `CLONE_NEWPID` `:203`, spawns stage 2 `:236`; stage 1 holds no write end), so its exit closes every descendant write end; the unsandboxed path adds "child exited, stream still open → bounded grace → end group" in the same `Supervised` loop, a no-op for the helper path (pinned). `SandboxHandle::wait` returns the drained streams alongside `TerminalOutcome` (`boundary.rs:205-210`). FIFO creation failure refuses **before launch** (ceiling doc §9, §11 obligation 7) with `DetailCode::CaptureUnenforceable`. |
| D9 | Lost-observation fragment | Recovery writes nothing; `ambiguous.rs` holds no bytes. The bytes live in `AttemptedOutcome`, which is moved into `finish` at `waking.rs:464-473` — the `map_err` that builds `ExecutionFailure::Unobserved` sees only `waking_id` and an `ObservationFailure`. So the fragment is written **inside `finish`'s error paths**, which hold `attempted`, `self.content`, `self.registry`, and `waking.waking()`. **Own identity:** a `RecordId` of a new `RecordKind::StdioFragment` that *references* the `WakingId` — never the Waking's own id (two bodies under one id is same-identity/different-body, freeze doc ~178). Precedent and template: `RecordKind::BoundaryFailure` / `boundary_failure.rs` ("additive beside the disposition… annotation, never control", `record.rs:92-95`). Written outside the terminal-fate atomicity group (freeze doc ~41) and documented as such. Named case: `ObservationFailure::Record` means the store just refused the terminal group; the fragment write is attempted anyway and its own failure is logged, not escalated. Engine-death ambiguity has no fragment — the normal case; `why` reports "no fragment survived" from the recorded modes. Reclamation: the family is **classed** with failure evidence in the two retention docs; no reclamation code exists for any evidence class today, and none is added here. |
| D10 | Storage placement | `PlacementBoundary` (`secret_placement.rs:164-230`) is path-generic and is reused for the FIFO directory, spill files, and the stdin file. `EphemeralSecretDirectory` (`:279-310`) is secret-specific (name prefix, mode, unsandboxed-only) and is **not** reused; a sibling `EphemeralCaptureDirectory` with its own prefix is added under the same boundary, present for both sandboxed and unsandboxed paths (the sandboxed secret facility is an in-sandbox tmpfs and offers no host directory to borrow). Owner-only, outside every declared scope, never a harvest candidate, removed under `CleanupOutcome`. |
| D11 | Resident memory | Readers buffer in memory up to `DIAGNOSTIC_BUDGET_BYTES`; a semantic capture beyond that spills to a file under D10 and is content-addressed from there at the terminal boundary. |

### Pinned constants (execution policy, not authored, not identity)

- `DEFAULT_CAPTURE_LIMIT = 64 MiB`.
- `DIAGNOSTIC_HEAD_BYTES = 64 KiB`, `DIAGNOSTIC_TAIL_BYTES = 64 KiB`; `StreamFact.limit_bytes` for a diagnostic stream records their **sum** (128 KiB), and the two parts are separately content-addressed.
- One `POLL_INTERVAL` and one completion-grace constant in `giwri-sandbox` (reconcile `supervision.rs:34` 2 ms with `hermetic_store_tooling.rs:663` 20 ms; justify the choice in the doc comment).
- `limit` grammar: positive decimal count then `B` / `KiB` / `MiB` / `GiB`, nothing else; separate scanner from `AuthoredDuration` (`:177-183`).

## Recorded shapes (persistence; all additive, strict-decoded, fixture-pinned)

- **`EnvelopeSummary`** gains `stdout`/`stderr`: `{ mode: "semantic" | "diagnostic" | "discard", limit_bytes }`; retry preserves.
- **`WakingResult.stdio`**: `{ stdout: StreamFact, stderr: StreamFact }`, `StreamFact = { mode, complete, truncated, retained_bytes, limit_bytes, head: Option<ContentId>, tail: Option<ContentId> }`. Semantic: `head` = capture, `tail` absent. Diagnostic: separate `head`/`tail` so the discontinuity is structural; `tail` absent when nothing was dropped. Both absent for resolved diagnostic streams and for `discard`.
- **`DetailCode`**: `StdioCaptureLimitExceeded` (`stdio_capture_limit_exceeded`) and `CaptureUnenforceable` (`capture_unenforceable`, pre-launch, no spawn — `secret_unresolved`'s reasoning, `terminal.rs:139-145`). `ALL` 12 → **14**. Diagnostic truncation produces neither.
- **`StdioFragment`** family: new `RecordKind` variant (`ALL` 25 → 26), keyword row, registry-standing inventory entry, encode/decode/admission, `why` family read (`why_execution_command.rs:~631`); body = `waking: WakingId` + two `StreamFact`s with `complete = false`.
- **`ResolvedInputSet.stdin`**: optional, shape per D1.
- **Protocol v5**: `OutputRouting::Pipe`, `InputRouting`; `PROTOCOL_VERSION` 4 → 5 (`protocol.rs:96`); the mismatch test interpolates the constant and uses 99 as the foreign version (`:1158-1171`) — it needs no edit, and the packaging doc's version-history prose gains the v5 paragraph.

## Docs to update (before code)

1. `authored-surface-schema.md` — `stdin`, `diagnostic_capture` (derivation + precedence beside `ambiguous_retry`'s), stream adapter, `limit`, D3/D3a/D4, `timeout` bullet corrections, table row `0.3.1` + bump sentence, `[ritual] diagnostic_capture` beside `default-runtime`, worked example.
2. `state-transition-and-dataflow-semantics.md` — §3.1 both modes, empty-stream rules, `limit` as slot contract; §3 stdin-is-an-edge amendment.
3. `waking-resource-ceiling-semantics.md` — envelope members; FIFO backpressure and the stated overshoot; breach-outranks; `capture_unenforceable` under §9/§11-7; §11-12 discharged; §4 note on the build-constant default; §8 STDIO clause closed, aggregate not; §5 forward reuse constraint.
4. `control-execution-semantics.md` — drain is part of the attempt; `finish` writes `StdioFragment` on lost observation; engine death writes nothing.
5. `effect-ambiguity-and-retry-semantics.md` — fragment is diagnostic-only.
6. `persistence-schema-freeze-requirements.md` — discharge ~407; add both codes, the `StdioFragment` family (outside the atomicity group, own identity referencing the Waking), envelope/result widenings.
7. `runtime-environment-and-secret-semantics.md` — durable-fragment consequence; derived `discard`; precedence.
8. `packaging-and-host-integration.md` — protocol v5 paragraph; note AppArmor needs no change.
9. `retention-residency-and-archive-semantics.md`, `payload-release-and-cremation-semantics.md` — class `StdioFragment` and `WakingResult.stdio` content with failure evidence.
10. `architecture-test-contract-assessment.md` rows 18/19; `technical-spec.md` (~72, ~273); `execution-sandbox-isolation.md` (~49); `waking.rs` module header `:55-60` ("records no terminal fact" — still true; add "may record a diagnostic fragment").
11. `DEFERRED.md` STDIO entry: architecture-decision paragraph updated now (FIFO within the same decision); entry and the ceiling entry's STDIO clause resolved in Phase 7. `roadmap.md` M2 in Phase 7.

## Design by layer

**Definition.** `SummonDeclaration` gains `stdin`, `diagnostic_capture`; `RitualDeclaration` gains `diagnostic_capture`; `effective_diagnostic_capture(&self, ritual: Option<..>, runtime)` beside `effective_ambiguous_retry` with D7 precedence. `SummonSlot.adapter: Option<Adapter>` — `None` is Capture's required pathless slot (`ritual.rs:1005`); `observe_slots`'s `.expect(..)` (`slot_observation.rs:311`) becomes a match. Command slots name exactly one adapter; Capture slots refuse `stream` (located error beside `CaptureSlotPath`); Gather already refuses `stream` via `reader.finish()` (`ritual.rs:614-624`) — pinned, no new kind. `kind = "stream"` refusal keeps its test with a hint. `SCHEMA_VERSION`, `SCHEMA_TABLE` (+ `:904-911`), `worked_example.rs`, fixtures → `0.3.1`.

**Sandbox (owns the transport).** New module `capture.rs` (cfg `target_os = "linux"` like `supervision`, `lib.rs:89-96`; `spec`/`protocol` stay portable) holding: the bounded `poll` drain moved from `hermetic_store_tooling.rs` (`:1058-1117`) as **step 1, behaviour-preserving, pinned by the provider transport's existing tests**; then, additively, the semantic `take(limit+1)` mode, the diagnostic head+tail mode, D11 spill, and the engine-held `O_WRONLY` end. `Supervised` gains the readers' breach flag and the completion grace in its one loop (`supervision.rs:196-262`); `terminate_group` stays private but is reachable from that loop; `Supervised::drain` (`:246`, protocol channel) untouched. `SandboxHandle::wait` returns streams + `TerminalOutcome`. `OutputRouting::Pipe`, `InputRouting { Null, File }` (helper opens stdin pre-pivot as a separately staged `Streams` descriptor — stage 2's stdin is the protocol request), `validate` (`spec.rs:763`) covers all paths. The provider transport in `giwri-exec` imports the moved drain via its `posix` vocabulary (`giwri-exec/Cargo.toml:89-97`).

**Execution.** Launch: modes from the elaborated Summon and effective `diagnostic_capture`; envelope members; `EphemeralCaptureDirectory` under `PlacementBoundary`; `CaptureUnenforceable` if FIFO/stdin creation fails. Terminal boundary: resolved → semantic captures observed via `Adapter::Stream` (`file` incl. empty; `collection` incl. empty → `[]`; malformed → `AdapterRefused`, the only `SlotFailure` a stream produces — doc comment updated), diagnostic fragments dropped; failed → `WakingResult.stdio` under `EvidenceRetention`; lost observation → `StdioFragment` from `finish`'s error paths. CLI `why`/`inspect`/`--json`: modes, ceilings, `StreamFact`s with the empty-capture join, stdin edge, `StdioFragment`, "no fragment survived".

## Implementation checklist

### 1. Tests first (red)

Definition:
- [ ] `stdin` parses at `0.3.1`; list form refused; `stdin` **and** `diagnostic_capture` on Capture/Publish → `CommandFieldOnBoundarySummon` (both arms)
- [ ] `stdin.from` → `file`: one edge, no projection, conflict/overlap walks blind, static routability applies; → `tree`/`collection`: located error; → unknown: existing error; `evidence-from` refused
- [ ] command slot `stream`; `path`+`stream` refused; neither refused; unknown stream name refused; `kind = "stream"` refused with hint; `kind = "tree"` refused; D4
- [ ] Capture slot `stream` → new located error; Gather slot `stream` → unknown-key error (pinned); Publish unchanged
- [ ] `limit` grammar matrix; canonical rendering; separate scanner
- [ ] `limit` layering authored-only in both records
- [ ] `diagnostic_capture` precedence: Summon explicit > derived `discard` > Ritual > `retain` — including Ritual `retain` + secret Runtime ⇒ `discard`, and Summon `retain` + secret Runtime ⇒ `retain`; normalized authored-only; elaborated effective
- [ ] `SCHEMA_VERSION`/`SCHEMA_TABLE` `0.3.1` (`len` 9, per-row assertions); `0.3.0` → located `UnsupportedSchemaVersion`; `worked_example.rs` exercises stdin + stream collection slot

Sandbox (`capture.rs`, `spec.rs`, `protocol.rs`, `supervision.rs`, `unsandboxed.rs`, `boundary.rs`, `tests/kernel_isolation.rs`):
- [ ] moved drain: provider-transport tests pass unchanged (step 1); one `POLL_INTERVAL`
- [ ] FIFO reader in-crate unit tests (mkfifo + `/bin/sh` writer, no kernel specimen): no-writer-yet does not EOF; never-a-writer ends by give-up; writer close after engine drops its `O_WRONLY` end is EOF; `take(limit+1)` breach; head+tail window with `truncated`; spill beyond `DIAGNOSTIC_HEAD+TAIL`
- [ ] breach outranks: read end held open until group ended; recorded outcome is not `Signalled(13)`
- [ ] protocol v5 round-trips `Pipe` and `InputRouting`; `validate` refuses relative/absent paths
- [ ] kernel specimen: stdin bytes exact, host path unseen; streams arrive through FIFOs; a descendant outliving the payload does not hold the write end past stage 2's exit
- [ ] unsandboxed: same bytes; child-exit-with-open-stream ends after grace with group ended; helper path unchanged by the grace step
- [ ] `SandboxHandle::wait` returns streams + outcome

Execution:
- [ ] `EnvelopeSummary` members for all three modes; retry preserves; strict decode (fixtures)
- [ ] resolved semantic `file`: content value; empty → empty file; unclaimed stderr fragment dropped
- [ ] resolved semantic `collection`: array → canonical; malformed → `AdapterRefused`; empty → `[]` with `retained_bytes = 0`; literal `[]` → 2; path adapter empty file still `AdapterRefused`; candidate canonical bytes unchanged (fixture)
- [ ] stdin: exact bytes; absent → `/dev/null`; under `EphemeralCaptureDirectory`; never in view / harvest; removed under `CleanupOutcome`; `ResolvedInputSet.stdin` with source+provenance, absent when undeclared
- [ ] failed, no slots, `retain`: both fragments; `truncated` false/true; `head`+`tail` distinct; `limit_bytes` = 128 KiB
- [ ] failed with stream slot: partial in `head`, `complete = false`, no candidate; unaffected by `discard`
- [ ] derived `discard` (secret Runtime, no key): secret echoed to stderr on failure → no content in CAS; Summon `retain` retains; Ritual `retain` does not
- [ ] `discard` → `OutputRouting::Discard`, no FIFO
- [ ] `OnlyWhenResolved`: facts recorded, content absent
- [ ] semantic overflow → `stdio_capture_limit_exceeded`; `complete = false`; retained ≤ `limit+1`; no candidate; breach outranks a simultaneous wall-clock expiry
- [ ] diagnostic truncation yields neither code; `ALL` 14; keywords round-trip; decode accepts
- [ ] FIFO/stdin creation failure → `capture_unenforceable`, no spawn
- [ ] `StdioFragment`: `RecordKind::ALL` 26; keyword; registry-standing inventory; encode/decode/admission; own `RecordId` referencing the `WakingId`; written from `finish`'s error paths (`Unobserved` returned); recovery renders it, writes nothing (existing tests green); not a candidate; `ObservationFailure::Record` case attempts the write and logs its own failure
- [ ] engine-death ambiguity: no fragment; `why` says "no fragment survived"
- [ ] CLI `why`/`inspect`/`--json` pinned

### 2. Documentation
- [ ] items 1–10 (Phase-7 parts excepted); DEFERRED architecture paragraph (item 11, first half)

### 3. Definition layer (green)
- [ ] types, derivation + precedence, `Option<Adapter>`, `ByteLimit`
- [ ] parsing, located errors, boundary-Summon refusals (both keys), hint
- [ ] validation, edge derivation, static routability
- [ ] normalization/elaboration layering
- [ ] `SCHEMA_VERSION`, table row + assertions, `worked_example.rs`, fixture sweep
- [ ] static plan / `inspect` / `why`

### 4. Sandbox transport (green)
- [ ] workspace `nix` features `poll`, `fcntl` explicit; `capture.rs` cfg-gated; drain moved (step 1) and provider transport re-pointed
- [ ] FIFO create/open ordering, engine-held write end, modes, spill, breach-outranks hold-open
- [ ] `Supervised` loop: breach + completion grace; `SandboxHandle::wait` shape
- [ ] `OutputRouting::Pipe`, `InputRouting`, protocol v5, helper `OpenOptions::write(true)` + pre-pivot stdin open, `validate`
- [ ] unsandboxed mirror

### 5. Execution layer (green)
- [ ] mode resolution, constants, envelope members, `CaptureUnenforceable`
- [ ] `EphemeralCaptureDirectory` under `PlacementBoundary`; stdin materialization; `ResolvedInputSet.stdin`
- [ ] stream observation, D3/D3a, `SlotFailure` doc comment, `observe_slots` match
- [ ] `WakingResult.stdio` under `EvidenceRetention`
- [ ] `StdioFragment` family sub-list: `RecordKind` variant, `ALL`, keyword row, registry-standing inventory, `boundary_failure.rs`-shaped module, write from `finish` error paths, `why` family read
- [ ] fixtures + decoder-refusal tests for every new field

### 6. CLI
- [ ] `why`, `inspect`, `--json`

### 7. Reconciliation and validation
- [ ] `DEFERRED.md` (STDIO entry resolved; ceiling entry's STDIO clause discharged); `roadmap.md` M2
- [ ] `scripts/check.sh` and `scripts/dylint.sh`
- [ ] `scripts/coverage.sh` (100% lines/functions, ≥99% regions) — `--lib` (`coverage.sh:50`): `tests/kernel_isolation.rs` and the helper bin are outside the gate; `capture.rs` reaches 100% from in-crate unit tests
- [ ] `cargo clean` in the agent worktree

## Risks and notes

- Kernel-backed specimens cannot run on the dev host (`apparmor_restrict_unprivileged_userns=1`); zebes CI is the evidence. Do not mark Phase 4 complete on a local skip.
- Behaviour change for every non-secret command Waking (two FIFOs, two reader threads). Accepted trade (maintainer, 2026-09-05). Secret-declaring Runtimes unchanged by default.
- FIFO ordering is the sharpest edge: the engine's read end and its own write end must both be open before the helper spawns; the engine's write end closes only after the helper reports started; the reader's read end closes only after the group has ended. Three tests pin the three orderings.
- The drain move is step 1 and behaviour-preserving; the new modes are additive on top, so the pinned provider tests keep their meaning.
- `limit` on path slots stays out of scope.

# PR #152 — duplication triage and dispositions

Status: implementation proposed in `design/bounded-recurrence`; **CI is the verification authority**. Review this record against the exact head SHA when merging.

## Triage method

The original preflight scanner identified **64 untriaged occurrences in 34 distinct clone pairs**. A clone *occurrence* is one endpoint reported by the scanner; a *pair* is one deduplicated relation between two spans. Neither is a count of independent refactoring operations.

Every pair has exactly one engineering disposition:

- **Refactor** — consolidate repeated behavior within its owning component. Retain separate callers and contracts where necessary.
- **Extract** — move an independently meaningful shared responsibility to a named module, not a semantically generic dumping ground.
- **Accept** — retain deliberate interface, schema or declaration boilerplate with an explicit local reason. A `clone-accepted` marker records only this verdict, not a temporary waiver for pending work.

A new scanner hit is not accepted by default. The reason must explain why a common abstraction is *worse* than maintaining the two copies. Triage must evaluate correctness risk, ownership boundary, error behavior and replay/history semantics before changing code. The scanner's production-percentage ceiling is not an architectural review and must not be raised to make a PR pass.

This pass assigns **15 refactor, 6 extract, 13 accept** dispositions to 34 pairs. Several rows resolve through one implementation. All three extraction themes have been addressed as separate modules. The initial `CaptureRecord` boundary-activation consolidation preceded this review.

## Pair-by-pair decision ledger

Line numbers are from the **original failing preflight**, before the review commits moved locations. A pair marked *implemented* still requires confirmation by CI and regression tests.

| # | Original clone location and responsibility | Disposition | Resolution |
|---|---|---|---|
| 1 | CLI awaken route vs policy visit (3565/3591) | Refactor | Implemented: `route_selection_in_visit` owns the common live-facts/replay fork and `restored_visit_selection` owns recorded targets/next-visit reconstruction; authored and policy live evaluators remain separate |
| 2 | CLI visit vs acyclic policy restored-target lookup (3566/3617) | Refactor | Implemented: shared `prior_route_targets`; acyclic API never admits a next visit |
| 3 | CLI skip event emission (3774/3815) | Refactor | Implemented: durable terminal admission remains conditional, one event is emitted afterwards |
| 4 | CLI history-association entrypoint signature (4066/4097) | Accept | Separate compatibility and pool-aware entrypoints delegate; parameter repetition is interface boilerplate |
| 5 | Production vs CLI test `Engine` empty state (4702/tests:147) | Extract | Implemented: `awaken_command/engine_initialization.rs` names initial fields once for both struct literals |
| 6 | CLI summary vs detail failure text (report:631/662) | Refactor | Implemented: shared `render_unresolved_visit`, separate aggregation preserved |
| 7 | Resume preflight route vs policy next-visit assembly (resume:2149/2171) | Refactor | Implemented: shared `recorded_visit_selection`, with caller-specific fallback target authority |
| 8 | WakingResult vs routing projection accessors (waking_result:96/375) | Accept | Each distinct type exposes intentionally limited facts; trivial getters need no new abstraction |
| 9 | Recovery Capture cause matching (instance_recovery:1671/3574) | Refactor | Implemented earlier: call `boundary_activation` instead of another match |
| 10 | Reclamation edge obligation vs LoopVisit setup (record_reference_tests:187/220) | Refactor | Implemented: shared graph/continuation fixture, independent family assertions |
| 11 | Reclamation TerminalOccurrence vs edge setup (tests:249/187) | Refactor | Same fixture extraction |
| 12 | Reclamation JoinDecision vs edge setup (tests:284/187) | Refactor | Same fixture extraction |
| 13 | LoopVisit vs provenance kind validation (loop_visit:857/provenance:2124) | Extract | Implemented: `record_encoding/typed_references.rs` |
| 14 | LoopVisit vs TerminalOccurrence required typed reference (loop_visit:870/terminal:418) | Extract | Same structural codec; owning family schemas remain separate |
| 15 | Provenance vs RouteDecision kind validation (provenance:2123/route:1589) | Extract | Same structural codec; error descriptions preserved |
| 16 | RouteDecision `new` vs `new_at` signatures (277/316) | Accept | Explicit chronology API delegates to a single validated constructor |
| 17 | RouteDecision default vs explicit continuation constructor (278/360) | Accept | Intentional API variation and delegation |
| 18 | RouteDecision timestamp/continuation constructor signatures (317/397) | Accept | Intentional API variation and delegation |
| 19 | RouteDecision explicit continuation variants (358/395) | Accept | Intentional API variation and delegation |
| 20 | RouteDecision vs TerminalOccurrence optional-field encoding (route:554/terminal:276) | Accept | Independently versioned canonical record families own their field lists and schemas |
| 21 | RouteDecision vs TerminalOccurrence typed-reference decode (route:1569/terminal:429) | Extract | Shared required/optional typed-reference structure; each family retains malformed-member error behavior |
| 22 | Scheduler bounded vs acyclic resume prior validation (988/1029) | Refactor | Implemented: common `validate_resumed_prior`, different traversal modes preserved |
| 23 | Scheduler bounded vs routed resume prior validation (988/1055) | Refactor | Same admission helper |
| 24 | Scheduler eligible-settlement replay (1336/1709) | Refactor | Implemented: both routes use `finish_prepared_visit` |
| 25 | Scheduler skip-settlement validation (1357/1729) | Refactor | Same common finish/route path |
| 26 | Scheduler synchronous vs asynchronous cursor retirement (1582/1635) | Extract | Implemented: `scheduler/recurrent_cursor.rs` owns `advance_recurrent_cursor` |
| 27 | Typed-input durable vs reuse descriptor fields (237/275) | Refactor | Implemented: `reuse_descriptor_members`, durable descriptor adds provenance only |
| 28 | Typed-input repeated source/target/encoding members (250/284) | Refactor | Same member builder |
| 29 | Argument vs stdin parser adapter (argument:27/input:113) | Accept | Tiny location-aware, type-specific public parser adapter |
| 30 | Argument vs max-visits parser adapter (argument:27/recurrence:25) | Accept | Tiny location-aware, type-specific public parser adapter |
| 31 | Typed input vs stdin parser adapter (input:50/113) | Accept | Separate declaration kinds, each owns validation |
| 32 | Typed stdin vs carry reader (input:127/recurrence:107) | Accept | Only basic closed-table mechanics overlap; their source restrictions differ |
| 33 | Carry vs argument parser adapter (recurrence:68/argument:27) | Accept | Local wrappers preserve distinct declaration contracts |
| 34 | Route rules vs argument parser adapter (route_rule:83/argument:27) | Accept | Local wrappers preserve distinct declaration contracts |

## Latest preflight follow-up

The 2026-10-09 CI preflight (run `38000194747`) found **two untriaged occurrences of one 11-line clone pair** in `awaken_command.rs:3568–3579` and `:3588–3599`. Both occurrences are the duplicate *live route-source versus recorded replay selection* branch left behind after the first refactor of case #1. This is a **refactor** disposition, not a new accepted exception or a fourth module extraction.

The follow-up implementation uses a local `Engine::route_selection_in_visit` helper that centralizes the branch once. The authored and policy callbacks still invoke their own live evaluators through separate closures. The existing `restored_visit_selection` helper still replays recorded targets/next-visit identity and does not synthesize missing branch decisions. No `clone-accepted` annotations, ratchet increases or checker exclusions were added for the clone. Verify the resulting pair is absent in the next duplication scan and exercise both resumed callback paths.

## Invariants preserved by the refactors

1. **No new kernel:** `engine_initialization.rs` is construction syntax sugar; it expands to an ordinary `Engine` literal and does not alter recovery, replay or scheduling.
2. **History fidelity:** durable typed record families retain their own schemas, canonical encoders and domain validators. Shared reference helpers operate only on structural parsing; optional-reference errors remain family-specific.
3. **Route authority:** recorded targets are restored, never reevaluated on resume. Preflight must not choose live policy targets; acyclic routes must not invent a next visit.
4. **Scheduler authority:** settled Activations replay, skipped Activations remain skipped, and the same coordinator owns route admission. Immediate and asynchronous decisions now use one recurrent cursor transition.
5. **Reuse identity:** durable typed-input descriptors retain observation provenance; reuse-key descriptors omit historical observation UUIDs.

## Verification and follow-up

Run `scripts/rules-check.sh`, `scripts/duplication.sh`, `cargo +stable fmt --all --check`, Clippy, the full Rust workspace tests, desktop gate, and coverage. Verify explicit regression cases for replayed settled/skipped Activations; routed versus policy fallback; exhausted recurrent visits; delayed worker completion; unknown prior Activations; and malformed required/optional record references.

Do **not** update the duplication baseline upward: a ratchet warning is meaningful even below the ceiling. Any `clone-accepted` marker rendered stale by extraction must be removed. If a future scan finds a newly untriaged pair, repeat this three-way review rather than auto-accepting it.

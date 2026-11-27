# Consumer admission implementation decision log

This log records substantial implementation decisions for owner review. The frozen semantics in the consumer-admission plan and its reference model remain authoritative.

## 2026-11-08 — Executable specimen sources

The phase 1 binary validation tests copy the complete TOML specimens in plan §§2.1–2.3 into dedicated fixtures. This deliberately exercises the published authored surface through the CLI; it is only the first layer of the required end-to-end coverage. The fixtures must be kept consistent with any correction to the frozen plan, and execution, recovery, topology, and model-derived cases remain to be tested separately.

## 2026-11-08 — Historical skipped values

The new scheduler must not manufacture an Activation for an unadmitted Summon. The existing push scheduler does so, and its join records, resume reconstruction, CLI reporting, and `why skipped-if` all depend on that behavior. Those paths must be replaced together during the scheduler and CLI migration; merely changing the displayed disposition would leave incorrect authority in the history.

The independent frozen GatherPopulation schema 1 includes `skipped` in its six-member vocabulary. Preserve the ability to decode that schema and its historical detail values when implementing schema 2; retirement of `upstream_not_activated` for new admission does not authorize changing schema-1 bytes. The full phase 1.4 inventory and the final decision on the shared generic enum remain open.

## 2026-11-08 — First red tests

The real-binary validation/topology tests failed on the unchanged implementation: schema 0.6.0 is unsupported and `graph` does not exist. The fan-out and claimed-nonzero-exit execution tests also failed at schema admission. These failures establish the pre-implementation baseline but do not yet exercise the deeper runtime assertions; the remaining phase 1 cases and race tests are still required.

## 2026-11-08 — Shared cohort threshold arithmetic

`giwri-domain` owns the pure count comparison used by both future cohort validation and runtime execution. A fractional threshold is stored as a rational numerator and denominator relative to full membership, and comparisons use `u128` products of `u64` operands. This avoids floating-point rounding and overflow even at the largest representable membership. Zero denominators are rejected; no unrequested upper bound is imposed on a threshold. Authored percentage parsing, cohort selection, feasible-population validation, and integration with groups and Gathers remain to be implemented.

## 2026-11-08 — Cohort outcome selection

The shared pure selector accepts only complete final member results. It selects `stopped` first, then `empty` for an empty cohort, then evaluates count forms; it reports overlapping matches explicitly so invalid declarations cannot silently choose by order. This matches the reference model's selection and leaves the scheduler responsible for waiting for every final member record. It is not yet connected to either the validator or the scheduler.

## 2026-11-08 — Terminal vocabulary migration in progress

New cancellation and unmatched-outcome vocabulary is appended to the existing registry so existing enum order stays stable. `skipped` and `upstream_not_activated` remain available for historical schema-1 decoding pending the full inventory. The legacy attempt reader currently refuses the new cancellation shape, and the legacy detail reader refuses `group_stop` evidence until the new group-stop key and evidence schema are implemented. These are explicit temporary refusals, not cancellation support; no new group-stop record may be written yet.

The old 0.5.1 elaborated-policy encoder enumerated the shared disposition registry. Adding `cancelled` would therefore silently change old definition identities before the authored schema migration. Until phase 4 replaces that encoder, it explicitly keeps the old policy vocabulary; this does not grant compatibility to push-era Rituals under the new grammar.

## 2026-11-08 — DNF normalization

The reference model's distribution preserves duplicate alternatives and authored traversal order, so the new pure normalizer does the same; exclusivity analysis must decide whether overlapping alternatives are legal. Its caller supplies an explicit limit on intermediate as well as final alternatives, preventing an exponential intermediate allocation. The validator has not yet chosen or wired an analysis budget, and the normalizer is not yet connected to authored predicates.

## 2026-11-08 — Authored predicate representation

Consumer predicates have a separate parsed tree of outcome, disposition, value, and exhaustion atoms; nested `all` and `any` preserve their authored structure. Value paths retain their named components so later graph validation can distinguish slots, state, and iteration without applying the old two-component source grammar prematurely. Parsing validates local shapes and registered detail ownership; graph reachability, alternative exclusivity, and scope remain validator responsibilities. The standalone parser feeds DNF normalization, but Summon fields and the 0.6.0 document cutover are not yet wired.

## 2026-11-08 — Typed consumer references

Consumer predicate value paths now use a shared typed representation for invocation, project Capture, expansion item, producer slots and dispositions, loop state, and loop iteration. The first-component exceptions for `invocation` and `project` are applied before interpreting a `state` or `iteration` segment. This replaces the earlier provisional list of untyped path components. The existing 0.5.1 input parser remains untouched until the new input declarations and document cutover are complete; semantic restrictions and source availability are still validator work.

## 2026-11-08 — Consumer input declarations

New input and stdin declaration parsers share the typed consumer reference grammar. Input optionality preserves whether `false` was explicit, so future definition normalization can preserve authored intent, while the effective default is required. Materialized and environment delivery reuse the existing closed delivery parser. Source type, previous-visit optionality, and timing-dependence remain graph-validation obligations. The parsers are not yet attached to the active 0.5.1 Ritual parser.

## 2026-11-08 — Summon outcome selector representation

Summon outcome declarations now have locally parsed exit-code sets or a value path and comparison, plus outcome-specific slots. Exit codes and slot names are sets, so duplicates do not create multiple selectors or requirements; omission of `slots` remains distinguishable from an explicitly empty list. Cross-outcome selector disjointness, slot contracts, runtime slot harvesting, and resolution/reuse recording remain to be implemented.

## 2026-11-08 — Exit-selector validation

Exit gates use the sorted outcome names and code sets to report a deterministic first overlap, including both outcome names and the conflicting code. The check also enforces the minimum of two outcomes. It is deliberately called only for exit-selected gates; validating JSON selectors and integrating this check into Ritual validation remain open.

## 2026-11-08 — Cohort outcome and group syntax

Group declarations now parse a distinct member set, optional fail-fast control, and named count outcomes. Count outcomes preserve `all` and `any` as authored forms and reuse the shared exact comparison for evaluation. A repeated group member is rejected to avoid an ambiguous population count; graph validation must still check common admission, membership, effects, and count-outcome exclusivity. The provisional decimal-percentage implementation refuses numbers that cannot fit its current rational representation. That limit is recorded in the plan's deferred table and must be removed or justified before integration; it is not a frozen semantic decision.

## 2026-11-08 — Arbitrary-precision percentages

Removed the provisional precision limit. Decimal percentages are retained as digits and compared exactly by decimal multiplication against the full `u64` membership; no floating point or third-party big-integer dependency is needed. This preserves the plan's fraction semantics for long decimal inputs instead of imposing an unstated refusal. Integer and small rational thresholds continue to use fixed-width comparisons.

## 2026-11-08 — Gather schema-2 identity boundary

Schema 1 remains byte-for-byte frozen. The schema-2 draft records the required member and cohort facts and the existing manifest/semantic-value separation. One encoding detail remains unresolved: `group_stop` carries a stop key containing execution-specific identity, while the semantic population is required to converge independently of observation identity. This is recorded in the plan's deferred implementation table; no schema-2 digest or bytes are claimed to be final yet.

## 2026-11-08 — Unclaimed exit zero

The exit-gate tests expose a missing detail-code decision: an unclaimed zero exit is `execution_failed`, but the landed `nonzero_exit` detail would assert a fact that is false. The plan's deferred table records the need for a truthful typed detail before engine integration. The test pins the required disposition without inventing a code prematurely.

The registered `unclaimed_exit` detail carries the observed exit code and maps to `execution_failed`, including for zero. Its canonical detail round trip is tested; the exit-gate classifier and record-family versioning still need to use it. The existing `nonzero_exit` code retains its meaning and encoding.

## 2026-11-08 — Skeleton frontier computation

The new skeleton helper validates nodes and rejects cycles before computing strict reachability. It keeps only requirements that are not ancestors of another requirement and provides a separate atom-only decision point for `again`, so `previous` can delay admission without delaying exhaustion. The caller must construct the correct skeleton and requirement sets; those graph-construction and previous-visit classification steps are not wired yet.

## 2026-11-08 — Loop forest construction

The skeleton-based loop helper follows the reference model's path membership, iterated closure over nested entries, smallest strict enclosing parent, and sibling ordering checks. Exhaustion nodes are supplied separately and excluded from membership. It currently consumes already-classified back-edge producers; construction of those producers, previous-visit classification, computed scope, budgets, and integration into Ritual validation remain open.

The first loop helper revision used the final skeleton for membership. Comparison with the reference model showed that this can incorrectly include a producer connected only by an optional forward read. Membership now uses a separate required skeleton with all optional inputs removed; back-producer reachability and sibling ordering use the final skeleton. A test pins the distinction, and inconsistent skeletons are refused. The convenience single-skeleton form is valid only when there are no optional input edges.

## 2026-11-08 — State declaration parsing

State declarations use the existing slot kind and JSON-shape parser, and keep typed `initial` and `previous` sources for later graph validation. The local parser rejects state/iteration sources and requires `previous` to name a producer slot; whether that producer is a member, is available on every continuation, and refines the state contract remains a graph-level obligation. This parser is not yet attached to Summon documents.

## 2026-11-08 — Summon control assembly

The new control representation assembles inputs, stdin, predicates, `after`, loop state and budget, and declared outcomes through one field reader. `after` is expanded into resolved-disposition atoms conjoined with an authored `when`. An omitted outcome table remains distinct from an explicitly empty one, so the gate-cardinality validator can reject the latter instead of treating it as an ordinary Summon. The control fields extracted from all complete §2.1–§2.3 TOML specimens parse successfully, but the active Ritual parser, graph validator, and execution path do not yet use this representation.

## 2026-11-08 — Consumer dependency extraction

Parsed Summon control declarations now produce typed dependency references for inputs, stdin, predicates, `again`, and state sources. Input indices and optionality remain attached for previous-visit analysis and diagnostics; self references are retained until classification, and `expansion.item` remains unresolved until its site is known. Invocation and project Capture values do not invent graph nodes. The review-loop specimen pins separate `again`, `initial`, and `previous` sources. Whole-Ritual graph assembly, cohort/site edges, and validation integration remain open.

## 2026-11-08 — Dependency graph assembly

The staged consumer graph now assembles Summon dependencies, virtual exhaustion nodes, expansion sites and templates, Gathers, and group members in a shared namespace. It builds a required skeleton without optional or declared back edges and a final skeleton using an explicitly supplied previous-visit classification; it refuses attempts to classify a non-optional input as previous. Declared loop back edges now feed the loop-forest helper. The complete §2.2 review specimen produces the expected five loop members. This is not yet the active Ritual validator: computed previous-visit classification, scope, topology documents, and full cross-node validation remain to be connected.

## 2026-11-08 — Previous-visit classification

The staged consumer graph now classifies optional reads from required-skeleton membership and ancestry, retains self reads, and uses the resulting exclusions to build the final loop forest. A caller supplies computed side-branch scopes and the optional inputs whose producers can be bypassed in a reachable admitting state; those analyses are not implemented yet. Reads from an outer loop's earlier visit are refused. Tests cover self/downstream reads, bypasses, side branches, nested rounds, and invalid bypass claims. The graph is not yet wired into the active Ritual validator.

## 2026-11-08 — Complete Summon parsing staged

A separate `ConsumerSummon` parses the common command and boundary fields alongside consumer control declarations and applies the existing slot and boundary checks. All Summons in the three plan specimens parse through it. This type is not connected to the active Ritual document parser or execution; accepting it there before graph validation and runtime support would silently discard its control semantics. The old `policy` parser explicitly refuses the new `cancelled` disposition, preserving the old schema's vocabulary while the disposition type is shared.

## 2026-11-08 — Whole Ritual parsing and graph assembly staged

`ConsumerRitual` now preserves Summons, groups, item-free Expansion sites, and Gathers with optional count outcomes in one shared producer namespace, alongside the landed argument and Runtime declarations. It accepts the three complete plan Rituals as authored data. The staged consumer graph can consume that typed Ritual directly, replacing the specimen test's extraction of control-only TOML. The active document schema, complete graph validation, and runtime have not been switched over; parsing a Ritual alone does not establish that it is safe to execute.

The consumer namespace reserves `project`, `invocation`, and `expansion`, permits `visit`, and rejects `state`, `iteration`, and `disposition` as Summon slot names. The legacy schema retains its own namespace rules. The feature specimen's sites, group, and Gather now reach dependency assembly directly from the complete typed Ritual; this does not imply that its scope or reachable-state analysis is complete.

## 2026-11-08 — Summon gate validation

Consumer graph assembly validates each declared Summon gate's cardinality, selector kind, named outcome slots, JSON field shape, and pairwise exclusivity. Finite comparisons are checked against the other comparison and the field shape; integer inequalities use exact bounded intervals. Distinct JSON fields are treated as independently satisfiable unless one predicate is impossible under its declared shape, so the validator does not invent correlations between fields or artifacts. These checks are staged with the consumer graph and do not yet replace active Ritual validation or runtime classification.

## 2026-11-08 — Cohort coverage analysis

The staged cohort analyzer partitions the supplied result alphabet by membership in every outcome and stop set, then enumerates distributions for each feasible population size. It uses the same exact threshold arithmetic and stopped/empty precedence as runtime selection, reports overlapping outcomes and representative gaps, and marks the gap list when its 10,000-example limit truncates it. Tests compare its answers with exhaustive result vectors, including a long decimal percentage. Callers still need to derive complete member alphabets and feasible population ranges from the Ritual, and to connect these findings to active validation and coverage output.

## 2026-11-08 — Static cohort inputs

Static group analysis now derives its fixed size and member-result alphabet from the authored Summons, including possible contract failures, overlapping-input conflicts, Publish ambiguity, and fail-fast cancellation. The staged graph rejects overlapping static-group outcomes and fail-fast members that are unsafe or effectful. This uses the reference model's union of member alphabets. Expansion-backed groups and Gathers still need a derived feasible population range, and common-admission, scope, and timing-dependent-read validation remain outstanding; the graph builder deliberately does not treat its current checks as complete validation.

## 2026-11-08 — Expansion cohort structure

The staged graph now requires exactly one ordinary `expansion.item` input on each site template and forbids that source on non-templates. A group over a site must contain that site alone, declare fail-fast, and have a fenceable template; a Gather under such a group cannot declare outcomes. A Gather cannot declare `stopped` in any case. Population-dependent overlap analysis and the template's ancestor-or-impossible input rule still require the missing range and reachable-state analyses.

## 2026-11-08 — Static group admission

A staged check compares static members' normalized alternatives, required producer sets, and frontiers, and rejects ancestry among members. It runs against a caller-supplied final skeleton after previous-visit classification, because optional edges cannot safely be classified while parsing. The feature specimen's test group passes. The caller still must supply fully computed scopes and reachable bypasses before the previous-visit classification can be treated as complete, and the new check has not yet been attached to active Ritual validation.

## 2026-11-08 — Loop budget argument validation

Consumer graph assembly now requires every `max_visits` reference to name an authored invocation argument whose integer shape is contained in `1..=100`, and preserves its declared maximum for later work-ceiling analysis. This establishes the per-entry bound but does not yet choose or enforce the nesting limit or total Activation ceiling; those require the complete computed scopes and Expansion multiplicities.

## 2026-11-08 — State source contracts

The staged consumer graph resolves state `initial` and `previous` source contracts from invocation arguments, the captured tree, Summon slots, and Gather slots. JSON field projections must be declared by a source shape, and the selected source contract must refine the state contract. Loop membership, initial ancestry, and availability under every continuation remain separate checks and are not established by this validation.

## 2026-11-08 — Combined loop-dependent checks

The staged `validate_consumer_loops` entry point runs previous-input classification and loop-forest construction, checks that state `initial` is outside its own loop and `previous` is a member, then checks static group co-admission on that same final skeleton. The review and feature specimens pass. The entry point requires caller-supplied side-branch scopes and reachable bypasses; those are placeholders for analyses still to be implemented, and it does not yet prove continuation availability or constitute active Ritual validation.

## 2026-11-08 — Loop depth and work ceiling

Chose a maximum loop nesting depth of 8 and a worst-case GraphInstance ceiling of 100,000 Summon Activations. The staged calculation multiplies declared maximum budgets along each supplied computed scope and counts each Expansion site's template population separately, including shared templates. It refuses missing scope or population bounds and arithmetic overflow. These constants are recorded in the recurrence contract. Actual enforcement still depends on computed scopes, static fan-out limits, and integration into active validation.

## 2026-11-08 — Consumer input source contracts

The staged graph now checks source existence and statically known kind and JSON shape for consumer inputs and stdin. Environment delivery requires a bounded JSON scalar; stdin requires a file; retained evidence must name a command Summon's declared slot. Iteration and state sources require a declared loop entry and use their declared contracts. Expansion items and disposition values remain shape-unknown here, so their materialized delivery is allowed but scalar or file delivery is not yet proven. Scope, causal availability, evidence liveness, and output-specific slot availability remain separate analyses.

## 2026-11-08 — Consumer predicate references

The consumer predicate parser now permits a physical nonzero exit alongside `resolved` or `contract_failed`, because an exit gate can claim that code; the retired routing parser keeps its old classification. The staged graph checks that outcome and exhaustion references exist, known JSON comparisons match their field contracts, and predicates name cohort results instead of individual members. Reachability and exclusivity remain separate, and the engine has not yet implemented claimed-exit classification.

## 2026-11-08 — Exact reuse in feedback

A staged exact-reuse check follows continuation predicate dependencies and required data paths, including the reference model's X1 data-gate case. It recognizes the current loop's state or iteration number and unconditional previous-visit inputs as varying. The caller must supply the set of conditional previous inputs from reachable-state analysis; an incomplete set can miss a refusal, so this is not yet wired into the active validator. Tests cover stateless retry, the transitive data gate, and the conditional previous-input distinction.

## 2026-11-08 — Legacy skipped records

The current push scheduler synthesizes skipped visits and can persist them as route facts; skipped structured joins also have distinct durable decisions and blocked-path occurrences validated during recovery. The plan's item 1.4 now records the decision to retain historical decoding of `skipped` and `upstream_not_activated`, while producing neither for consumer-declared non-admission. Scheduler replacement, historical compatibility tests, reporting migration, and the remaining repository-wide inventory are still outstanding.

The inventory was completed on 2026-11-09. Scheduler replacement and historical compatibility remain implementation work.

## 2026-11-08 — Admission alternatives

The staged graph can now compile each non-template Summon's first-visit and continuation alternatives, their required producers, and their frontiers; continuation alternatives also retain the atom-only decision point. The static group check uses the same compilation logic. The review specimen confirms `decide` is the decision point while `fold` is the continuation frontier, and the feature specimen confirms that a state slot fed by its own entry remains a previous-source requirement. Cohort/site alternatives, reachable states, and active scheduler integration remain open.

## 2026-11-08 — Expansion and cohort analysis inputs

Expansion sites now compile an admission alternative anchored on their collection producer; templates do not gain independent admissions. The staged cohort model keeps static members separate from Expansion populations and retains their possible result alphabets for reachable-state analysis, including cancellation in a Gather backed by a fail-fast site. A template cannot be listed as a static group member; the group names the Expansion site. This is a compiled input to the missing abstract explorer, not an implementation of its transitions.

## 2026-11-08 — Real-binary fail-fast fixture

Added a fail-fast real-binary test with a one-worker limit and three equivalent failing members. It asserts that exactly one member runs, the other two receive final `cancelled` records without attempts, and the stopped-outcome consumer runs, without assuming which member the scheduler selects first. The pre-existing quorum fixture now gives each gate the required two outcomes. The CLI error-code match also handles the new reserved-name errors; the first build exposed that missing cross-crate update. The binary still lacks 0.6 execution and this test is expected to remain red until the engine is implemented.

The real-binary fail-fast test was run after repairing the CLI build and failed at `unsupported_schema_version` for 0.6.0, as expected for the still-unimplemented cutover. It does not yet pin the forced worker/stop interleaving or sibling continuation ownership required by phase 1.3.

## 2026-11-08 — Consumer environment collisions

Consumer input validation now shares the landed destination-collision implementation for environment deliveries, preserving input indices and checking Runtime and secret environment names. The `GIWRI_` namespace is refused for authored environment inputs. Materialized input overlaps remain runtime coherence checks, as in the landed graph, rather than being rejected by this environment-only validation. Runtime selection itself is still a separate required validation.

## 2026-11-09 — Version boundary and topology tests

The authored-surface, control, typed-flow, and recurrence documents now identify the current 0.5.1 behavior and the planned consumer-declared 0.6 replacement. This is a version boundary, not a claim that the new engine is available. The real-binary topology determinism test now runs independently for the repair, review-loop, and feature-loop specimens. All three failed at the absent `graph` command, as expected; golden documents, runtime overlays, and diagnostic references are still untested.

An independent blind re-review of Y1 and Y3 found no defect or specimen-verdict change. The lineage ownership and stop/Waking serialization requirements remain to be implemented and tested under sibling resumes and a forced interleaving.

The cohort review found that the reference model chooses the first of multiple `stopped` or `empty` outcomes, while the plan generally requires pairwise exclusivity. A proposed refusal was reverted because it changed the authoritative model's behavior without an identified §2 or §11 verdict change. The discrepancy is recorded in the plan's deferred table. **Dissolved 2026-11-26** by set-valued cohort outcomes: nothing is chosen (see the 2026-11-26 entry below).

The schema-2 GatherPopulation draft now gives a concrete semantic layout and a distinct digest domain. Its cancellation detail projects the authored group and recorded `started` classification; the execution-specific stop key and owner stay in authoritative provenance, preserving content identity across equivalent observations. A fenced unknown result can be classified started even without an observed Waking. The encoding still needs implementation, byte-level fixtures, and review alongside the eventual Gather runtime; schema 1 remains frozen.

Staged input validation now rejects unknown top-level fields of Summon disposition facts and cohort result facts using the fields specified in §§4.1 and 4.7. Expansion disposition fields and nested detail shapes remain unchecked because their shapes are not yet established here. The spike does not explicitly represent disposition field projections; this check follows the authored fact shapes and does not alter the spike's cohort counting or causal-walk rules.

The DNF normalizer now permits an empty result under a zero-alternative limit when a conjunction contains an empty factor. An empty conjunction still represents one true alternative and exceeds that limit. A tests-first regression and the existing DNF tests pass; the budget still applies to constructed intermediate expansions.

ActivationResolution now has a staged, family-specific schema 2 when it records a named gate outcome. Schema 1 remains in use for outcome-free records and rejects an outcome field; both versions are read by the outcome projection, reuse slot projection, and CAS-reference walk. The current schema does not record the selector or exit code, so exact reuse of outcome-bearing resolutions is refused until that evidence is versioned and verified. A separately versioned ReuseDecision representation for outcome-aware witness counts is staged but cannot make an ineligible source reusable. The scheduler does not yet classify and record new gate outcomes.

Schema 3 now represents selector evidence explicitly: a value selector, or an exit selector with its exact exit code. The pure exit classifier returns that evidence for a resolved gate. Schema 2 remains readable as outcome-only history, but outcome-bearing exact reuse stays disabled until the evidence is checked against the source WakingResult and preserved through substitution and recovery. No runtime gate path is wired yet.

A staged verifier can compare a schema-3 exit selection to the admitted WakingResult's Waking, Activation, resolved classification, and physical exit code. It is not used to enable reuse. Its registry-wide scan must be reconciled with verified snapshots, indexing, and lineage isolation before integration.

The reuse-key code now has an opt-in layout 4 carrying a canonical gate-selector contract; legacy callers retain byte-identical layout-3 keys. The staged fingerprint is not yet supplied by ActivationPlan, and outcome-bearing reuse stays disabled. The focused fingerprint test was added after the initial implementation; the layout-4 implementation was then temporarily disabled to demonstrate the test failed before being restored and passing. This records the tests-first sequencing miss explicitly.

ActivationPlan currently comes from the legacy Summon type and has no validated consumer gate contract. A raw builder accepting an unrelated consumer Summon would not prove the gate belongs to that plan, so selector fingerprint wiring remains dependent on the normalized 0.6 plan path. Source WakingResult lineage verification and evidence propagation are also required before enabling outcome reuse.

The terminal writer now checks schema-3 selection evidence against its WakingResult before admission: an exit selection must match the physical exit code, and a value selection requires exit zero. Legacy schemas retain their existing interpretation. Outcome-bearing reuse remains fail-closed.

Recovery performs the same schema-3 check using WakingResults in the selected continuation cut. A regression covers an inherited Waking with a conflicting result in an unselected sibling cut; that sibling does not affect recovery. The 117 instance-recovery tests passed after the change.

Staged AdmissionDecision semantic types now distinguish the per-scope continuation in the key from the writing owner, preserve ordered visit paths, canonicalize anchor IDs, and locally check supported predicate/evidence shapes. Unsupported cohort, exhaustion, and expansion evidence is refused explicitly. This is not a durable record: family registration, canonical encoding, transaction admission, cross-record truth, lineage verification, and reclamation remain open.

The threshold process-group API now has a graceful SIGTERM operation, tested with synchronized parent and child processes in the group. This is only a primitive: no helper control channel, grace timer, forced-kill sequence, or cancellation classification is connected. A proposed fixed five-second grace and versioned live helper channel still require implementation and end-to-end verification. At this point revision 8.5 specified send-time ordering; revision 8.6 later replaced it with durable claim/commit ordering, as recorded below.

An isolated v7 stop-control codec frames the existing v6 request with a bounded 16 MiB byte length and leaves subsequent stop frames readable. Legacy v6 requests and the active helper path remain unchanged, and a v6 decoder refuses the v7 header. The request buffer is zeroized on success and failure. The codec and fixed five-second provisional grace are not yet connected to helper supervision or engine cancellation.

An opt-in supervised launch now retains a writable control handle after its bounded initial request. It is not called by the active launcher. Later writes are blocking and still need a bounded stop-send implementation, including ordering against completion; dropping the handle delivers EOF. Tests cover later control bytes, EOF, the legacy launch path, and initial-write timeout cleanup.

The staged previous-input classifier now refuses the narrow case of a non-template optional self-read outside any loop, where no previous Activation exists. Expansion templates are left to their separate rules. This does not implement the reference model's general undeliverable-input fixpoint; a broader required-skeleton-only refusal was removed because it could reject inputs the model accepts.

A separate staged U5 solver performs the reference model's greatest-fixpoint removal once a caller supplies optional-edge identities, anchor sets, and current-visit bypass facts. A staged graph adapter derives those inputs from supplied loop, scope, and bypass analyses and maps candidate IDs back to authored inputs. Real analyzed graphs match the spike's accepted `conditional_previous` case and refused `optional_from_side_branch` case. Tests also cover chained removals, alternative anchors, and the bypass exception. Complete scope and reachable-bypass analyses, broader model cross-checking, and integration into active validation remain open.

The separable non-member scope rule now chooses the deepest of supplied lifted frontier scopes and refuses incomparable loop chains. A second staged helper applies lifting along a loop-parent chain using caller-supplied once-fact classifications. Computing those classifications and reachable frontier facts remains a prerequisite; neither helper is connected to active validation.

A staged once-fact helper now applies the spike's continuing-state rule to supplied reachable-state observations and selected result IDs. It does not compute those observations or result sets; the reachable-state explorer and integration are still required.

A restricted single-loop reachability explorer now compiles a supported Ritual, evaluates normalized outcome/disposition predicates over its exit-gate result alphabet, refuses overlapping alternatives, and constructs deduplicated pending/settled state transitions including routable final exhaustion. It assumes the entry Capture is available. For up to two supported ordinary downstream consumers it explores both settlement orders and resolved/static failure dispositions, converging equivalent final result maps and keeping loop-terminal states separate from whole-slice terminal states. It supports renamed authored identifiers and rejects unsupported constructs. It is not a general abstract-state explorer or active validator.

An ordinary exit-gate result compiler now constructs the model's alphabet-independent overapproximation, including shared/outcome-specific slots and generic failure classes. It refuses unsupported contexts and detail codes. This is intentionally not the exact derived alphabet required for feasibility or coverage, and is not wired into active validation.

A separate staged compiler describes only the resolved subset for supported ordinary exit gates: each declared outcome's exact exit-code set and its shared plus outcome-specific required slots. It deliberately omits failure results and does not claim complete feasibility or coverage.

The same supported subset now has a disposition-level static alphabet using the authored failure-class rules shared with cohort analysis. Callers must explicitly supply the results of a whole-Ritual scan; detail predicates, physical-attempt predicates, and retained-evidence reads are refused because this abstraction does not represent them. It remains staged and unwired.

A staged scan now derives the unsupported requirements from the complete ConsumerRitual, including nested `when`/`again` value, detail, and attempt atoms and downstream evidence reads. It rejects group members and expansion templates rather than treating them as ordinary Summons. The disposition-level compiler still requires these results explicitly and is not active validation.

Added a real-binary stateless exact-reuse fixture with a positive varying-iteration baseline and a negative mutation. The staged exact-reuse check accepts the baseline and refuses the mutation. The new CLI test could not yet be rerun because the resolution projection's loss of `Copy` exposed compile errors in resume; those call sites need updating before its expected schema-0.6 rejection can be observed on a rebuilt binary.

The resume compilation errors were corrected, and the exact-reuse and overlapping-exit real-binary validation tests then compiled and failed at the expected unsupported 0.6 schema boundary. An unclaimed-exit-zero execution fixture was also added; its report-level assertion covers `execution_failed`, but the current report does not expose the durable `unclaimed_exit` detail or its zero exit code, which still need real-binary evidence coverage.

## 2026-11-09 — Bounded stop-send ordering seam

The retained control handle is blocking, so a direct frame write can hold the coordinator if the helper stops reading. A separate bounded writer cannot by itself preserve the required stop/completion order: kernel process exit and coordinator observation are distinct events, and the current `Supervised::wait_draining(self)` consumes the sole completion observer. A pre-write `has_ended` poll cannot prove physical exit ordering relative to a later write; the process can exit between the poll and the syscall. A candidate integration seam would serialize wait observations and bounded nonblocking frame writes in one coordinator loop, retaining outcome state during backpressure; that alone does not prove physical exit ordering. The transport needs a trustworthy ordering mechanism consistent with §4.8 before it can classify stops. Neither transport nor stop classification is implemented; no standalone send API was added.

## 2026-11-09 — Exit-gate classification

The staged pure classifier recognizes claimed exit codes, including nonzero ones, validates the selected outcome's slots and shared slots, and records unclaimed exits with the typed `unclaimed_exit` detail. Signal and timeout classification stays with the existing physical-failure path. The caller must provide one observation for every declared slot; duplicate observations are refused. Runtime slot collection, application of the outcome's resolved slots, and recording the exit evidence needed for reuse remain outstanding.

A staged bounded causal-walk helper now selects the causally latest producer among supplied anchor histories, stops at the enclosing-round boundary, and returns an absent slot without falling back to an older producer. Tests cover cross-path ancestry, incomparable producers, a nested-round boundary, and malformed history; the targeted tests and clippy passed. Building the graph from verified durable lineage and integrating the selected values into `ResolvedInputSet` remain open.

An independent review confirmed the bound follows the reference walk: earlier visits of the reader's own loop remain in its enclosing round. A further regression reads a fact from two visits earlier within that round; all four targeted walk tests pass.

The classifier now also returns only the selected outcome's resolved slots and shared slots; other outcomes' slots are excluded, and failures expose no resolved slots. A targeted test failed before the addition and all six exit-classifier tests pass afterward. Runtime still has to use this projection when recording a resolution.

The AdmissionDecision RecordKind and digest domain are registered, with identity tests. Until its typed durable codec and ownership rules land, recovery and CAS reference traversal explicitly refuse an admitted record of that family. The record is not emitted by the active scheduler.

A staged schema-1 AdmissionDecision codec now round-trips the currently supported key, selector, and evidence variants and rejects malformed or unsupported shapes. It enforces consumer grammar's local detail/attempt constraints; allowed anchor families, selected-lineage membership, pinned-definition matching, and cross-record truth remain verifier obligations. The codec is not connected to admission, recovery, or CAS traversal, which continue to fail closed for admitted decisions.

An independent codec review confirmed the corrected local predicate checks and owner/key distinction. It also identified duplicate LoopVisit IDs in a scope path as an invalid local shape; the constructor and decoder now reject them while preserving path order. All 15 focused codec tests pass. Anchor fact-family membership remains a cross-record verification obligation rather than an incomplete local allowlist.

The `Exhaustion` family is registered, and a staged codec records its writer, scope continuation, loop entry, and final visit. Five codec tests pass. Independent review confirmed that these fields do not yet establish the exact decision-point frontier needed for causal traversal, and that nested-scope verification depends on the parent-qualified LoopVisit work. Recovery and CAS reference traversal still refuse the family.

The reference model creates an Exhaustion fact directly from the final visit's `again` frontier; it does not create an AdmissionDecision for a next visit that is never admitted. A proposal to reference such a decision was therefore rejected. The eventual record must preserve the frontier and enough evaluated evidence for verification without assuming that extra admission.

The restricted single-exit-loop reachability explorer passes 16 focused tests and strict ritual clippy, including state and transition ceilings. It enumerates visit ordinals, supports only its documented subset, and is not wired into validation. An independent review found its budget shape guard too permissive; a tests-first fix now refuses authored or resolved budgets outside `1..=100`.

## 2026-11-09 — Stop/completion ordering mechanisms

The landed `GroupLeader::has_ended` uses `waitid(WNOWAIT|WNOHANG)`: it safely answers whether exit is observable without releasing the PID/group identity, but returns no kernel exit timestamp. `pidfd` readiness or `SIGCHLD`/`signalfd` would improve wait integration and avoid polling, but likewise gives readiness/observation rather than an atomic ordering with a pipe write. A `has_ended` check followed by a nonblocking write still has a physical race between those syscalls. Holding an engine mutex around completion publication and stop issuance gives a sound total order for engine decisions, not for the earlier physical exit: a child may have exited while its completion has not yet been observed or committed.

The helper topology adds relay stages. Engine stdin is stage 1's pipe; stage 1 currently reads the whole v6 request, then starts stage 2 with a new request pipe and waits. Stage 2 is PID 1 in the new PID namespace and owns the payload PID and `waitpid`; the engine sees only the helper report on inherited stdout. A v7 streaming implementation therefore needs stage 1 to relay a bounded stop frame to stage 2 and stage 2 to arbitrate it against payload completion. A single stage-2 loop can serialize receipt/handling of stop and `waitpid` observations, but cannot infer physical exit order from a stop frame accepted earlier by the engine. `poll`/`epoll` readiness for both descriptors does not create a cross-event timestamp or tie-break rule. Sending SIGTERM from the engine's current process group is not a substitute: that group contains helper stages as well as the payload, and would terminate the reporting/supervision path; it also would not timestamp the payload's earlier exit. The `terminate`/`end` process-group primitives protect targeting and cleanup, not event ordering.

No ordinary mechanism inspected can implement the literal physical rule “payload exited before engine pipe-write” with certainty across that relay. Ptrace exit stops or privileged kernel tracing would be materially different and intrusive execution contracts, not a small transport slice. The implementable boundary is an explicitly coordinator-ordered semantic: terminal observation/publication and stop issuance compete under one group-occurrence serialization; whichever transition wins determines the durable disposition, and the helper's bounded control relay is an effect of the stop transition. This preserves the reference model's total ordering if its abstract completion event is defined as engine-observed completion, but differs from prose that means physical kernel exit. Under that boundary, an already-exited but not-yet-observed payload can be cancelled. The frozen §4.8 wording must be resolved explicitly before implementation claims equivalence; this investigation does not silently redefine it. No production code or protocol activation changed.

An isolated audit test at reference commit `11681037` reproduced both physical orderings with delayed relay and publication: both map to the reference model's same pending state, although §4.8 requires different final results. It confirms the model cannot currently verify the distinction, not that any replacement rule is correct. A local pidfd probe also showed SIGTERM returning success for a known exited, unreaped child. The finding is potentially Major; a semantic fix needs an extended reference-model check under 0.5h before any plan fold. The canonical spike worktree remains unchanged.

An independent code-grounded review agreed that this is plausibly Major: the chosen ordering can change a member's disposition, artifact availability, and downstream inputs. The isolated spike's opt-in transition extension and bounded fail-fast comparisons pass, and the tested acceptance/refusal codes and member disposition sets match the frozen preset. They do not prove that publication ordering is equivalent to physical ordering or settle the exact publication linearization point. They also do not fully characterize backpressure and every crash point; §4.8's existing recovery fence cancels an unpublished result after GroupStop even if its process had already exited. Keep the plan's physical rule unchanged until a concrete correction, including its artifact and recovery consequences, has been verified under 0.5h. The uncommitted audit spike is at `/tmp/giwri-admission-order-spike-20261109`; it must never be merged into the product branch.

The isolated spike was then extended with a durable per-member stop claim competing with terminal commit, crash loss of transient delivery state, idempotent redelivery, group member/artifact assertions, and two-crash tests. Eleven targeted lifecycle tests and bounded §2 group/§11 pair comparisons passed; exhaustive group crash-dispatch exceeded 4,000,000 states. An independent review judged the candidate sufficiently specified for a narrow Major fold while explicitly noting that registry atomicity, independent-writer merge behavior, protocol details, exhaustive group recovery, and Y3 remain unproven. Revision 8.6 therefore adopts the claim/commit winner rule and records those obligations; it deliberately changes outcomes for an exited but uncommitted member whose stop claim wins. The reference spike branch and canonical worktree remain unchanged.

The landed content store preserves directly to the CAS before the terminal registry transaction, so a mutex cannot enforce the no-cancelled-partial-output rule across a crash. A further isolated spike models durable private staging and a settlement reservation before CAS publication. Its bounded specimen and crash-prefix tests pass under an explicit staging-durability assumption; missing or corrupt staging after reservation holds the settlement rather than cancelling it. This reservation can win before the terminal record is admitted, changing revision 8.6's stated commit cut. Independent review supported a narrow Major fold, recorded in revision 8.7; filesystem durability, per-member arbitration, reclamation, and cross-store recovery are not implemented or proven.

## 2026-11-12 — Outcome sets and occurrence-bound conditional inputs

The owner clarified that **disposition** is a singular engine fact
(`resolved`, `execution_failed`, etc.) while **outcome** names a
Ritual-authored classification that may be a **set**. A failed classifier
does not convey a successful empty set. Exact-compatible reuse preserves
the outcome set under the current Activation's causal identity.

The follow-up recurrence design clarified that a conditional producer
**not selected for one visit** needs an authoritative negative-eligibility
basis in the causal graph even though no Activation executed. A
conditionally required current-occurrence input therefore pins the
settled classifier fact and an explicit absence when the outcome label is
not present; it never substitutes an older visit's output. Ordinary
optional/historical causal-latest reads retain their distinct meaning.
No new `skipped` disposition or fictitious Activation is introduced.

The independent [PR #157](https://github.com/cordillera-labs/giwri/pull/157)
reference-model spike extended authored results with label sets and
current-occurrence guarded inputs. Its final experimental CI run on
2026-11-12 passed the adversarial conditional recurrence tests, generic
CAS projection regressions, and full standalone reference-model suite.
The tests cover selected/excluded/failed recurrence, all subsets of
three conditional branches, nested loop resets, same-classifier
overlapping OR, and independent classifiers. The implementation is on
`spike/conditional-eligibility-recurrence`, not in the production engine.

The documentation fold is in
[conditional outcomes and causal eligibility](../docs/conditional-outcomes-and-causal-eligibility.md).
It supersedes the earlier singleton/mutually-exclusive Summon outcome
assumption in 0.6 and establishes guarded required inputs as a separate
contract from ordinary optional history. The historical 0.5.1 routing
and singleton record decoders remain readable.

**Architecture-freeze blockers remain narrowly scoped:** exact terminal
selector/slot rules including empty sets and claimed nonzero exit codes;
multi-label cohort member counting; conditional Expansion/Gather
reconvergence; crash/lineage recovery of guard proofs; and canonical
outcome-set/guard-proof/reuse record encodings. The spike's
`GuardProof` and `out_set` are reference-model representations, not
a frozen serialized schema or TOML grammar.

## 2026-11-13 — Reconciliation against the 0.6 semantic amendment

- The controlling 0.6 architecture is **consumer-pull admission**, never producer-side `policy`/`route` fan-out. 0.5.1 authoring and records are explicitly historical. The semantic amendment and candidate record protocol take precedence over earlier singleton-outcome or scalar-cohort prose.
- **Resolved** is one engine disposition with a canonical set of zero or more authored labels. Normal exit zero can resolve with an empty set; claimed nonzero exit selectors may resolve; unclaimed nonzero exits and missing selector/required slots are failures, never negative eligibility proofs. Selected labels accumulate all matching per-label slot obligations. This is a **candidate production classifier contract** pending real-binary proof, not a frozen canonical encoding.
- A guarded input selects the **current-occurrence** value or pins `Absent` with a settled classifier fact from the selected lineage cut; neither failure nor missing records prove exclusion. Ordinary historical optional reads retain their bounded causal-latest contract. `input.when` is a staged syntax experiment, not a frozen authored key.
- Same-classifier label OR evaluates atomically against a single completed result. The reference model implements `OutcomeAny`; staged production `normalize_authored_admission` still splits the OR and must be reconciled before conformance. Independent-producer racing OR remains conservatively refused.
- Each multi-label cohort member counts once under a typed criterion. Conditional static plus selected Expansion/Gather joins require closed populations and exact mapped occurrence identity, not the mere existence of a similarly named Gather in another visit.
- Durable proof ownership is the pinned `ActivationResolution` and `ResolvedInputSet` referenced by the consumer `AdmissionDecision`; CAS Preserve is not RecordRegistry authority. The Registry atomically admits decision/Activation/applicable LoopVisit after complete input preservation; recovery uses only facts visible in the selected continuation cut. Exact reuse must verify the full outcome selector contract and preserve current Activation resolution identity.
- PR #157 now includes the staged authorized 0.6 production ancestry **and** experimental tests, but the active 0.5.1 CLI path has not been rewired. Newly added real-binary tests are not yet verified green. Do not describe the consolidated PR as reference-model-only, claim production conformance, freeze TOML/record schemas, or create another PR for the same effort.

## 2026-11-25 — GroupStop lineage placement (part of plan items 1.3 and 6.4)

- `BranchOwnership::read` decodes `GroupStop` and owns it by its writing continuation, so sibling resumes sharing a scope continuation never see each other's stop (Y1). Recovery refuses a stop whose scope continuation is not the writer or its ancestor, or that names a loop visit or anchor outside the selected lineage.
- Nothing schedules from a stop yet. `resume` refuses a branch that carries one, so a stopped member cannot be relaunched; reclamation still refuses the family. Items 1.3 and 6.4 stay unchecked.
- Two `giwri-ritual` tests that required overlapping exit labels to be refused were brought to the 2026-11-12 amendment: overlap is accepted, mixed selector families are refused.
- The real-CLI 0.6 conformance tests remain red because the active CLI accepts only schema 0.5.1 and has no `giwri graph`.

## 2026-11-25 — `giwri validate` accepts 0.6.0 (plan phases 4.3 and 5, except 5.7)

**Landed.** The schema table has a `0.6.0` row (Ritual domain 0.4.0; the fault-overlay and project domains are unchanged). `SCHEMA_VERSION` is still 0.5.1, the version this build executes, so 4.3 stays unchecked until it moves. `ConsumerRitualDocument` is a separate type: `RitualDocument::parse` refuses 0.6.0 with `SchemaNotExecutable`, so no executing, recording, or explaining command can be handed one. 0.5.1 identities are untouched. `ValidatedConsumerRitual::validate` runs every check: declarations, the dependency graph, the loop forest, computed scopes and uniform lifting, the reachable-state analysis of every scope, gate-anchored loops and exits, member reads, exact reuse, entries, and the work ceiling. The single-loop explorer and the two staged result-alphabet scans are replaced by that one analysis.

**The reference model decided these.**

- Same-classifier label OR is one atomic membership condition. The staged normalizer split it into alternatives.
- A guarded input's dependency is in the required skeleton (`model.rs`, `EdgeKind::Input`), so a cycle through one is `UnboundedCycle`; but the guarded source is never in the unconditional frontier, and a guarded slot does not narrow what an admission is anchored on. The staged graph left it out of the required skeleton, which put a recurring guarded branch outside its own loop.
- Cohort members are counted by a set of labels, once each, and the static fail-fast alphabet has no `cancelled` member (`checker.rs`, cohort results).
- Several consumers of one exhaustion, and a consumer of a continuing producer's bare disposition, are accepted when nothing they reach continues (`spikes/admission-model/tests/staged_loop_specimens.rs`). The staged explorer refused both for lack of analysis.

**Production is stricter than the model in these ways, and each refuses.** The §7.1 limit is 10⁵ states where the model's is 2·10⁶, so one specimen, `per-visit-cohorts`, is refused as `StateSpaceTooLarge`. §7.3 satisfiability (`UnsatisfiableAdmission`, `PreviousNotAdmitted`) has no model counterpart. `exact` reuse through a data read follows X1 (`rev8_3_refined`). The unsupported forms are listed in `docs/authored-surface-schema.md`. An Expansion's population is counted as 1,000 members, which the engine must enforce when it exists.

**Evidence.** `reference_model_expectations.toml`, generated by `scripts/record-admission-expectations.sh`, holds every Ritual the model's test suite compiles, plus the smallest mutation for each distinct set of refusal codes. The committed test compares the complete set of codes under the model's own result alphabets, and requires a refusal under the derived alphabets wherever the model refuses. Not covered: what the model cannot express (value and attempt atoms, stdin, evidence dispositions, Publish ordering, runtimes), specimens with no authored form (projections), the diagnostics' locations, and refusals the model does not have.

**Remaining in this layer.** The §7.3 coverage reports need a command (7.2), so 5.4 stays open. 5.7 and everything that executes is untouched. No code is ported for count-form removal, projections, `AlternativeScopesDisagree`, `SingleAttachmentViolated`, `AgainNotExitGated`, `PerVisitReachesContinuation`, `AmbiguousPreviousVisit`, or `PreviousVisitUnclassified`: the default preset does not report them.

## 2026-11-25 — Static topology document and `giwri graph` (parts of plan items 1.5, 5.7, and 7.2)

**Landed.** `giwri graph <path>` validates a 0.6.0 Ritual and renders its static topology: a text view by default, and under the global `--json` the `giwri-protocol` `StaticTopology` document (`STATIC_TOPOLOGY_SCHEMA = 1`) inside the `PROTOCOL_VERSION` envelope. The JSON is the RFC 8785 encoding of `giwri-domain`'s `CanonicalJson`: the envelope is serialized with serde, parsed by `CanonicalJson::parse`, and written with `to_canonical_bytes`, so no second encoder exists (Y7). A 0.5.1 document that validates is refused at `giwri_schema` with `schema_has_no_topology`; one that does not validate keeps its own refusal. A refused 0.6.0 Ritual gets the ordinary located error envelope and no document (Y11: §7.4 does not define a partial document, so none is emitted). Executing commands still refuse 0.6.0 with `schema_not_executable`; 0.5.1 identities and outputs are unchanged.

**One derivation.** `ValidatedConsumerRitual::validate` builds a `ConsumerTopology` from the analysis it has just run and keeps it (`topology()`). Nothing in it is recomputed from the authored file. Where validation did not keep what the document needs, the analysis now records it:

- the reachable-state analysis records **claims**: in each reachable state where a node is admitted (each holding alternative), continues, records an exhaustion, or reads an optional, guarded, template, or previous-visit input, it notes which producer result class it takes up. It also records which result classes occur in some reachable state. These are §6's potential claimants;
- the model keeps each alternative's normalized conditions and the continuation-only members its find already computed;
- the cohort check keeps each group's and Gather's `CohortAnalysis`, now with an `exhaustive` flag (no gap, or a complementary at-least/fewer-than pair, honouring a stop), which decides whether a cohort can settle unmatched;
- exit discovery is factored out of the exit-gate check (`exit_anchors`) and both use it, in the same order, so refusals are unchanged.

**Choices where the plan is silent.**

- *Ids.* A node's id is its authored name; an `Exhaustion` is `<entry>.exhaustion` with `owner` set (a name cannot contain `.`, so no collision). There is no separate cohort-result node: the group or Gather node is the cohort result. Edges have **no id**; anything that names an edge (a loop's back edges, a diagnostic) gives its position in `edges`, which is canonical. Defining an edge id is left to whoever adds the location side table.
- *Order.* Nodes, loops, cohorts and claimants sort by id; edges by (source, target, kind, reads, evidence, state, condition bytes); alternatives by the canonical bytes of their sorted conditions; diagnostics by (code, location, message, nodes, edges). Alternative positions in edges, exits and claims are canonical positions, so reordering `any` changes no byte.
- *Edges.* One per §5.1 dependency. A `when`, `again`, or exhaustion edge is one per (condition, alternative set): two alternatives testing different details of one producer are two edges. A guarded input is a `guarded_input` edge carrying its classifier condition, plus an `input_guard` edge from the classifier. A Summon's read of its own earlier visit, which the dependency graph omits as a self edge, is restored as a `previous_visit_input` back edge. The exhaustion edge is never a back edge; `again` and `previous` and previous-visit inputs are.
- *Roles.* `lead_in` is a required-skeleton ancestor of a loop entry, outside that loop, in its parent's visit; `side_branch` is a node in a loop's scope that is not a member of it; `cohort_gate` is a group, or a Gather that declares outcomes; `exit_consumer` is a claimant of some loop exit. A node may hold several roles, sorted.
- *Loop sibling order.* The number of sibling loops some member of which precedes some member of this loop.
- *Claimant cases.* Each declared outcome label, then each disposition that occurs with no label (`resolved` only when it can resolve with no label), then exhaustion. A case lists its claimants, `claimed` (`all`, `some`, `none` of its reachable result classes), and `ends` (the leaf an unclaimed result becomes) when not every class is claimed. A claimant whose alternative tests other labels of the producer is not listed under this label. A Gather or group lists every member result as claimed by the cohort; an exhaustive cohort has no `contract_failed` case.
- *Diagnostics.* Codes `unhandled_outcome`, `unhandled_failure` (annotated with the consumers that required the producer and do not take the failure), `unhandled_exhaustion`, `cohort_coverage_gap`, `cohort_coverage_unexamined` (examination was truncated and the outcomes are not exhaustive), `cohort_uncounted_result`, `cohort_vacuous_outcome`, `timing_dependent_input`, `continuation_only_on_final_visit`, `side_branch_per_visit`. A plain unclaimed `resolved` is an ordinary success leaf and is not reported. Locations are authored key paths without array positions (for example `ritual.summon.escalate.input`), so authored order cannot move them.
- *Ceilings.* Each Summon's worst-case Activation count and their total against 100,000; the deepest loop nesting against 8; the expansion population limit of 1,000 (the count, not a measured value).

**Omitted, and why; items stay unticked.**

- Source locations and the location side table: phase 4's span-preserving parse does not exist.
- The definition digest: the canonical record it names is not defined for 0.6 (the validate payload says the same).
- Site results among the claimants: an expansion site's only result is its population, which the Gather claims.
- The runtime overlay, `giwri check`, and `--format json` (the CLI's global `--json` is used, as §7.4 says).
- Golden overlays for the §2.3 round (part of 1.5).

So 1.5 (needs overlays), 5.7 (needs the digest identity and the side table), and 7.2 (needs the overlay and `check`) stay unchecked.

**Evidence.** `crates/giwri-cli/src/graph_command/tests.rs` runs the command in process. The expectations for the three §2 specimens were written from §§2 and 5 before the command existed. Goldens for every accepted 0.6 fixture are in `crates/giwri-cli/src/graph_command/goldens/`; they were read against the fixtures by hand, and the test compares the canonical bytes of the golden envelope with the output, so the goldens pin bytes. Reversing every array but `command`, and adding comments and blank lines, changes no byte. Each document's references resolve.

**Known weaknesses.** Claims come from the abstract reachable-state analysis, so they inherit its over-approximations: an outside fact supplied as "any class" can make a claim look broader than any run. `some` coverage is counted over result classes, not over probability. Exit `reaches_continuation`, roles and sibling order are read off the model, and the model's ordering matrices are the only witness for sibling order. The text view is a plain listing, not a layout.

## 2026-11-25 — The 0.6 runtime (plan items 6.1–6.5, partial)

`giwri awaken` now executes a `giwri_schema = "0.6.0"` Ritual. The 0.5.1 producer-routed path is unchanged: the document is read once, and a 0.6 declaration branches before the 0.5.1 load. `CANONICAL_RECORD_SCHEMA` is **not** bumped; no existing family is re-identified. Every 0.5.1 identity is byte-identical (new members are additive and only emitted by the 0.6 path, new schemas are only written by it).

**Shape.** The run root is admitted exactly as in 0.5.1 (project Capture, then the `GraphInstance`, root continuation and invocation values in one transaction). The `ConsumerScheduler` (`giwri-engine/src/consumer_admission.rs`) then decides from an `AdmissionProjection` of durable facts; the CLI driver (`giwri-cli/src/awaken_command/consumer.rs`) records every decision of a step before launching what it admits, runs Wakings on scoped worker threads up to `--max-in-flight`, and settles each fact from its recorded fate. Admission reads the validator's compiled plan (`ConsumerExecutionPlan`: normalized alternatives, frontiers, loop forest); the scheduler re-derives none of it. The activation ceiling (100,000) is enforced per step; expansions are refused, so the 1,000-member population limit is enforced only by the validator.

**New and changed record families** (each independently versioned):

- `AdmissionDecision` schema 2 (schema 1 was never emitted). Members: `owner` (the writing continuation), `key` {`scope_continuation`, `consumer`, `scope_path` (the ancestor visits' `LoopVisit` ids, outermost first), `anchors` (sorted by canonical string)}, `kind` (`when` / `first_visit` / `again`), `alternative` (normalized conditions: `outcome {producer, any_of}`, `disposition {producer, disposition}`, `exhausted {loop}`), `evidence` (one per condition, the fact read and, for an Activation, its settling fate record), `activation`, `resolved_inputs`, and `visit` for a loop entry. An entry's own visit is in `visit`, not in `scope_path`, so the key names the scope it was admitted *from*.
- `ResolvedInputSet`: an additive `admission` member, positional by authored input, each `value {fact, resolution (same_visit/previous_visit/enclosing_scope/exited_loop), guard?}`, `absent {guard?}`, `given`, `visit_number {number, visit}` or `visit_limit {limit}`. A guard proof names the classifier Activation **and its settling `ActivationResolution`**, the label and the membership boolean. Absent when the member is absent; 0.5.1 sets never carry it.
- `ActivationResolution` schema 4: a sorted `outcomes` set (possibly empty) with exit selection evidence; schemas 1–3 decode with their original meaning.
- `Exhaustion` schema 2: adds `anchors` (the decision point; Activation, GroupResult or Exhaustion ids).
- `LoopVisit`: schema 2 visits may name an `AdmissionDecision` back edge (an `again`); schema 1 still requires a `RouteDecision`.
- `Activation` origin `{"kind":"admission","decision":…}`.
- `GraphInstance`: a consumer-declared instance writes `"surface":"consumer_declared"` and omits `normalized_ritual` and `elaborated_graph`, which the 0.6 surface has no definition of; the decoder refuses the marker mixed with either. `why` and `resume` read the members as optional.
- New `GroupResult` (`group_result` / domain `group-result`): owner, the occurrence key (shared with `GroupStop`'s), sorted members, the selected outcome or none, and an optional stop. New `MemberClaim` (`member_claim`): owner, occurrence key, member, `launch` / `cancel` / `stop` / `settlement`. `MemberClaim` is written for a fail-fast member's `launch` (before it starts) and `cancel` (with its `cancelled` `TerminalDisposition`, in one transaction); `stop` and `settlement` claims are not yet written.

**Atomicity.** As the freeze document says: every body is preserved to the CAS first, then the decision, Activation, input set and any visit are admitted in one registry transaction. A crash before the transaction admits nothing; a retry admits all (tested by a mid-transaction abort in `consumer_record_writes.rs`). Exhaustion, GroupResult and GroupStop are single-record transactions.

**Recovery.** A consumer-surface branch has its own lineage law (`validate_consumer_lineage`): decisions and Activations name each other; one decision per causal key (a different body is reported as a divergent claim, an identical one as a second occurrence); every visit is schema 2 and minted, in order, by the decision that names it; no producer-routed control family may appear. `GroupResult` and `MemberClaim` are execution-segment families. `resume` rebuilds the projection from the selected lineage alone and resumes a settled branch as no work; it **refuses** unfinished 0.6 work rather than guessing (sound, not yet complete).

**Choices where the plan, freeze document or model were silent.**

- An `Ambiguous` bounded walk (more than one non-dominated hit) is a hard scheduler fault, where the model records Absent plus a violation: the validator should have refused such a Ritual, so reaching it at runtime is an integrity failure.
- Several holding alternatives in one scope each admit (the model's behaviour); for one key the first recorded alternative wins.
- The scheduler waits for settlement; it never anchors on a pending projection.
- An unconsumed `Exhaustion` is a failure leaf (plan §6 counts `exhausted` within failure).
- A cohort member's result is its label set, `resolved` for a resolution without a label set, otherwise its disposition keyword; the cohort outcome comes from the shared `settle_cohort` once every member has settled.
- One Summon reading the same visit value through two inputs is supplied once; reading visit values of two different loops in one Summon is refused, because the typed-delivery layer names `visit.number` without its loop.

**Refused at runtime (nothing durable written):** Capture/Publish Summons, fail-fast groups with `--max-in-flight` above 1, `reuse = "exact"` (the reuse key does not bind the selector contract — plan §15 row "outcome-bearing exact reuse"), `stdin`, `--entry`, history association (pass `--unlinked`), state, expansions/Gathers, evidence inputs, invocation and project values as inputs, environment-delivered slots, collection inputs, overlapping input values, and value/detail/attempt conditions.

**Fail-fast, serial only.** With one Activation in flight a stop is decided only after the member that fired it settles, so no member is running: the stop records its `GroupStop`, then each queued member of the occurrence gets a cancel claim and a `cancelled` fate without starting, and the stopped cohort's `GroupResult` names the stop. No partial output can be published, so no staging is needed. With more than one in flight a running member's output would need durable private staging and settlement arbitration (plan revisions 8.6/8.7), which do not exist, so such a run is refused before anything is written. A member is matched to its occurrence by sharing the occurrence's scope and anchors, as the scheduler's own test harness assumes; a member with anchors of its own beyond the group's common anchors would not be cancelled (not reachable with the specimens tested). Recovery does not yet cross-check claims against fates.

**A target test contradicts the frozen contract.** `consumer_unclaimed_exit` expects exit 0 against `{fail = 1, retry = 75}` to be `execution_failed` with one failure. The freeze document §1 (line 49 records that the earlier rule was superseded), the 2026-11-13 reconciliation, plan item 13's conformance list (line 1427: "an ordinary exit 0 giving `resolved`/`outcomes = []`"), the model, and the conformance test `exit_zero_without_matching_labels_is_resolved_with_empty_set` all say it is a successful empty set. The engine follows the contract; the test is left unedited and fails. Plan rows at lines 1591 and 1753 still state the superseded rule and should be corrected.

**Existing test this contradicts.** `giwri-cli` `execute::tests::a_consumer_declared_ritual_is_validated_and_nothing_else` asserts that `awaken` refuses a 0.6 Ritual with `schema_not_executable`. That was the contract before this runtime; the authorized plan and the target tests require `awaken` to execute 0.6. It is left unedited and now fails (the run is refused with `unsupported_execution` because it does not pass `--unlinked`). Its `inspect` and `why` assertions still hold. It should be narrowed to those commands when the owner accepts the change.

**Not done.** 6.4's stop and settlement claims, durable private staging, and cancelling a running member (`fail_fast_partial_artifact` fails at the concurrency refusal); 6.3's state selection; 6.5's reuse witnesses (reuse is refused); resuming unfinished 0.6 work; 0.6 `inspect`, `why` beyond the graph-instance view, and `ritual record` (still refuse 0.6.0).

**Resolved in review (2026-11-25).** Both contradicting tests now follow the amended contract, because a newer authoritative rule beats a test written before it. `consumer_unclaimed_exit` (written 2026-11-09, before the 2026-11-13 amendment) now asserts a resolved result with no failure, and is renamed `unclaimed_zero_exit_resolves_with_an_empty_outcome_set`. `a_consumer_declared_ritual_is_validated_and_nothing_else` becomes `..._validated_and_run_but_not_explained`: `inspect` and `why` still refuse, and `awaken` now runs it. `giwri validate` no longer reports a 0.6 Ritual as not executable; its payload drops `executable`, because whether `awaken` runs a given Ritual now depends on the runtime refusals listed above. Plan review rows that stated the superseded rule now say so.

## 2026-11-25 — Fail-fast groups with more than one member in flight (item 6.4)

The 0.6 runtime no longer refuses a fail-fast group with `--max-in-flight` above 1. It follows plan §4.8 revision 8.7; the canonical admission-model spike models neither staging nor claims, so the plan is the reference here. `CANONICAL_RECORD_SCHEMA` is not bumped and no 0.5.1 path, output or identity changes: every new path is reached only from a fail-fast member of a 0.6 run.

**Arbitration.** `GroupArbiter` (`giwri-engine/src/member_arbitration.rs`) holds one mutex per group occurrence (`GroupStopKey`), shared by the coordinator and the workers. Each member is `Dispatched`, then `Running`, then either `Settled` or `Stopped(fate)`, and its first admitted claim wins:

- *Dispatch.* The launch claim is admitted before the worker starts.
- *Waking admission.* The worker admits its Waking holding the mutex, unless the member is already stopped. So no Waking follows a `GroupStop` (Y3), and a member stopped first never starts.
- *Settlement.* After its output is durably staged, the worker admits the settlement claim holding the mutex, unless the member is already stopped.
- *Stop.* The coordinator admits one transaction holding the mutex, and only then delivers the stop request to each running member. The transaction (`ConsumerFactWrite::Stopping`) holds:
  - the `GroupStop`;
  - a bound stop claim for each member that is `Dispatched` or `Running`;
  - a cancel claim plus its `cancelled` `TerminalDisposition` for each member still queued.

  A crash therefore cannot leave a stop with an open member unclaimed.

**Staging and publication.** `Executor::execute_staged` is the gated attempt.
- Everything the terminal path would have preserved (slot values, stdio fragments, harvested evidence, and the `WakingResult` and fate bodies) goes into the member's private `LocalObjectStore` at `.giwri/staging/<waking uuid>/`, which is synchronized when created. It never reaches the logical CAS. No stdio diagnostic fragment is written on a gated failure either, because it could be partial output.
- `stage_terminal` checks the terminal group and stages it; it refuses an attempt with no fate.
- The settlement claim is then admitted. Only after it wins does `publish_staged_terminal` copy exactly the bound objects into the CAS and admit the result and fate in one transaction. Publication is idempotent.
- A lost claim discards the staging and answers `StagedOutcome::Cancelled`. A won claim whose publication failed keeps its staging for recovery.
- The ungated `execute` path is unchanged.

**Encodings (additive).** `MemberClaim` schema 2 is written only for a bound claim; launch and cancel claims stay schema 1, and the decoder reads both.
- A stop claim adds `"final": <TerminalDisposition id>`, the stable identity of the member's `cancelled` fate.
- A settlement claim adds `"settlement": {"fate", "fate_body", "result", "result_body", "staged": [...], "waking"}`. `staged` is every staged object's digest, sorted by canonical string, and holds both final bodies. That makes the claim body the staging manifest.
- Schema 2 refuses a launch or cancel claim.

**The stop-won member.** It records no `WakingResult`. It closes with its stop claim plus the `cancelled` fate that claim names (`attempted = true` in the report). This is plan §4.8's `cancelled {started: true, outcome: unknown}`: the physical outcome is observed but deliberately not recorded, since no `WakingResult` encoding can carry group-stop evidence today. The fate body comes from `stopped_member_fate`, a pure function of (fate id, member, continuation). Its `observed_at` is the fate id's UUIDv7 instant, the moment the stop was decided, with `ClockQuality::Unknown`. So the runner, recovery and any replica write identical bytes rather than conflicting same-identity bodies.

**Cancellation is real.** `Sandbox::launch_stoppable` is a trait default that refuses. Both implementations override it, and the CLI's `AnySandbox` forwards it.
- Unsandboxed: SIGTERM to the process group the engine leads, then SIGKILL after `STOP_REQUEST_GRACE` (5 s).
- Sandboxed, helper protocol v7: the engine writes one `control stop\n` frame without blocking, and stage 1 relays it to stage 2 from a single-threaded poll loop, because no thread can be created after `unshare(CLONE_NEWPID)`. Stage 2 sends `kill(-1, SIGTERM)` and then, after the grace, `kill(-1, SIGKILL)` inside the PID namespace. The engine's own group kill is the backstop at grace plus the backstop margin.

**Effects.** Validation already refuses `ambiguous_retry = "unsafe"` and effect-capable members in a fail-fast group (`consumer_cohort.rs`). Every member is therefore `safe` and fenceable, and cancelling one can never leave an external effect ambiguous.

**Recovery.** `recover_group_members` runs first in `resume_settled`, and the branch is reselected if it wrote. For each member:
- *Won settlement not yet published.* It is published from staging, then the staging is discarded. Missing or corrupt staging yields `HeldForRepair`, which refuses the resume; it is never converted into a cancellation.
- *Stop claim whose fate is absent.* The fate is admitted.
- *Contradictions.* These are integrity failures, never resolved by picking a winner:
  - two final claims with different semantic bodies;
  - a recorded fate other than the one the claim names;
  - an admitted result or fate whose body differs from the bound digest;
  - a launched member of a stopped occurrence with no final claim.

Staging that no claim names is left alone: it is not authority, and a concurrent run in the same project may own it. After recovery the existing rule applies, so a settled branch resumes as no work and unfinished 0.6 work is refused.

**Reclamation.**
- `GroupResult` is decoded and carries no payload references.
- `MemberClaim` is decoded; its references are a settlement's staged objects. Reclamation refuses with `PendingSettlement` while those objects are still only in staging.
- `AdmissionDecision`, `Exhaustion` and `GroupStop` stay refused with `UnsupportedRecordFamily`. Their bodies name only records, but two existing tests pin the refusal: the typed-body loop in `record_reference_tests.rs` and `unsupported_families_and_decoder_fallback_guards_fail_closed`. The refusal is fail-closed: a project holding any of them is not reclaimed at all, so nothing dangles and no staged payload can be cremated early. Staging is outside the CAS and is never swept.

**Choices where the documents were open.**
- Stop claims are written only for members that are open at stop time. A member whose settlement already won keeps its settlement.
- The stop's fates are minted when the stop is decided and named by the stop claim, so recovery needs no new continuation or writer.
- A failure that the engine could not fully observe, for a member whose stop won, is reported `cancelled`, not as an error. The stop claim is authoritative.
- A gated staging failure before the claim leaves the member unclaimed and its Waking ambiguous. Resume then refuses the unfinished work, as before.

**Conflicts.**
- The unit test `a_fail_fast_stop_cancels_queued_members_and_resumes_settled` (`giwri-cli/src/awaken_command/consumer/tests.rs:435`) asserts that `--max-in-flight 2` is refused with "--max-in-flight 1". That cannot hold once `fail_fast_partial_artifact` passes. It is left unedited and fails at that one assertion; everything before it passes.
- The brief asks reclamation to understand `GroupStop`, but existing tests pin its refusal (above). Both need an owner decision.

**Packaging hazard.** The helper search prefers `/usr/lib/giwri/giwri-sandbox-helper` over the build layout. A packaged helper older than protocol v7 cannot read the control stream, so a sandboxed fail-fast run with more than one member in flight would fail at launch there. The new sandboxed integration test therefore locates the workspace's own helper.

**Resolved in review (2026-11-25).** The owner approved typed reclamation for the three refused families. `AdmissionDecision`, `Exhaustion` and `GroupStop` are now decoded by their owning decoders (`AdmissionRecord`, `ExhaustionRecord`, `GroupStopRecord`). Each names only records, so it contributes no payload references, and a body that does not decode is refused as `MalformedRecordBody`. The two tests that pinned the refusal were changed to pin this instead, and a CLI test reclaims a project that ran a loop to exhaustion and a fail-fast group to its stop. The contradicting `--max-in-flight 2` assertion now expects the concurrent run to succeed, since the slice that refused it was the one that lifted the limit.

## 2026-11-26 — Unwired staged code removed for the coverage gate

The coverage gate found staged helpers that no product path calls; only their own tests reached them. They were removed rather than tested. Each one either predates a runtime that took a different shape or was a convenience that the runtime never adopted:
- `admission_decision_semantics` (the schema-1 `AdmissionDecisionRecord` codec). No runtime wrote it. The runtime writes and reads only schema 2 (`consumer_admission_record`).
- `bounded_causal_walk` (`resolve_bounded_causal_slot` and its fact types). Runtime input resolution walks the admission projection in `consumer_admission`; the staged walk was never connected.
- `classify_exit_gate`, `ExitGateClassification` and `ExitGateClassificationError` (the singleton exit classifier), together with `giwri_ritual::validate_exit_gate` and `ExitGateError`, which only it called. The runtime classifies through `classify_exit_outcome_set`.
- `giwri_domain::select_cohort_outcome_members`. Group results are selected by the runtime's own cohort code.
- ReuseKey layout 4 (`GateSelectorFingerprint`, `with_gate_selector_fingerprint`, `REUSE_KEY_LAYOUT_WITH_GATE_SELECTORS`). Exact reuse on the 0.6 surface is refused before planning, so nothing could key on it. The freeze document now says it was removed. A future 0.6 reuse key has to be designed against the outcome-set contract anyway, not against the singleton selector this draft fingerprinted.
- `ConsumerGateError::TooFewOutcomes` and `OverlappingOutcomes`. The validator never constructs either: one outcome is allowed, and overlapping selectors are allowed by the set-valued contract.

The conformance files that tested only these items were removed with them: engine `bounded_causal_walk.rs` and `exit_gate_classification.rs`, ritual `exit_gate_validation.rs`, and domain `cohort_outcome_members.rs`. So were the module's own unit tests and the layout-4 test in `reuse_key.rs`. Layout 3 keys are byte-identical to before.

**Further removals (same day).** The second coverage pass removed more vocabulary that nothing produces:
- `verify_exit_selection_against_admitted_waking_result` and `ExitSelectionVerificationError`. Branch recovery already ties selection evidence to exactly one matching resolved result in `instance_recovery`, so this standalone verifier had no caller. Its one test (`an_exit_selected_resolution_requires_matching_admitted_attempt_evidence`, with its helper `admit_attempt_result`) went with it; recovery's own tests now cover the same refusals.
- `AttemptKind::Cancelled`. No executor writes a cancelled *attempt*: a stopped member's cancellation is its fate (named by the stop claim), and its attempt ends with one of the four real kinds. The decoders now refuse the keyword like any other unknown kind.
- The outcome-witness plumbing on substitution (`Substitution.outcome`, `outcome_witnesses`, the `Witness` type, and the waking writer's schema-2 reuse-decision branch). Exact reuse on 0.6 is refused before planning, so no substitution can carry an outcome. `ReuseDecision::hit_with_outcome_witnesses` and the schema-2 codec stay, because recovery still has to read them.
- The scheduler's `continuation_follows` deferral. A continuation-only member exists only alongside loop state, which the scheduler already refuses when it is built, so the refusal now names both conditions and the deferral was unreachable.
- The state-placement variants `StateOutsideLoop`, `InitialInsideLoop` and `PreviousOutsideLoop`, which earlier checks made unreachable.
- In the 0.6 driver, the substitution, Capture-fate, unsettled-fate and overlapping-input refusals. The routed Summon declares no reuse and no boundary and keeps final authority, and validation refuses overlapping targets, so each became a stated invariant (`expect`/`unreachable!`) rather than an error nobody can produce.

**Bug found by the pass.** A guarded input whose source was not a producer's slot or disposition (an invocation argument, the iteration, the project Capture or the expansion item) used to validate. If the guard selected its label, the scheduler admitted nothing and the reader never ran; if it did not, the reader ran with the input absent. Validation now refuses such a guard (`UnsupportedGuardedInput`, "only a producer's slot or disposition can be guarded by an outcome"), and `docs/authored-surface-schema.md` lists it among the refused forms.

**Owner decision (2026-11-26): keep the refusal.** A guard's meaning is defined only for a producer occurrence (whether this occurrence of the selected producer is pending, resolved, failed, or proven absent), and a value with no producer has no such occurrence. Admitting the form would need a new meaning, conditional visibility of a value that exists regardless, plus an evidence shape that recovery, `why`, reclamation and history merge would all have to understand. Refusing keeps the choice open: lifting it later breaks no valid Ritual and contradicts no recorded history. The intent is already expressible with a `when` on the reader, or one reader per outcome. The reference model's `require_if` does not refuse such a source but has no specimen of one, so the validator is refusing a case the model leaves undefined, not one it defines differently. If conditional delivery of arguments is wanted (for example, a credential passed only on a deploy path), design it as its own feature with its own evidence record.

## 2026-11-26 — An expansion site requires its collection slot

**Found by investigation, fixed with owner authorization.** Both the reference model and production admitted an expansion site as soon as its collection producer settled, whatever its result. A producer that can resolve without the collection slot (`outcomes.none = { exit = [1], slots = ["note"] }` beside `outcomes.some = { …, slots = ["items"] }`) therefore let the model's engine mint an Expansion, member, and Gather with no collection, contradicting plan §4.9 item 2 ("Its `collection` is a requirement") and `docs/authored-surface-schema.md` ("preserved finite collection slot"). The observable consequence was wrong refusals: the "fallback or gathered result" join (`when = any[split none, gw ok]`) was refused with `NonExclusiveAlternatives`, and a template's optional read of the fallback with `TemplateInputNotAncestor`. No reference specimen had a collection producer that could omit its slot.

**Fix.** The model's checker `holds()` and engine `evaluate_rule` now require the site's collection to be present; production's `admission_reachability.rs` `holds()` requires `collection` to be supplied. Evidence: `spikes/admission-model/tests/slotless_collection.rs` (red, then green; whole model suite green), the re-recorded `reference_model_expectations.toml` (one new specimen, `fallback-or-gathered`, accepted; no existing verdict changed; pinned count 298 → 299), and `refused_rituals.rs` `a_site_is_admitted_only_when_its_collection_is_present` (both probes, red, then green). The 0.6 runtime still refuses expansions, so this changes validation only.

## 2026-11-26 — Set-valued cohort outcomes (owner decisions)

Review of the cohort model found that exclusive cohort outcomes cannot tell a crash from a "no", that labels and dispositions shared one criterion namespace, and that `all = "yes"` approved a zero-member Gather. The owner settled eight decisions on 2026-11-26, recorded in full in [the set-valued cohort plan](2026-11-26-set-valued-cohort-outcomes.md) §2 and amended into the admission plan §2.4 and §4.7–§4.9 and §7.3:

1. **Typed disposition criteria.** `of`, `all`, `any`, and `stop-on` take authored labels (`"yes"`) and engine dispositions (`{ disposition = "execution_failed" }` or a list) with distinct spellings, singly or mixed. `{ disposition = "resolved" }` counts every resolved member.
2. **Set-valued cohort outcomes.** A resolved cohort reports every declared outcome that holds; overlap is accepted and the cohort exclusivity refusal (`CohortOutcomesOverlap`) is withdrawn.
3. **No outcome holding is not a failure.** The cohort resolves with an empty set and its label consumers are proven excluded, like a Summon's unclaimed exit 0. `group_outcome_unmatched` and `gather_outcome_unmatched` are retired.
4. **Percentages at n = 0.** `at-least "P%"` is false and `fewer-than "P%"` true; they stay exact complements at every n.
5. **`"empty"` is renamed `"vacuous"`** and co-holds with other outcomes instead of taking precedence. `"empty"` is refused with a hint; 0.6 is unfrozen, so no alias.
6. **Trivial thresholds are refused:** `at-least`/`fewer-than` `0` or `"0%"`. A plain dependency says the same.
7. **Disposition names are reserved** as outcome names on every Summon and cohort, derived from the domain `Disposition` enum. A bare disposition spelling in a criterion is refused with a hint to write `{ disposition = … }`.
8. **Cancellation recovery goes through the group's outcome** (`"stopped"`). `{ disposition = "cancelled" }` is refused in count criteria and `stop-on`, where it can never hold.

**Consequences.** After a stop the outcome set is `{stopped}`, or empty if `"stopped"` is undeclared, and count forms are not evaluated, so §4.8's fail-fast determinism is unchanged. `GroupResult` records `outcomes` (sorted, distinct) under a family schema bump to 2, with no `CANONICAL_RECORD_SCHEMA` change; `<cohort>.disposition` delivers `{ outcomes, n }`. The reachable-state analysis derives a cohort's alphabet as its reachable outcome sets: exactly within the distribution budget, and beyond it (large expansion populations) by a sound over-approximation (pairwise co-holdable label sets, the empty set only when not provably exhaustive, exact n = 0 and stopped sets). A criterion label no member can produce is refused (`UnproducibleCohortLabel`). Coverage stays reported: `cohort_coverage_gap` for an empty outcome set, `cohort_uncounted_result` only when a gap exists, and the "holds vacuously at n = 0" report is removed.

**Implementation choices the plan left open (2026-11-26).**

- *Member results as names.* Because disposition spellings are reserved, a member result is carried as one set of names: a resolved member's labels plus `resolved`, or a failed member's one disposition. A typed atom matches by its spelling. `{ disposition = "resolved" }` therefore counts every resolved member, and a bare label can never match a disposition.
- *Which labels a member "can produce".* Production refuses a criterion label that no member Summon declares as an outcome on the authored surface; it does not use the derived alphabet. The reference model's member alphabets are exploration oracles, not the authored surface, and its recorder declares every criterion label on each member that declares any outcome. The model therefore refuses `UnproducibleCohortLabel` only when no member declares an outcome at all. Under the recorded surface the two rules agree.
- *Result alphabet beyond the budget.* The enumeration budget is `MAX_GAP_DISTRIBUTIONS`, shared with the coverage report. Past it, the outcome sets come from the over-approximation in §4.7, capped once they exceed `MAX_RESULT_CLASSES`. Above that cap the result alphabet is refused as too large.
- *Engine encoding in the model.* The model's execution engine records a cohort's outcome set as a bit mask over its declared outcomes. That way an outcome set reached under a historical broken configuration is still representable. The checker uses the exact reachable sets.

## 2026-11-26 — Runtime parity for inputs and conditions (PR 157 slice 1a; plan item 6.3)

`giwri awaken` on 0.6 now executes, records and cold-resumes-as-settled: invocation and project values as inputs; `<p>.disposition` reads (Summon and cohort) and their field projections; environment-delivered and collection slots; `stdin`; value, `detail` and `attempt` conditions; retained-evidence inputs; and loop state (`initial`/`previous`), including continuation-only members. Visit values of two loops in one Summon (§4.4) now run. The reference model (`spikes/admission-model`, rev8_3, Walk) was followed wherever the plan was silent. `CANONICAL_RECORD_SCHEMA` is not bumped; every new member is additive and written only by the 0.6 path.

**Wire-format and semantic choices (smallest layout where the plan left it open).**

- *Disposition JSON.* A Summon's `<p>.disposition` is `{"detail": <DispositionDetail canonical record or null>, "disposition": <keyword>, "outcomes": <sorted label array, or null unless resolved>, "schema": 1}`; a cohort's is `{"n": <members>, "outcomes": <sorted array>, "schema": 1}`. It is delivered as an engine-projected JSON file (or a typed field projection), with source `Resolution(<p>.disposition)` and provenance the settling fate record (`ActivationResolution` or `TerminalDisposition`) or the `GroupResult`. The validator's field vocabulary is now `disposition | outcomes | detail | schema` for a Summon and `outcomes | n | schema` for a cohort; the singular `outcome` field is refused (plan §4.2 asks for an `outcomes` set; `schema` versions the layout).
- *Delivery routes.* Whole tree, file and JSON slots, `project.capture` and retained evidence are ordinary routed inputs; field projections, environment deliveries and collection slots go through typed delivery (`VerifiedTypedValue`). Each typed input is prepared alone and the results are unioned (`PreparedTypedInputs::absorb`), so two loops' `visit.number` no longer collide; validation already refuses one environment name or two stdins.
- *Admission positions.* `ResolvedInputSet.admission` lists the authored inputs, then stdin, then the entry's state selections (one per declared state, `value` or `given`). An invocation value, the project Capture and a state's invocation `initial` pin as `given`.
- *State.* Visit 1 selects `initial` (a `given` for invocation/project sources, else the bounded walk to its slot); visit n+1 selects `previous` by the walk from the again-anchors. The selection is stored on the entry's fact; every other reader of `E.state.s` walks to E's visit and reads its selection, so the pin names the **source fact**, not the entry (§5.4 provenance). After the loop a reader gets the exiting visit's selection with resolution `exited_loop`. A missing selected slot leaves the visit unadmitted (the model's behaviour).
- *Continuation-only members.* Admitted only when `again` holds at the decision point and the visit ordinal is below the budget, so an exhausted visit does not run `fold`.
- *Observed conditions.* A value, `detail` or `attempt` test compiles to `PlanTest::Observed(i)` on the producer's node (`PlanNode.tests`, from the validator's result alphabet); a settled result records the set of satisfied test indices, evaluated once by the shared route evaluator (`observed_condition_holds`). In `AdmissionDecision` the condition is `{"kind":"observed","test":<topology condition record>}`, and its evidence carries an optional `waking_result` (the governing `WakingResult`) for a detail or attempt test, which is what the test read.
- *Evidence.* An evidence input is present iff the producer's failed attempt (`execution_failed` or `contract_failed`) retained a candidate satisfying the slot; otherwise it is an explicit `absent`. Evidence delivered by environment, or of a collection slot, is refused before anything runs (no deliverable form).
- *Cold resume.* The projection is rebuilt from the recorded fates: satisfied tests are re-evaluated from recorded JSON outputs and `WakingResult`s, and state selections are read back from the entry's recorded pins.

**Still refused at runtime:** expansions/Gathers, Capture/Publish Summons, `reuse = "exact"`, `--entry`, history association, resuming unfinished 0.6 work (and so restarting recorded nested visits), evidence delivered by environment or of a collection slot.

**Tests changed.** In `giwri-cli` `consumer/tests.rs`: `an_unpinnable_input_stops_the_run_and_leaves_unfinished_work_unresumable` removed (its invocation-by-environment case now runs; the property is kept by `an_undeliverable_value_stops_the_run_…` in `delivery_tests.rs`); `reads_this_runtime_cannot_deliver_stop_the_run` and `stdin_and_collection_reads_are_refused_where_they_are_reached` removed (every form they pinned now runs and is covered in `delivery_tests.rs`); the "two different loops" refusal tail of `nested_loops_restart_per_parent_visit_and_resume_settled` removed (covered by `visit_values_of_two_loops_reach_one_summon`); `unsupported_surfaces_are_refused_before_anything_runs` gains the evidence-of-collection refusal; its stdin case (stdin from an invocation value) stays, because validation, not the runtime, refuses it. `invocation_and_project_values_reach_…` also delivers an unshaped argument (opaque JSON). In `giwri-engine` `consumer_admission/tests.rs`: `state_and_evidence_reads_are_refused_when_the_scheduler_is_built` and `a_continuation_only_member_comes_only_with_refused_loop_state` removed, and the value/detail/attempt refusal in `unsupported_plans_and_budgets_are_refused_before_any_decision` removed, replaced by scheduler tests of state selection, continuation-only exclusion, missing state slots, evidence presence/absence and observed tests. `consumer_admission_record` `only_runtime_evaluated_conditions_have_a_recorded_form` becomes `every_condition_on_a_producer_has_a_recorded_form`. The conformance tests for disposition projection now use `outcomes`/`schema` and refuse `outcome`.

## 2026-11-27 — Boundary Summons and exact reuse on the 0.6 runtime (PR 157 slice 1b; plan item 6.5)

`giwri awaken` on 0.6 now executes explicit Capture and Publish Summons and `reuse = "exact"`, records them, and cold-resumes a settled branch as no work. `CANONICAL_RECORD_SCHEMA` is not bumped and no 0.5.1 identity moves: every new member is absent unless an outcome contract or a 0.6 boundary Activation writes it. The reference model was followed where it speaks (`classification.rs` `compatible_reuse`); elsewhere `docs/boundary-summon-semantics.md` and the 2026-09-05 exact-reuse decisions govern.

**One crossing implementation.** The Capture observation, safe Publish, displaced-root refusal and terminal recording moved out of the 0.5.1 decider into `giwri-cli` `awaken_command/boundary_crossing.rs` (`Crossings`), and both traversals call it; the 0.5.1 decider keeps only what is its own (where a Publish's source comes from, the route facts). Behaviour is unchanged and pinned by the existing 0.5.1 boundary tests.

**Boundary Activations (wire and semantic choices).**

- *Admission.* A boundary Summon is admitted like any other: `AdmissionDecision`, `Activation` and a `ResolvedInputSet` in one transaction. Its input set routes nothing; its `admission` member lists the positions the plan declares — for a Publish, one `value` pin of the source fact after the (empty) inputs and stdin, so the value published is named durably, as plan §5.4 asks of every read.
- *Crossing.* Engine-side and synchronous in the coordinator, with no Runtime, view, Waking, timeout or retry, under `InvocationCause::Boundary` of this continuation and executor. A Publish's source is the pinned fact's slot, read as any whole-slot input is.
- *Settlement.* Exactly as 0.5.1: a resolved Capture's `CaptureRecord` is its fate and supplies its one tree slot (`ValueSource::Capture`, provenance the observation); every other crossing records a `TerminalDisposition` and its `BoundaryFailure` together. `publish_ambiguous` and `execution_failed` are ordinary settled failures a `when` reads; nothing republishes.
- *Evidence and dispositions.* `AdmittedEvidence` may name a `Capture` as an Activation's settling fate, and a `<p>.disposition` typed value may be authoritative by one; both are additive acceptances. A resolved Capture's disposition reads `outcomes = []`, as any resolved Summon without labels does (the projection now keys `outcomes` on the disposition, not on the presence of a resolution).
- *Recovery.* A Capture-resolved Activation is recognized by the recovered frontier's `boundary_resolved` row and its observation's tree.
- *Still refused:* a boundary Summon (or an exact-reuse one) as a fail-fast group member — the settlement arbitration stages and stops Wakings, and neither has one. Boundary Summons as expansion templates stay refused by validation (`boundary-summon-expansion-template-decision.md`), and `project.capture` is not publishable on this surface (validation).

**Exact reuse (plan §15 row "outcome-bearing exact reuse", now resolved).**

- *Key.* `ReuseKeyBody` gains an `outcomes` member only for an Activation classified by an outcome contract: `{label: {"exit": [sorted codes], "slots": [sorted outcome-specific slots]}}`, an absent and an empty slot list alike. It is the classification half of the declared result contract beside `slots`; common slots are derivable and not restated. `REUSE_KEY_LAYOUT` stays 3: an unclassified key is byte-identical, and a classified one differs by the member's presence. No definition digest is keyed (key = process-visible contract plus declared result contract, as ratified).
- *Eligibility.* A source must match classification with the request: unclassified with unclassified; a classified request takes only a schema-4 source with exit selection evidence whose exit, under the *requesting* contract, re-derives exactly the recorded label set and exactly the resolved slot names (an unclaimed nonzero exit derives nothing). Selection evidence is checked, never trusted. A source that fails is skipped (a `no_source` miss when nothing else is eligible), never an integrity failure. Schemas 2–3 stay ineligible.
- *Witnesses.* A classified witness vector is (values, label set, exit); a hit from a classified source is recorded as `ReuseDecision` schema 2 (`hit_with_outcome_witnesses`), and its substituted `ActivationResolution` is schema 4 with the source's label set and exit evidence and a substitution basis.
- *Runtime.* A substituted Activation settles with no `WakingResult`, so observed tests and evidence that read one cannot hold on it (validation already refuses attempt predicates on reused Summons); it admits its consumers through the same `settled_result` as an attempted one, and recovery reads its schema-4 resolution like any other.
- *Testing a hit.* A real hit needs a kernel-confined source under a provider's strong identity; the bootstrap Runtime a test can run has neither, so every real test run misses with `weak_runtime_identity`. The engine tests cover finding and recording a classified hit; the CLI test answers one launch with a substitution recorded through `record_substitution` (a `cfg(test)` thread-local seam in the driver) to show settlement, identical downstream admission and a settled resume.

**Tests changed.** `consumer/tests.rs` `unsupported_surfaces_are_refused_before_anything_runs`: its Capture and exact-reuse refusal cases are replaced by the fail-fast-member refusal and the boundary-template refusal, because both surfaces now run. `reuse_lookup` test fixtures gained an optional-contract lookup; no assertion changed.

**Still refused at runtime:** expansions/Gathers, `--entry`, history association, resuming unfinished 0.6 work, evidence delivered by environment or of a collection slot, value-selector outcome contracts, and boundary or exact-reuse fail-fast members.

## 2026-11-27 — Resuming unfinished 0.6 work, entry selection and history association (PR 157 slice 1c; plan items 6.2 and 6.3)

`giwri resume` of a 0.6 branch no longer refuses unfinished work, and `giwri awaken` on 0.6 accepts `--entry` and answers the history-association question instead of requiring `--unlinked`. `CANONICAL_RECORD_SCHEMA` is not bumped, no record family gains a member or a schema, and no 0.5.1 identity, output or path changes. The reference model (`spikes/admission-model`) is not consulted for anything new: a resumed scheduler decides from a projection of the recorded facts with the same `ConsumerScheduler`, so it reaches the decisions it would have reached had the run not stopped.

**Resume (semantic choices).**

- *A derived projection.* The resumed driver starts from the selected lineage's records alone (`recovered_projection`, now also returning each fate, governing `WakingResult`, boundary Capture, `LoopVisit` by path, and `GroupStop`), under the instance's pinned DefinitionText, pinned entry selection and pinned `InvocationValues` (the 0.5.1 `load_pinned_invocation_facts`, now taking the argument declarations). The current file is never read: "resume means continue the same graph instance against the definition revision that instance was created from" (`docs/workflow-definition-lineage.md`; `docs/control-execution-semantics.md`, "Partial resume"). Loop budgets come from the pinned invocation values, so a loop with no recorded visit yet resumes with its real budget.
- *A child continuation.* Exactly as 0.5.1 (`admit_child_continuation`, extracted from the 0.5.1 path and shared): admitted before anything the resume records, owning every new record. Every causal key the resume writes — `AdmissionDecision`, `GroupStop`/`GroupResult`/`MemberClaim` occurrence keys, `Exhaustion` — names the lineage's **root** continuation as its scope continuation (plan §5.5), so the scheduler's existing per-key dedupe over the recovered projection is what guarantees nothing settled or admitted is admitted again. A visit minted after the resume is owned by the child; a first visit's key names its minting continuation, as the landed `LoopVisitRecord` decoder requires.
- *The unsettled frontier.* Each `AdmissionDecision` whose Activation has no fate is relaunched, in admission order, against the `ResolvedInputSet` its admission recorded (the plan names that set). Its typed deliveries (environment additions and view scopes) are prepared afresh from the recorded positional pins, converted back to the scheduler's `PinnedInput` vocabulary, through the same `inputs()` that prepared them, as 0.5.1 re-prepares typed inputs on resume. A boundary Capture with no observation crosses again.
- *Ambiguity (`docs/effect-ambiguity-and-retry-semantics.md`).* A Waking with no result is relaunched only as its recorded policy fences it: a `safe` one at the recorded fencing coordinates (ordinal after the ambiguous attempt, naming it). An `unsafe` one, or an unresolved Publish, holds the whole branch (plan §6 "held"): the resume is refused before a child is admitted, with the 0.5.1 messages. Under final attempt authority every 0.6 attempt settles its Activation with its result, so an "observed attempt that left the Activation unresolved" cannot arise.
- *Idempotence.* Resuming the resumed child is no work and admits no continuation. Resuming the same parent twice makes sibling continuations (control-execution §"Every GraphInstance has explicit ExecutionContinuation ancestry"), as on 0.5.1; their keys share the scope continuation and their records stay in separate lineages (Y1).
- *Nested visits (6.2).* Recorded `LoopVisit`s are restored by visit path, so the scheduler admits an inner loop's visit 1 in each later parent visit, with its parent named, and continues an inner loop that was mid-run. Tested at both cut points: after the end of outer visit 1 (outer visit 2 and its inner loop start after the resume) and inside inner visit 1 of outer visit 2.
- *History resolution across a resumed branch (6.3).* A relaunched Activation reads exactly what its admission pinned; a later admission walks the recovered facts (§5.4) with the same walk as the live run.
- *Fail-fast.* After `recover_group_members`, a stopped occurrence's result is decided by the scheduler and recorded naming its recovered `GroupStop`. An unsettled member of an occurrence with no stop is relaunched like any Activation (plan §4.8 "Resume with no GroupStop"), with a fresh launch claim under the child.
- *Recovered input sets.* A decision's `ResolvedInputSet` is admitted in its transaction under the same owner, so recovery reads it as present (an `expect`); before, a missing set was read as having no pins.

**Entry selection.** The documented rule (`docs/authored-surface-schema.md`, Entries) now applies to 0.6 through the shared `resolve_declared_entry_selection` (the 0.5.1 `resolve_entry_selection` over a declared set) and the shared `--entry` parsing and error mapping: one declared entry is selected automatically; with two or more, selection is mandatory (`no_entry_selected`); an undeclared or invalid name is refused (`undeclared_entry`, `invalid_entry_name`), before anything is written. The selection and its source (`automatic_sole_entry` or `explicit`) are pinned in the effective configuration; the scheduler never admits an unselected entry (`ConsumerScheduler::without_entries`), so whatever requires it is never admitted, on resume too. Before this, a 0.6 run admitted every entry and recorded `automatic_sole_entry` even for several; a branch recorded that way resumes with every entry selected, as it ran.

**History association.** A 0.6 run resolves the association before Capture with the shared resolver (`history_association::resolve_unidentified`, the 0.5.1 resolver with no normalized-definition identity). `ConsumerDocumentIdentity` has none (the 0.6 canonical record is not defined), so no recorded `RitualRevision` can match: an explicit revision is refused, `--unlinked` continues unlinked, an automatic request asks the no-binding or no-matching-revision question, and a bound store is fully verified first, as on 0.5.1 (previously a 0.6 run skipped that verification). The `GraphInstance` records the answer in `ritual_revision`, which for 0.6 is therefore always absent. Linking a 0.6 run to a revision needs a 0.6 normalized-definition identity and `ritual record` for 0.6; both are outside this slice (owner question in the slice report).

**Tests changed.** `consumer/tests.rs`: `entry_selection_and_history_association_are_refused` removed — both refusals it pinned are what this slice lifts; `consumer/resume_tests.rs` covers selection, its refusals, and association. `a_crash_after_a_stop_is_recovered_with_the_fate_its_claim_named` ends by expecting the resume to succeed and record the stopped group's one result naming the recovered stop, instead of expecting the "unfinished work" refusal; everything it asserted about recovery is unchanged. `delivery_tests.rs` `an_undeliverable_value_stops_the_run_and_leaves_unfinished_work_unresumable` now expects the resume to reach the run's own refusal (`ritual.summon.b`, the NUL value) from the recorded facts, not the blanket "unfinished" refusal; the property it names still holds. New: `consumer/resume_tests.rs` (frontier, idempotence, pinned definition, unsafe and Publish holds, nested restart at two cut points, recorded pins of every kind, entry selection, association) and `history_association` `an_unidentified_document_never_matches_a_bound_revision`.

**Still refused at runtime:** expansions/Gathers, evidence delivered by environment or of a collection slot, value-selector outcome contracts, boundary or exact-reuse fail-fast members, and resuming a branch held by an `unsafe` ambiguous Waking or an unresolved Publish (by design, pending explicit reconciliation).

## 2026-11-27 — `report`, `why activation` and `resume` for 0.6 runs, and the derived frontier (PR 157 slice 2; plan item 7.1 and the §6 half of 6.6)

Before this slice a 0.6 run was explained only partly: `giwri report` read producer-routed `TerminalOccurrence`s, which a 0.6 branch never writes, so every 0.6 instance reported "unfinished; no terminal occurrences"; `why activation` printed an empty "incoming AND-join edges" list and no admission; `awaken`/`resume` counted leaves with a plan-free tally that had no `blocked`, `exhausted` or frontier, and always said `closed`. `CANONICAL_RECORD_SCHEMA` is not bumped and no record is written or changed: everything below is a projection over recorded facts (`docs/causal-history-and-convergence-semantics.md`).

**Derived frontier and leaves (plan §6), in the engine.** `ConsumerScheduler::frontier(projection, held)` (`giwri-engine/src/consumer_admission/frontier.rs`) returns every terminal leaf and every potential claimant not yet settled. It replaces `AdmissionProjection::leaves`, so there is one leaf computation.

- *Claimant evaluation is the step's own.* `try_admit` now evaluates each anchor combination through one `assess` function that returns the admission, "already recorded", or the first `AdmissionMiss` in the order the step checks (frontier facts, atoms, continuation, state, inputs). `atoms_hold`, `select_states` and `pin_inputs` report which atom, state or input failed instead of `None`. The frontier calls the same `assess` with an empty batch. So an explanation of a non-admission comes from the decision code itself and cannot disagree with it. Misses: `unselected`, `no_occurrence`, `condition_false` (naming the settled fact), `not_continuing`, `visit_budget`, `state_unavailable`, `input_unavailable`.
- *Which claimants.* Exactly the (Summon, kind, scope) triples `decide` evaluates. Each loop entry's `again` past a final visit is added too; only its budget closes it, and that is what explains "why no visit n+1". An admitted, settled claimant is not listed (its `why activation` explains it). An unsettled Activation is `active`, or `held` when the caller names it held.
- *Admissible / waiting / closed.* `admissible` when some alternative admits now, which is visible only after a crash. Otherwise the claimant is `waiting` when any alternative's miss names a producer still *live*, and `closed` when none does. Live means downstream, along the plan's dependency edges, of an unsettled Activation or an admissible claimant. That is a sound over-approximation of "could still supply the fact": a waiting claimant may later turn out impossible, but a closed one never becomes possible. At quiescence nothing is live, so everything unadmitted is closed and the run is finished exactly when the scheduler is quiescent with nothing pending. (Choice: the plan gives the definition of impossibility but not an algorithm; this one is computable from the projection and the plan alone.)
- *Held* is supplied by the CLI from the recorded attempts: `BranchRecovery::frontier().blocked()` (an `unsafe` ambiguous Waking) and unresolved Publish Activations, the same rows `resume` refuses on.
- *Leaves.* These are ported from the reference model (`explore.rs` `leaves`, `stranded_by`, `annotation`, default configuration): unclaimed settled facts that are not cancelled. An `Exhaustion` is `exhausted`. A failure is `failure`, with the unsatisfied-input annotation (each required slot input of a never-admitted consumer). A resolved fact is `blocked` when the model's `stranded_by` holds, otherwise `success`. One deliberate difference: "claimed" also counts a guard proof's classifier, because the projection's `reads` carry it and §6 counts consumption. The model counts only anchors and pinned values. They differ only for a classifier that nothing else anchors on or reads, which no tested specimen has.
- *Model readings the tests pin* (each initially expected otherwise, then corrected to the model): a join's implicit alternative needs no atom, so a failed sibling closes the join on `input_unavailable`, not `condition_false`; a co-requirement that resolved *without* its slot strands its sibling (`blocked`) while itself being a present-false `success`; a continuation-only `fold` that resolved without the next visit's state slot is a `success` leaf, because a state source is not an alternative requirement.

**Outcome report.** `OutcomeReport` gains `leaves` and `claimants` (both omitted when empty, so every 0.5.1 payload is byte-identical). Leaves are `{fact, node, scope, class, stranded_by?, unsatisfied[]}` and claimants `{summon, kind, scope, class, activation?, misses[{alternative, kind, fact?, statement}]}`. A scope is the visit path `review#2/plan#1`, empty at the root. One constructor (`assemble`) now builds both 0.5.1 and 0.6 reports. The 0.6 counts are: successes = `success` leaves; failures = every other leaf (`blocked` and `exhausted` counted within failure, plan §6); ambiguous = `held` claimants; pending = claimants not `closed`. Frontier and fractions follow the 0.5.1 rule. `awaken` and `resume` (including the no-work resume) report the same derived outcome that `report` computes from the recorded branch. `cycles` comes from the `LoopVisit` records, as on 0.5.1.

Behaviour change: a stranded resolved fact used to count as a success and is now `blocked` (a failure), so such a run is no longer `sound`. A 0.6 `awaken --json` outcome now carries `success_fraction`, `exhausted`, `blocked`, `leaves` and `claimants`.

**`report`.** For a consumer-declared instance, each leaf branch is derived under its pinned run (`PinnedRun::load`: DefinitionText, identity check, validation, effective configuration and invocation values, extracted unchanged from `resume` and now shared by both), via `recovered_projection`. It never reads the current file and never writes; resume's group-arbitration recovery is not run. The instance-level outcome is the union of branch leaves and claimants, with identical entries counted once (`OutcomeReport::of_consumer_branches`). Text output adds one line per leaf and per claimant, with each miss's statement beneath it.

**`why activation`.** For an admitted Activation, `provenance.admission` renders its `AdmissionDecision` from the records alone (plan §5.4, "recorded rather than recomputed"): decision id, kind, visit path and its `LoopVisit`s, the alternative's conditions, the anchors and the evidence (fact, fate, `waking_result`) each with what it is a fact of, and every pinned position (`value` with its resolution kind, `absent`, `given`, `visit_number`, `visit_limit`, each guard proof). For a group member, it adds the occurrence's `GroupResult`, outcome set, `GroupStop`, and the member's own claims. The AND-join line is no longer printed for an admission. `Recorded` now also reads `AdmissionDecision`, `Exhaustion`, `GroupResult` and `MemberClaim` through their typed decoders.

**`expect`s added.**
- `Driver::outcome` and the no-work resume: the frontier evaluates exactly the claims the last successful `decide` over the same projection evaluated, so it cannot fault.
- `explain::outcome` / `explain_miss`: a leaf or miss names a fact of the projection it was derived from, and a false condition was evaluated on a settled fact.
- `explain_miss` input statement: only an input read from a producer can be unpinnable (given and visit values always pin).
- `admission.rs`: a verified admission names only recorded facts and visits, and its `ResolvedInputSet` is admitted in its transaction with its positions.
- `frontier.rs`: no candidate list is empty unless a combination is missing; an unrecorded claimant never assesses as `Recorded`.

**Tests changed.**
- `giwri-engine` `consumer_admission/tests.rs`: `Run` keeps its plan and budgets, and every `facts.leaves()` assertion reads the derived frontier through `Run::leaves` with unchanged expected values.
- `a_pending_fact_is_a_pending_leaf` became `a_pending_fact_is_an_active_claimant_and_no_leaf`. Plan §6: a pending fact is an active claimant, not a leaf. The old `(0, 0, 1)` tally is the same fact counted under its new name.
- `run` is now `run_until` with an always-settling oracle, so it can stop with work pending.
- `condition_tests::review`, `resume_tests::{interrupted, resume_at, child_of}` became `pub(super)` for reuse. No assertion anywhere was weakened.
- New tests: `consumer_admission/tests/frontier.rs` (15), `consumer/explain_tests.rs` (8), and `report::tests::consumer_branches_unite_into_one_instance_outcome`.

**Not done (owner questions in the slice report).**
- Sibling 0.6 lineages: `resume` refuses a non-leaf continuation, so two siblings could not be produced through the CLI here. The union rule is unit-tested only.
- `why` for an `Exhaustion`, `GroupResult` or `GroupStop` id (plan §5.5 "why rendering" of new families): they are named and rendered inside `why activation` and `report`, but have no `why <family> <id>` question of their own. Adding one is a CLI-surface decision.
- `why graph-instance` lists 0.6 Activations without their visit paths.
- The runtime overlay document (§7.4, item 7.2) is not built. It should reuse `ConsumerScheduler::frontier`.

## 2026-11-27 — Examples and migration (PR 157 slice 3a; plan phase 8)

Every shipped example is now a 0.6.0 Ritual that `giwri validate`, `giwri graph` and `giwri awaken` accept, and the CLI integration tests that drove 0.5.1 Rituals either run on 0.6.0 or are isolated as legacy coverage. No production code, record family, schema or 0.5.1 identity changed: this slice moves authored text, tests and documents only. Per the §8 supersession (item 1.4's decision), the ability to read 0.5.1 histories is kept, and push-era Ritual compatibility stays a non-goal (§13).

**Examples.**

- `hermetic-hello`, `secret-delivery`, `least-authority`, `boundary-summons`: the schema bump is the whole migration. None uses a routed form (`after` is 0.6 sugar for a resolved-disposition condition). Their OCI runs could not be completed on the dev host, on 0.6.0 or 0.5.1 alike: the packaged sandbox helper is older than the workspace and fails root construction, and the development helper is not root-owned. That is host state, not a surface difference; validation and loading are tested.
- `bounded-review` is §2.2: `prepare`, `review` with `state.plan` (`initial = prepare.plan`, `previous = fold.plan`), parallel `summarize`/`check`, the `decide` gate, continuation-only `fold`, and `report` on `done` or `{ exhausted = "review" }`. *Choice:* `decide` claims exit codes (`done` = 0, `revise` = 10) instead of §2.2's value selector, because `awaken` refuses value-selector outcome contracts; it still writes the assessment. *Choice:* an `approve_round` argument (default 3) so the example demonstrates the exhaustion path (`max_rounds=2`) as well as the gate exit.
- `feature-loop` (new) is §2.3. *Choice:* without Expansion, `split`, the `code_reviews` expansion and the `code_review_results` Gather are replaced by two static reviewers in a group `code_reviews` with the same count outcomes (`approved = { all = "approve" }`, `changes = { fewer-than = "100%", of = "approve" }`); readers of `code_review_results.population` read the group's `disposition` or the reviewers' notes. Gates claim exit codes as above. The commands are scripted to play §2.3's scripted round (planning revised once, integration failing on attempt 1, one review asking for changes on attempt 2), with `accept_round`, `impl_rounds`, `plan_rounds` and `feature_rounds` exercising the second round, inner exhaustion handled by `escalate`, planning exhaustion handled by `implement`, and the unhandled outer exhaustion.
- READMEs now use `--unlinked` (a non-interactive `awaken` with no binding has required it since history association landed, on 0.5.1 too) and the current outcome lines. *Found:* a 0.6.0 `awaken` silently ignores `--events`, and its payload names no GraphInstance, so the walkthroughs go from the `--json` outcome's leaves to `why activation <uuid>`, which names the Waking and the GraphInstance. `DEFERRED.md`, "`--events` and a GraphInstance handle for 0.6 runs".
- `docs/authored-surface-schema.md` says the examples are 0.6.0 and that its 0.5.1 sections and worked example remain until item 2.2. The worked example itself (`giwri-grammar/src/worked_example.rs`, pinned byte for byte) stays 0.5.1: it underpins the 0.5.1-path unit tests and belongs to 2.2/6.6.
- The desktop screenshot (`scripts/desktop-screenshot.sh`) photographs a frozen 0.5.1 copy of the boundary example, because the desktop viewer renders the 0.5.1 static plan and refuses 0.6.0 (`DEFERRED.md`, IDE graph view entry).

**Tests (crates/giwri-cli/tests/ and the example tests).**

| Test | Disposition |
| --- | --- |
| `bounded_review_execution::shipped_bounded_review_completes_its_recurrence_and_terminal_route` | Migrated as `shipped_bounded_review_revises_twice_and_exits_on_its_gate`: same visit counts, success, report and `why`; the loop's three `LoopVisit`s and two `again` admissions; `report`'s inputs pinned to visit 2's `fold`; and a rival `AdmissionDecision` for `report`'s key makes `report` refuse with "a divergent claim" (the 0.6 analogue of the rival `JoinDecision`). The 0.5.1 original is kept as legacy (below). New beside it: `shipped_bounded_review_out_of_rounds_reports_through_the_exhaustion` (§2.2 exhaustion: `Exhaustion` anchored on visit 2's `decide`, `fold` not admitted, `report` anchored on the exhaustion). |
| `bounded_review_execution::recurrence_ceiling_closes_the_requested_back_edge_without_a_next_waking` | Migrated, as the unhandled-exhaustion case: `fixtures/recurrence-exhaustion.toml` is 0.6.0 (`again = { producer = "request", outcome = "again" }`); two Wakings each, two `LoopVisit`s, one `Exhaustion` whose final visit is visit 2 and whose anchor is `request#2`, an `exhausted` leaf at `iterate#2`, and the `again` claimant at `iterate#3` closed by `visit_budget`. The 0.5.1 original is kept as legacy. |
| `bounded_review_execution::actual_cli_reports_a_fractional_mixed_terminal_outcome` | Migrated (`after = ["fork"]` replaces the `otherwise` route); same assertions. The 0.5.1 version is removed: report rendering of mixed routed outcomes stays covered by `legacy_bounded_review_completes_its_recurrence_and_terminal_route` and `awaken_command::report::tests::outcome_summaries_distinguish_every_frontier_and_terminal_result`. |
| `bounded_review_execution::visit_number_predicate_routes_and_persists_its_typed_selector` | Kept as legacy (`legacy_visit_number_predicate_routes_and_persists_its_typed_selector`). 0.6 has no analogue to migrate to: a value test must read a JSON slot, so a visit number reaches control only through a gate's outcome, which `bounded-review`'s `decide` already exercises. |
| `boundary_summon_execution::the_boundary_example_runs_admission_capture_reobserve_vigil_and_publish` | Migrated (schema 0.6.0); same assertions. |
| `boundary_summon_execution::the_real_binary_runs_bounded_fanout_join_carry_and_terminal_accounting` | Migrated as `..._fanout_join_state_and_terminal_accounting`: `state.score` replaces `carry`, `after` replaces `policy.resolved`, exit-selected `repeat`/`finish` replace the value route. Same counts and report cycles. The skipped-`finish`-per-visit assertion becomes "one `finish` Activation" (no skipped Activations, §5.5); the `PolicyDisposition` route-match assertion becomes the `fold` `AdmissionDecision`'s recorded `resolved` alternative and anchor; added: visit 2's branches read `choose` through `previous_visit`. The 0.5.1 version is removed; routed policy matches stay covered by the `RouteDecisionMatch::PolicyDisposition` unit tests (`awaken_command/tests.rs`, `instance_recovery/tests.rs`). |
| `resume_failure_paths::resume_reports_a_system_temporary_directory_failure_through_the_real_cli` | Migrated: the pending root is a consumer-declared `GraphInstance` with its `InvocationValues`; the 0.6 resume reaches the same shared workspace creation and refuses without admitting a child. `why_refuses_to_enumerate_a_malformed_authoritative_registry_through_the_real_cli` needs no Ritual and is unchanged. |
| `symlink_paths`, `why_workflow_history` | Kept on 0.5.1, not yet migratable: both run `ritual track`, which refuses 0.6.0 (`schema_not_executable`) until a 0.6 normalized-definition identity exists. A comment says so. |
| `consumer_*`, `fail_fast_partial_artifact`, `reclaim_objects` | Already 0.6.0 or Ritual-free; their `giwri.toml` is 0.5.1 because the project surface still is. |
| New `feature_loop_execution` (3 tests) | The scripted round (visit counts, nesting under `prep#1`, `plan#2`'s previous-visit notes, attempt 2's previous-visit `test_shards` result); the second round (fresh inner budgets, `prep#2/plan#1` starting from `prep#2`'s brief with absent notes, `prep#2` reading the review's feedback); `escalate`, planning exhaustion and the unhandled outer exhaustion. Suite counts are asserted only where completion order cannot change them. |
| `legacy_routed_history` (new file, 3 tests) | Legacy-history coverage: the 0.5.1 bounded review (report, `why graph-instance` over route obligations, rival `JoinDecision` refused), the requested-but-exhausted back edge's `RouteDecision`/`TerminalOccurrence`, and the typed visit selector in a `RouteDecision`, over frozen copies in `tests/fixtures/legacy-0.5.1/`. |
| `giwri-grammar` `boundary_summon_example` | Migrated to `ConsumerRitualDocument`; same shape assertions. |
| `document_loading::every_shipped_example_loads_at_the_current_schema` | Now loads each example with `load_for_validation` and requires the consumer-declared surface (and six examples). |
| `graph_command::tests::an_earlier_schema_has_no_topology`, `awaken_command::tests::next_loop_carries_refuses_missing_resolution_or_output_slot`, `parallel_execution::legacy_bounded_review_runs_through_the_instrumented_library_engine` (renamed) | Repointed at `tests/fixtures/legacy-0.5.1/` (they test the 0.5.1 path or its refusal); nothing asserted changed. |

No test was given `#[ignore]`, and no assertion was weakened except where named above.

**What still depends on the 0.5.1 authored path (for 6.6).**

- *Legacy-read coverage, to convert rather than delete:* `giwri-cli/tests/legacy_routed_history.rs` and `tests/fixtures/legacy-0.5.1/`. They produce 0.5.1 histories by running the 0.5.1 path; once 6.6 removes it, the read side (`RouteDecision`/`EdgeObligation`/`JoinDecision`/`TerminalOccurrence` decoding in recovery, `report`, `why`) needs recorded histories instead — checked-in registries, or records built through the decoders' public constructors as `instance_recovery/tests.rs` already does.
- *The 0.5.1 execution path's own tests (remove with it):* `giwri-cli` `awaken_command/{tests.rs, boundary_tests.rs, tests/*.rs, resume.rs tests}`, `why_execution_command.rs` and `why_command.rs` tests, `inspect_command.rs`, `execute.rs` and `validate_command.rs` 0.5.1 cases, `graph_command::tests::an_earlier_schema_has_no_topology`; `giwri-engine` `scheduler/tests.rs`, `route_evaluator/tests.rs`, and the routed cases of `instance_recovery/tests.rs`; `giwri-ritual` `graph_structural.rs`, `typed_control/tests.rs`, `elaborated_graph.rs`, `static_plan.rs`, `document_normalization.rs`; `giwri-grammar` `ritual/tests.rs`, `tests/boundary_summon_surface.rs` and `worked_example.rs` with the worked example in `docs/authored-surface-schema.md` (item 2.2).
- *Not yet migratable (blocked on a 0.6 feature, not on 6.6):* `symlink_paths.rs` and `why_workflow_history.rs` (`ritual track`/`record` for 0.6), `ritual_command.rs`, `history_association.rs` and `giwri-lore` tests that record revisions; the desktop viewer and its screenshot fixture (the IDE view); the engine/runtime conformance fixtures (`runtime_conformance.rs`, `hermetic_*_conformance.rs`, `provider_neutrality_conformance.rs`, `secret_resolution.rs`), which parse small 0.5.1 Rituals only to obtain a `ValidatedRitual` for runtime resolution and identity; they move when those functions take the 0.6 validated Ritual.

## 2026-11-27 — The runtime overlay and `giwri check` (PR 157 slice 4; plan item 7.2)

**Landed.** `giwri graph graph_instance:<uuid>` renders the §7.4 runtime overlay of one recorded consumer-declared `GraphInstance`: a text view (the pinned definition's static view, then each branch's visits, Activations, group results, stops, claimants and leaves), or under `--json` the `giwri-protocol` `RuntimeOverlay` document (`RUNTIME_OVERLAY_SCHEMA = 1`) in the `PROTOCOL_VERSION` envelope, RFC 8785-encoded through the same single `CanonicalJson` path as the static document. `giwri check <path>` validates a 0.6.0 Ritual and lists the §7.3 reports. No record family, `CANONICAL_RECORD_SCHEMA`, 0.5.1 identity or existing payload byte changed: the overlay is a projection over verified records (`docs/causal-history-and-convergence-semantics.md`).

**One computation.** The overlay is built from the computations `report` and `why activation` already make, never alongside them:

- *Leaves and claimants* are `report`'s: one `derived` function in `awaken_command/consumer/explain.rs` loads the `PinnedRun`, the recovered projection and `ConsumerScheduler::frontier` once, and both `branch_outcome` (`report`) and `branch_overlay` read its `OutcomeReport`. The overlay re-sorts them; it does not re-classify.
- *Admissions* are `why activation`'s: `Recorded::admission_of` became `admission_in(activation, visible)`, with group results and member claims restricted to the records the branch selects (`BranchRecovery::contains`), so a member's membership is its own lineage's (Y1). `why activation` passes "everything" and is unchanged.
- *(Replaced by the slice 5 entry below: visits carry only fact-established statuses, and `ended` and `running` are gone.)* *Visit status* is read off the projection and `report`'s leaves and claimants: `exhausted` (an `Exhaustion` names the visit; `handled` is "not an `exhausted` leaf"), `continued` (the next visit of the same loop in the same parent exists), `exited` (an Activation outside the visit and its siblings is anchored on a fact inside it; `exited_by` names them), `running` (a non-closed claimant lies in the visit or its next visit), otherwise `ended`. *Choice:* `ended` is a fifth status the plan does not list, for a visit that nothing continued, exhausted or exited, such as one whose gate failed unhandled; calling it `running` would contradict a finished run.
- *Timing-dependent flags* are validation's own `timing_dependent_inputs()`, attached to each Activation of the Summon by input position.
- *Instance resolution* (`instance_branches`) is factored out of `report` and shared, so the overlay refuses exactly what `report` refuses (malformed, wrong-kind or unknown ids; revision association; links).

**Format choices (`RuntimeOverlay`, schema 1).**

- *Lineage (Y6):* one `OverlayBranch` per selected leaf continuation, tagged `leaf_continuation`, ordered by it — the same branch set `report` reports.
- *(Replaced by the slice 5 entry below: the overlay names the instance's `definition_text` digest.)* *Reference to the static document:* the plan says by definition digest, which does not exist for 0.6 (5.7). The overlay therefore **carries the pinned definition's whole `StaticTopology`** as `topology`, so a renderer never pairs an overlay with the wrong definition. When the digest exists this becomes a reference and the schema number moves (owner question).
- *Snapshot identity:* `json-value:b3:<hex>`, the `JsonValue` content identity of the sorted canonical JSON array of every record identity the branches selected. No new digest domain was added; the identity is not persisted.
- *Order:* visits by visit path (numeric ordinals), Activations by (scope, node) — unique, since a node is admitted at most once per scope — claimants by (scope, summon) — unique, since a loop entry's claimant scope ends with the visit it would open, leaves by (scope, node), cohorts and stops by (scope, group). No list is ordered by record identity, so replacing identities with placeholders leaves an overlay independent of completion order.
- *Shared shapes:* `report`'s leaf/claimant/miss and `why activation`'s admission types moved into `giwri-protocol` (`OverlayLeaf`, `OverlayClaimant`, `OverlayMiss`, `OverlayAdmission` and its parts) and are re-exported under their old names; their serialized bytes are unchanged. A change to them is a change to this schema.
- *Cohorts:* each `GroupResult` with its order-free outcomes, members and named stop; each `GroupStop` with its occurrence's scope and anchors. A member's final record is its Activation entry's `result.fate`.
- *Not included:* source locations (no span-preserving parse) and the definition digest, both 5.7.

**`giwri check`.** *Choice:* `check --json` emits the static topology document itself, byte-identical to `graph --json`; its `diagnostics` are the reports, so no second format exists. Exit codes: 0 for an accepted Ritual whatever it reports (§7.3: "reported, not refused"), 1 with the ordinary refusal envelope for a refused Ritual (identical to `validate`'s), 1 with `schema_has_no_topology` for 0.5.1, 2 for usage. The text is a verdict line ("accepted with N reports") and one line per report. An accepted Ritual always has at least one report, because some `execution_failed` is always unhandled. On the shipped examples: `feature-loop` reports `timing_dependent_input`, `unhandled_exhaustion` and `unhandled_failure`; the other five only `unhandled_failure`.

**CLI surface.** `graph`'s positional is a record id when it parses as a typed `RecordId`; `--file` always names a document, so a file named like a record is still readable. With an id, `--project` is the project root, as for `report`.

**`expect`s added.**
- `explain.rs`: a settled Activation's fate is read beside its result in `recovered_projection`; a projection lists only its facts; a visit path names its visit; a rendered visit step is `entry#ordinal` with a numeric ordinal (`path_key`, which reads `scope_text`'s output).
- `overlay.rs`: every admitted consumer-declared Activation has its `AdmissionDecision` (the projection's Activations are read from those decisions); a `GraphInstance` has at least its root branch (`reconstruct_branches_from_snapshot` refuses an instance with no rooted tree).
- `graph_command.rs`: the generic encoder's existing two `expect`s now cover any protocol envelope.

**Tests.** `awaken_command/consumer/overlay_tests.rs` (12) runs real in-process `awaken`s — settled (gate, failure, stranded join), a loop exited by its gate, an exhausted loop exited through its exhaustion, an unhandled exhaustion, a failed gate (`ended`), nested loops (parents), a stopped fail-fast group (result, stop, cancelled member, timing-dependent reader), a counted group, an interrupted run (active, then resumed: new leaf continuation and snapshot), an `unsafe`-ambiguous Waking (held), an unresolved Publish (held), an interrupted visit (`running`), a definition edited after the run (the overlay keeps the pinned one), two stopped groups in one scope (ordered by group, not record), and refusals (wrong kind, unknown, 0.5.1). `explain.rs` gains a unit test of visit-path ordering and containment (`review#9` before `review#10`). Every one checks, through one `agrees` helper: each branch's leaves and claimants equal `report`'s, each Activation's admission equals `why activation`'s, `topology` equals `graph --json` of the Ritual, every node id resolves in it, two reads are byte-identical and canonical, and the text view starts with the static view. `graph_command/tests.rs` gains `check` tests over all six examples and the five accepted fixtures (text lines equal the document's diagnostics; JSON bytes equal `graph --json`), per-example report codes, the singular verdict, refusal and 0.5.1 exit codes, and `--file` with a record-like name (and the usage error when it is named both ways); `cli.rs` gains `check_parses_its_document`. Existing tests: four `explain_tests` helpers and four Ritual constants, and two `resume_tests` constants, became `pub(super)` for reuse; no assertion changed.

*Sequencing miss:* the overlay and `check` were implemented before their tests were written, then the tests were written against the plan's §7.4 and §7.3 and run; one assertion (the snapshot's digest prefix, `b3`) was corrected to the encoding. This is recorded as the 2026-11-09 entry recorded its own.

**Not done.** Golden overlays for the §2.3 scripted round (item 1.5) — the in-process tests pin agreement and determinism, not normalized goldens; the definition digest and location side table (5.7); sibling lineages through the CLI (the multi-branch path is exercised only with one branch, as in slice 2).

## 2026-11-27 — Acknowledged reports, the overlay's definition reference, and fact-only visit statuses (PR 157 slice 5; plan item 7.2)

Three owner-directed changes to item 7.2's output, authorized 2026-11-27. No record family, `CANONICAL_RECORD_SCHEMA`, 0.5.1 identity, admission rule or execution plan changed. `RuntimeOverlay` schema 1 and `StaticTopology` schema 1 are unreleased, so both changed in place without a schema bump.

**1. `giwri check --strict` and `[ritual.acknowledge]`.** Every accepted Ritual reports at least one `unhandled_failure`, so "fail on any report" is useless; whether a report matters is Ritual-specific, so the author acknowledges the ones that do not.

- *Syntax (choice):* `[ritual.acknowledge.<node>]`, keyed by report code, e.g. `greet = { unhandled_failure = ["contract_failed", "execution_failed"] }`, `prep = { unhandled_exhaustion = true }`, `escalate = { timing_dependent_input = ["unit_tests.report"] }`. The node is the report's subject (a producer name; a loop's entry for its exhaustion). Within it the qualifier is what the report names: a disposition (`unhandled_failure`), an outcome label (`unhandled_outcome`), a member result as rendered (`cohort_uncounted_result`, `approve+changes`), or the reference a timing-dependent input reads (`timing_dependent_input`); the five kinds a node has at most one of take `true`. The codes are the report codes, now defined once as `giwri_grammar::ReportKind` (re-exported as `giwri_ritual::TopologyReport`; the CLI's `topology_report_code` delegates to its `keyword`).
- *Placement (choice):* a Ritual-level table beside the constructs, not a key inside a Summon. The acknowledgement is the author's statement about the whole graph's coverage; putting "my failure is terminal" on the producer would be a producer-side statement about its consumers, which the pull model removed. One parser, uniform across Summons, groups, Gathers and sites.
- *Timing subject (choice):* the read reference, not the input position. The brief said "input position as the report does"; the report names the reference (its message and edge), not a position, and positions are authored order, which `authored_order_changes_no_byte_of_the_document` holds the static document independent of. Two inputs of one Summon may read one reference with different deliveries (`DuplicateInput` refuses only same source *and* delivery); that is one dependence, and one name acknowledges both reports.
- *Stale acknowledgements (choice): validation refusal,* `stale_acknowledgement`, located at `ritual.acknowledge.<node>.<code>` and naming what is missing. A report of its own would persist silently in non-strict `check` and in every command that is not `check`; a refusal cannot outlive its report anywhere, and an acknowledgement naming nothing is a dangling reference, which validation already refuses elsewhere. Malformed entries are grammar errors (`invalid_acknowledgement`: empty node table, `false`, a repeated name; unknown codes are unknown keys).
- *Semantics:* acknowledgements are applied after `describe`, only to the topology's diagnostics (new `subject`, `qualifier`, `acknowledged` fields; the protocol document gains `acknowledged`, serialized only when true, so unacknowledged documents and the hand-checked goldens are byte-identical). Admission, the execution plan, exact-reuse keys and records are unchanged; the only identity that changes is the one any text change makes, the `DefinitionText` digest (and so a new run's `GraphInstance`).
- *Exit codes:* `check` 0 for an accepted Ritual; `check --strict` 0 when every report is acknowledged and **3** otherwise, with the same stdout (the document under `--json`; the text adds `strict: N report(s) not acknowledged`); 1 for a refusal (stale acknowledgements included); 2 for usage. Text marks each acknowledged report `(acknowledged)` in `check` and in `graph`'s text view, and the verdict adds `, M acknowledged`.
- *Examples:* all six acknowledge their reports and pass `check --strict`. Every one was intended: unrepaired Summon failures, `boundary-summons`' unhandled `publish_ambiguous` (left for reconciliation; automatic re-Publish is refused), `feature-loop`'s unhandled outer exhaustion (§2.3, by design) and its six timing-dependent optional test-report reads. No unintended gap was found.

**2. The overlay names its definition.** Every 0.6 `GraphInstance` records `definition_text`, the CAS digest of the exact text it ran. `RuntimeOverlay` drops `topology` and carries `definition_text` and `ritual_revision` (the linked `RitualRevision`; absent while every 0.6 run is unlinked, defined so a linked run fills it). *Choice:* `giwri graph definition-text:b3:<hex>` renders the static document of a stored definition text with `--project` as the project root, through `pinned_definition`, the load-and-validate half factored out of `PinnedRun::load` (one path; the CAS verifies the bytes, so `PinnedRun`'s redundant definition-digest comparison was dropped and its fault-overlay and metadata comparison kept). `--file` still always names a document. A digest the store lacks is refused with the pinned-run refusal (`graph_instance_admission`). The overlay's text view still begins with the static view, of the pinned definition.

**3. Visit status: facts only.** The model is pull-based: a visit does not know whether anything uses its outputs, so `ended` and visit-level `running` were interpretations, not facts. `OverlayVisit.status` became `statuses`, the monotone subset, in order, of `continued` (the next visit in the same parent is recorded), `exhausted` (an `Exhaustion` names it) and `exited` (with `exited_by`); a visit may now be both `exhausted` and `exited` (a loop exited through its exhaustion), which the old precedence hid. `exhaustion` is the `Exhaustion` record; its `handled` flag ("not an `exhausted` leaf") is removed for the same reason — it was true while an exit claimant was still waiting, and is the leaves' to say. Each `OverlayBranch` carries `quiescent`: no claimant active, admissible or waiting, read off the same derived claimants (a held claimant does not prevent it; it awaits reconciliation, not the scheduler).

**Same interpretation elsewhere (audit).**
- *Fixed:* `report`, `awaken` and `resume` summaries said "N pending path(s)" for a consumer-declared branch, whose count is its non-closed claimants; they now say "live claimant(s)" (producer-routed wording unchanged).
- *Fixed:* `OverlayExhaustion.handled`, above.
- *Not changed, owner question:* §6 leaves are computed from the facts at hand, so in an unfinished branch a settled fact nothing has claimed *yet* is already listed as a `success` (or `failure`) leaf, though a waiting claimant may still claim it. `report` labels the fraction provisional on an open frontier, and the overlay now shows `quiescent: false`, but the leaf list itself is not withheld or marked. Withholding leaves until quiescence would change `report` and `awaken` output for interrupted runs.
- *Checked, unchanged:* `why activation` renders only the Activation's own recorded admission, inputs and attempts (its "terminal" is the Activation's own attempt state); claimant classes are consumer-side; the static document's roles are static analysis of the whole definition.

**Tests.** Written first, except the grammar and ritual acknowledgement tests, which were run only after their implementation (a sequencing slip, recorded as the 2026-11-09 and slice-4 entries record theirs). Grammar (`report_acknowledgement/tests.rs`): every form, keyword round trip, each malformation located. Ritual (`consumer_topology/tests.rs`): every report kind occurs in five Rituals and acknowledging each by its own subject acknowledges all with an unchanged plan and unchanged reports; subjects as authored; stale refusals for a missing name, a missing whole report, a missing timing read, an unknown node, and an acknowledgement a new handler made stale. CLI (`graph_command/tests.rs`): strict exit codes and text (singular, plural, partly acknowledged), JSON identical to `graph --json`, the marked text view, every example passes `--strict`, stale and malformed refusals across `check`, `check --strict`, `validate` and `graph`; `cli.rs` parses `--strict`. Overlay (`overlay_tests.rs`): `agrees` now checks `definition_text` against the `GraphInstance` record, absent `ritual_revision`, no `topology`, `graph <digest>` (JSON and text) equal to `graph --json` of the run text, fact-only statuses on every visit, and `quiescent` against the claimant classes; the pinned-definition test edits the file and still renders the run's definition by digest, refuses an unknown digest, and reads `--file` named like a digest. *Changed tests:* `check_lists_the_reports_of_every_accepted_ritual` expects the acknowledgement marks (the examples now acknowledge); visit expectations in `a_loop_overlays_its_visit_tree` and `nested_visits_name_their_parent` gain `exited` on exhausted visits that an exit claimed; `an_unhandled_exhaustion_and_a_failed_gate_end_their_visits` became `…_leave_their_visits_as_facts` (`ended` → no status); `an_unfinished_visit_is_running` became `an_unfinished_visit_has_no_status_and_its_branch_is_not_quiescent`; `the_overlay_reads_the_pinned_definition` became `the_overlay_names_the_pinned_definition`; `explain.rs`'s unit test lost its `within` assertions with the function, which only `running` used.


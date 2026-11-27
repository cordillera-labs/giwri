//! The Ritual root document grammar: its top-level tables, and every
//! `[ritual]` construct key, grouped by the construct that admits it.

/// The document's own top level: the three independently normalized domains,
/// plus the shared surface-version key.
pub mod document {
    use crate::vocabulary::documents::SCHEMA_KEY;

    /// `[ritual]` — the functional domain.
    pub const RITUAL: &str = "ritual";
    /// `[fault_overlay]` — the execution-overlay domain.
    pub const FAULT_OVERLAY: &str = "fault_overlay";
    /// `[metadata]` — the descriptive domain, deliberately unconstrained.
    pub const METADATA: &str = "metadata";

    /// Every key a Ritual root document admits at its top level.
    pub const KEYS: &[&str] = &[SCHEMA_KEY, RITUAL, FAULT_OVERLAY, METADATA];
}

/// The `[ritual]` table itself.
pub mod ritual {
    /// `[ritual].name`.
    pub const NAME: &str = "name";
    /// `[ritual].entries` — the declared roots.
    pub const ENTRIES: &str = "entries";
    /// `[ritual].default-runtime`.
    pub const DEFAULT_RUNTIME: &str = "default-runtime";
    /// `[ritual].diagnostic_capture` — the Ritual-wide setting.
    pub const DIAGNOSTIC_CAPTURE: &str = "diagnostic_capture";
    /// `[ritual.argument.<name>]` invocation-value declarations.
    pub const ARGUMENT: &str = "argument";
    /// `[ritual.runtime.<name>]` — the Runtime namespace.
    pub const RUNTIME: &str = "runtime";
    /// `[ritual.summon.<name>]` — the Summon construct namespace.
    pub const SUMMON: &str = "summon";
    /// `[ritual.expansion.<name>]` — the expansion-site namespace.
    pub const EXPANSION: &str = "expansion";
    /// `[ritual.gather.<name>]` — the gather namespace.
    pub const GATHER: &str = "gather";

    /// Every key `[ritual]` admits.
    pub const KEYS: &[&str] = &[
        NAME,
        ENTRIES,
        DEFAULT_RUNTIME,
        DIAGNOSTIC_CAPTURE,
        ARGUMENT,
        RUNTIME,
        SUMMON,
        EXPANSION,
        GATHER,
    ];
}

/// One `[ritual.runtime.<name>]` definition.
pub mod runtime {
    /// The authority the Runtime grants.
    pub const CAPABILITIES: &str = "capabilities";
    /// The Runtime's environment variables. The table is open: its keys are
    /// authored variable names, not grammar.
    pub const ENV: &str = "env";
    /// The credentials the Runtime requires.
    pub const SECRETS: &str = "secrets";
    /// The provider-tagged realization of the Runtime.
    pub const SOURCE: &str = "source";

    /// Every key one Runtime definition admits.
    pub const KEYS: &[&str] = &[CAPABILITIES, ENV, SECRETS, SOURCE];
}

/// One entry of a Runtime's `secrets` list.
pub mod secret {
    /// The credential's reference name.
    pub const REFERENCE: &str = "ref";
    /// Environment-variable delivery.
    pub const ENV: &str = "env";
    /// Secret-file delivery.
    pub const FILE: &str = "file";

    /// Every key one secret requirement admits.
    pub const KEYS: &[&str] = &[REFERENCE, ENV, FILE];
}

/// A Runtime's `source` tagged table: exactly one provider tag.
pub mod runtime_source {
    /// An OCI reference.
    pub const OCI: &str = "oci";
    /// A Nix installable.
    pub const NIX: &str = "nix";

    /// Every key a Runtime source admits.
    pub const KEYS: &[&str] = &[OCI, NIX];
}

/// One `[ritual.summon.<name>]` construct.
pub mod summon {
    /// The payload argv. Exclusive with [`CAPTURE`] and [`PUBLISH`].
    pub const COMMAND: &str = "command";
    /// A Capture boundary Summon body.
    pub const CAPTURE: &str = "capture";
    /// A Publish boundary Summon body.
    pub const PUBLISH: &str = "publish";
    /// The exact-reuse policy.
    pub const REUSE: &str = "reuse";
    /// The ambiguous-Waking retry policy.
    pub const AMBIGUOUS_RETRY: &str = "ambiguous_retry";
    /// The named Runtime this Summon selects.
    pub const RUNTIME: &str = "runtime";
    /// The bounded-work timeout.
    pub const TIMEOUT: &str = "timeout";
    /// The standard-input declaration.
    pub const STDIN: &str = "stdin";
    /// The per-Summon diagnostic-capture setting: the same reserved word the
    /// Ritual-wide setting uses, admitted here as the per-Summon override.
    pub const DIAGNOSTIC_CAPTURE: &str = super::ritual::DIAGNOSTIC_CAPTURE;
    /// Claimed and refused: authority lives on the Runtime, never here.
    pub const CAPABILITIES: &str = "capabilities";
    /// The consumer-side input list.
    pub const INPUT: &str = "input";
    /// The consumer-side binding list.
    pub const BINDING: &str = "binding";
    /// The declared output slots. The table is open: its keys are authored
    /// slot names, not grammar.
    pub const SLOTS: &str = "slots";
    /// The producer-side output policy. Its keys are the closed disposition
    /// vocabulary, which lives on `Disposition` rather than here.
    pub const POLICY: &str = "policy";
    /// The declared ordering predecessors.
    pub const AFTER: &str = "after";
    /// A bounded-cycle visit budget source.
    pub const MAX_VISITS: &str = "max_visits";
    /// The bounded-cycle carried value declarations.
    pub const CARRY: &str = "carry";
    /// Unordered output/disposition routing rules.
    pub const ROUTE: &str = "route";

    /// Every key one Summon admits, including the ones it claims in order to
    /// refuse them with something better than "unknown key".
    pub const KEYS: &[&str] = &[
        COMMAND,
        CAPTURE,
        PUBLISH,
        REUSE,
        AMBIGUOUS_RETRY,
        RUNTIME,
        TIMEOUT,
        STDIN,
        DIAGNOSTIC_CAPTURE,
        CAPABILITIES,
        INPUT,
        BINDING,
        SLOTS,
        POLICY,
        AFTER,
        MAX_VISITS,
        CARRY,
        ROUTE,
    ];
}

/// One entry of a Summon's `binding` list.
pub mod binding {
    /// Which durable value class the binding names.
    pub const KIND: &str = "kind";
    /// Where the value appears in the payload's view.
    pub const PATH: &str = "path";

    /// Every key one binding entry admits.
    pub const KEYS: &[&str] = &[KIND, PATH];
}

/// One entry of a Summon's `input` list.
pub mod input {
    /// The producer slot whose recorded resolution supplies the value.
    pub const FROM: &str = "from";
    /// The retained candidate evidence of a triggering Waking.
    pub const EVIDENCE_FROM: &str = "evidence-from";
    /// Where the value appears in the consumer's view.
    pub const TARGET: &str = "target";
    /// Process-environment delivery target for a constrained scalar value.
    pub const ENV: &str = "env";
    /// How the view exposes it.
    pub const ACCESS: &str = "access";

    /// Optional delivery in the consumer-admission surface.
    pub const OPTIONAL: &str = "optional";
    /// A planned 0.6 current-occurrence guard; the 0.5.1 input key set stays unchanged.
    pub const WHEN: &str = super::route_rule::WHEN;

    /// The input keys admitted by the currently active 0.5.1 surface.
    pub const KEYS: &[&str] = &[FROM, EVIDENCE_FROM, TARGET, ENV, ACCESS];
}

/// A Summon's `stdin` declaration.
pub mod stdin {
    /// The producer slot piped to standard input.
    pub const FROM: &str = "from";
    /// Claimed and refused: retained failure evidence has no stdin form.
    pub const EVIDENCE_FROM: &str = "evidence-from";

    /// Every key a `stdin` declaration admits, including the one it claims in
    /// order to refuse it with something better than "unknown key".
    pub const KEYS: &[&str] = &[FROM, EVIDENCE_FROM];
}

/// One named slot of a Summon.
pub mod summon_slot {
    /// The filesystem path adapter. Exclusive with [`STREAM`].
    pub const PATH: &str = "path";
    /// The standard-stream adapter.
    pub const STREAM: &str = "stream";
    /// The stream adapter's byte ceiling.
    pub const LIMIT: &str = "limit";
    /// The slot's value class.
    pub const KIND: &str = "kind";
    /// A semantic JSON slot's pinned shape constraint.
    pub const SHAPE: &str = "shape";

    /// Every key one Summon slot admits.
    pub const KEYS: &[&str] = &[PATH, STREAM, LIMIT, KIND, SHAPE];
}

/// One named slot of a gather. Its value is engine-produced, so it has no
/// filesystem adapter — `path` is claimed here only to refuse it.
pub mod gather_slot {
    /// Claimed and refused: a gather slot has no filesystem adapter.
    pub const PATH: &str = super::summon_slot::PATH;
    /// The slot's value class.
    pub const KIND: &str = "kind";

    /// Every key one gather slot admits, including the one it claims in order
    /// to refuse it with something better than "unknown key".
    pub const KEYS: &[&str] = &[PATH, KIND];
}

/// A Capture Summon's body.
pub mod capture_summon {
    /// The mutable scope observed.
    pub const SOURCE: &str = "source";
    /// Refinement: what participates within the source.
    pub const INCLUDE: &str = "include";
    /// Refinement: what is withheld from it.
    pub const EXCLUDE: &str = "exclude";

    /// Every key a Capture Summon admits.
    pub const KEYS: &[&str] = &[SOURCE, INCLUDE, EXCLUDE];
}

/// A Publish Summon's body.
pub mod publish_summon {
    /// The immutable slot published.
    pub const FROM: &str = "from";
    /// The project-relative destination.
    pub const DESTINATION: &str = "destination";

    /// Every key a Publish Summon admits.
    pub const KEYS: &[&str] = &[FROM, DESTINATION];
}

/// One `[ritual.expansion.<name>]` site.
pub mod expansion {
    /// The template producer multiplied over the collection.
    pub const TEMPLATE: &str = "template";
    /// The collection slot whose members drive the expansion.
    pub const COLLECTION: &str = "collection";
    /// The member key.
    pub const KEY: &str = "key";
    /// The per-item binding.
    pub const ITEM: &str = "item";

    /// Every key one expansion site admits.
    pub const KEYS: &[&str] = &[TEMPLATE, COLLECTION, KEY, ITEM];
}

/// An expansion site's `item` binding.
pub mod item_binding {
    /// Where the item appears in the template's view.
    pub const TARGET: &str = "target";
    /// How the view exposes it.
    pub const ACCESS: &str = "access";

    /// Every key an item binding admits.
    pub const KEYS: &[&str] = &[TARGET, ACCESS];
}

/// One `[ritual.gather.<name>]` construct.
pub mod gather {
    /// The expansion site whose membership is gathered.
    pub const EXPANSION: &str = "expansion";
    /// The template slot each member contributes.
    pub const MEMBER_SLOT: &str = "member-slot";
    /// The engine-produced population slots. The table is open: its keys are
    /// authored slot names, not grammar.
    pub const SLOTS: &str = "slots";

    /// Every key one gather admits.
    pub const KEYS: &[&str] = &[EXPANSION, MEMBER_SLOT, SLOTS];
}

/// A named non-secret invocation argument.
pub mod argument {
    pub const KIND: &str = "kind";
    pub const SHAPE: &str = "shape";
    pub const DEFAULT: &str = "default";
    pub const KEYS: &[&str] = &[KIND, SHAPE, DEFAULT];
}

/// The pinned, closed semantic JSON-shape grammar.
pub mod json_shape {
    pub const TYPE: &str = "type";
    pub const MIN: &str = "min";
    pub const MAX: &str = "max";
    pub const MAX_BYTES: &str = "max_bytes";
    pub const VALUES: &str = "values";
    pub const FIELDS: &str = "fields";
    pub const KEYS: &[&str] = &[TYPE, MIN, MAX, MAX_BYTES, VALUES, FIELDS];
}

/// A bounded recurrence's invocation-sourced visit budget.
pub mod max_visits {
    pub const FROM: &str = super::input::FROM;
    pub const KEYS: &[&str] = &[FROM];
}

/// The immutable value handed from one visit to its successor.
pub mod carry {
    pub const KIND: &str = super::summon_slot::KIND;
    pub const SHAPE: &str = super::summon_slot::SHAPE;
    pub const FIRST: &str = "first";
    pub const NEXT: &str = "next";
    pub const KEYS: &[&str] = &[KIND, SHAPE, FIRST, NEXT];
}

/// A physical Waking-attempt predicate. Its numeric `exit_code` is distinct
/// from the symbolic detail.code in the terminal-detail registry.
pub mod route_attempt {
    pub const KIND: &str = "kind";
    pub const EXIT_CODE: &str = "exit_code";
    pub const SIGNAL: &str = "signal";
    pub const CATEGORY: &str = "category";
    pub const REASON: &str = "reason";
    pub const STAGE: &str = "stage";
    pub const STEP: &str = "step";
    pub const KEYS: &[&str] = &[KIND, EXIT_CODE, SIGNAL, CATEGORY, REASON, STAGE, STEP];
}

/// A registered terminal-detail code, optionally narrowed by typed evidence.
pub mod route_detail {
    pub const CODE: &str = "code";
    pub const EXIT_CODE: &str = super::route_attempt::EXIT_CODE;
    pub const SIGNAL: &str = super::route_attempt::SIGNAL;
    pub const SLOT: &str = "slot";
    pub const KEYS: &[&str] = &[CODE, EXIT_CODE, SIGNAL, SLOT];
}

/// One unordered routing rule.
pub mod route_rule {
    pub const WHEN: &str = "when";
    pub const TO: &str = "to";
    pub const KEYS: &[&str] = &[WHEN, TO];
}

/// One routing condition: an own-output predicate, or a classified fact.
/// The named source is a reference, not a comparison literal.
pub mod route_when {
    pub const OUTPUT: &str = "output";
    pub const DISPOSITION: &str = "disposition";
    pub const SOURCE: &str = "source";
    pub const DETAIL: &str = "detail";
    pub const ATTEMPT: &str = "attempt";
    pub const OTHERWISE: &str = "otherwise";
    pub const KEYS: &[&str] = &[OUTPUT, DISPOSITION, SOURCE, DETAIL, ATTEMPT];
}

/// Scalar comparison operators used inside a route condition.
pub mod route_comparison {
    pub const EQ: &str = "eq";
    pub const IN: &str = "in";
    pub const LT: &str = "lt";
    pub const LE: &str = "le";
    pub const GT: &str = "gt";
    pub const GE: &str = "ge";
    pub const KEYS: &[&str] = &[EQ, IN, LT, LE, GT, GE];
}

// Planned 0.6 consumer-admission authored keys. Record member names remain
// independently versioned; defining grammar keys here does not freeze 0.6.

/// One settled-fact predicate used by consumer admission.
pub mod admission_predicate {
    pub const ALL: &str = "all";
    pub const ANY: &str = "any";
    pub const PRODUCER: &str = "producer";
    pub const OUTCOME: &str = "outcome";
    pub const DISPOSITION: &str = super::route_when::DISPOSITION;
    pub const DETAIL: &str = super::route_when::DETAIL;
    pub const ATTEMPT: &str = super::route_when::ATTEMPT;
    pub const VALUE: &str = "value";
    pub const EXHAUSTED: &str = "exhausted";
    pub const KEYS: &[&str] = &[
        ALL,
        ANY,
        PRODUCER,
        OUTCOME,
        DISPOSITION,
        DETAIL,
        ATTEMPT,
        VALUE,
        EXHAUSTED,
    ];
}

/// One authored cohort count-outcome form.
pub mod cohort_outcome {
    pub const AT_LEAST: &str = "at-least";
    pub const FEWER_THAN: &str = "fewer-than";
    pub const ALL: &str = super::admission_predicate::ALL;
    pub const ANY: &str = super::admission_predicate::ANY;
    pub const OF: &str = "of";
    pub const VACUOUS: &str = "vacuous";
    /// The pre-2026-11-26 spelling of `VACUOUS`, refused with a hint.
    pub const RETIRED_EMPTY: &str = "empty";
    pub const STOPPED: &str = "stopped";
    /// A criterion's typed disposition atom, `{ disposition = … }`.
    pub const DISPOSITION: &str = super::route_when::DISPOSITION;
    pub const KEYS: &[&str] = &[AT_LEAST, FEWER_THAN, ALL, ANY, OF];
}

/// The consumer control fields on a 0.6 Summon.
pub mod consumer_control {
    pub const INPUT: &str = super::summon::INPUT;
    pub const STDIN: &str = super::summon::STDIN;
    pub const WHEN: &str = super::route_rule::WHEN;
    pub const AFTER: &str = super::summon::AFTER;
    pub const AGAIN: &str = "again";
    pub const MAX_VISITS: &str = super::summon::MAX_VISITS;
    pub const STATE: &str = "state";
    pub const OUTCOMES: &str = "outcomes";
    pub const KEYS: &[&str] = &[
        INPUT, STDIN, WHEN, AFTER, AGAIN, MAX_VISITS, STATE, OUTCOMES,
    ];
}

/// One authored concurrency-group declaration.
pub mod consumer_group {
    pub const MEMBERS: &str = "members";
    pub const FAIL_FAST: &str = "fail-fast";
    pub const OUTCOMES: &str = super::consumer_control::OUTCOMES;
    pub const KEYS: &[&str] = &[MEMBERS, FAIL_FAST, OUTCOMES];
}

/// One concurrency group's fail-fast settings.
pub mod fail_fast {
    pub const STOP_ON: &str = "stop-on";
    pub const TOLERATE: &str = "tolerate";
    pub const KEYS: &[&str] = &[STOP_ON, TOLERATE];
}

/// One 0.6 Summon outcome selector and its required slots.
pub mod gate_outcome {
    pub const EXIT: &str = "exit";
    pub const VALUE: &str = super::admission_predicate::VALUE;
    pub const SLOTS: &str = super::summon::SLOTS;
    pub const KEYS: &[&str] = &[EXIT, VALUE, SLOTS];
}

/// `[ritual.acknowledge.<node>]`: the §7.3 reports of one node the author
/// accepts, keyed by the report's stable code.
pub mod acknowledge {
    /// `[ritual].acknowledge`, the 0.6 acknowledgement table.
    pub const TABLE: &str = "acknowledge";
    pub const COHORT_COVERAGE_GAP: &str = "cohort_coverage_gap";
    pub const COHORT_COVERAGE_UNEXAMINED: &str = "cohort_coverage_unexamined";
    pub const COHORT_UNCOUNTED_RESULT: &str = "cohort_uncounted_result";
    pub const CONTINUATION_ONLY_ON_FINAL_VISIT: &str = "continuation_only_on_final_visit";
    pub const SIDE_BRANCH_PER_VISIT: &str = "side_branch_per_visit";
    pub const TIMING_DEPENDENT_INPUT: &str = "timing_dependent_input";
    pub const UNHANDLED_EXHAUSTION: &str = "unhandled_exhaustion";
    pub const UNHANDLED_FAILURE: &str = "unhandled_failure";
    pub const UNHANDLED_OUTCOME: &str = "unhandled_outcome";
    pub const KEYS: &[&str] = &[
        COHORT_COVERAGE_GAP,
        COHORT_COVERAGE_UNEXAMINED,
        COHORT_UNCOUNTED_RESULT,
        CONTINUATION_ONLY_ON_FINAL_VISIT,
        SIDE_BRANCH_PER_VISIT,
        TIMING_DEPENDENT_INPUT,
        UNHANDLED_EXHAUSTION,
        UNHANDLED_FAILURE,
        UNHANDLED_OUTCOME,
    ];
}

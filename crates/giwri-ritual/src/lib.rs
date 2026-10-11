//! What a parsed Ritual means, and the identity of the documents that define it.
//!
//! The authored surface is not the semantics: `giwri-grammar` settles one
//! authored key at a time, and cross-construct meaning is this crate's.
//! [`ValidatedRitual::validate`] resolves every reference, derives the edge set,
//! enforces the declared-root and reachability rules, rejects chant circles, and
//! composes each Summon's declared path scopes; [`StaticPlan`] is what that graph
//! says can be done before anything runs.
//!
//! Meaning is also what a Ritual is recorded as. The normalized document record
//! digests the authored document verbatim, because that record *is* the
//! document's identity; the elaborated graph record digests what the parse
//! derived. Both are written through `giwri_domain`'s canonical encoder, and
//! both read their member names from `record_members` rather than from the
//! authored vocabulary, so an authored-key rename can never silently alter
//! recorded bytes.

mod declaration_normalization;
mod document_identity;
mod document_normalization;
mod elaborated_graph;
mod graph;
mod graph_error;
mod record_members;
mod recurrence;
mod route_normalization;
mod runtime_identity;
mod static_plan;

pub use declaration_normalization::{
    normalized_argument_definition_record, normalized_argument_definitions_record,
    normalized_carry_declaration_record, normalized_carry_declarations_record,
    normalized_max_visits_record, normalized_typed_input_record, normalized_typed_inputs_record,
    normalized_typed_stdin_record,
};
pub use document_identity::{DocumentIdentity, IdentityError};
pub use document_normalization::{
    NormalizationError, NormalizationErrorKind, normalized_fault_overlay_record,
    normalized_ritual_record, normalized_run_metadata_record,
};
pub use elaborated_graph::{elaborated_graph_digest, elaborated_graph_record};
pub use graph::{
    DerivedEdge, EdgeBinding, EffectivePolicy, ProducerKind, RelationKind, StructuralRelation,
    ValidatedRitual, ValueSource,
};
pub use graph_error::{GraphError, GraphErrorKind};
pub use recurrence::{InferredCycle, RecurrenceError, infer_bounded_cycle};
pub use route_normalization::{
    RouteRuleIdentity, normalized_route_rule_identity, normalized_route_rules_record,
};
pub use runtime_identity::{EffectiveRuntime, effective_runtime, runtime_definition_identity};
pub use static_plan::StaticPlan;

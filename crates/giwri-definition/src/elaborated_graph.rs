//! The canonical record of the ELABORATED graph, and its content identity.
//!
//! [`document_normalization`](crate::document_normalization) settles the
//! NORMALIZED identity of the authored `[ritual]` domain: minimal, syntactic,
//! no defaults filled. This module settles the second, distinct identity the
//! settled two-layer split requires (see
//! `docs/workflow-definition-lineage.md`, "Authored definition and elaborated
//! graph are not necessarily the same identity"): the fully resolved static
//! graph one graph instance actually pins and traverses.
//!
//! Elaboration differs from normalization in exactly one respect: every
//! settled default is filled in and made explicit.
//!
//! - an omitted `reuse` becomes the explicit [`ReusePolicy::Never`] default;
//! - an omitted `policy` becomes the explicit *effective* policy — every
//!   disposition class present, routed to the derived successors on
//!   `resolved` and to nothing otherwise, exactly as
//!   [`crate::graph::effective_policy`] resolves it;
//! - an omitted `runtime` becomes the explicit empty runtime record.
//!
//! V1 has no parameterized expansion (no expansion multiplies before an
//! instance pins a concrete collection value), so elaboration is otherwise the
//! identity function on the validated graph: every Summon, expansion site,
//! and gather that was declared is still declared, one-for-one. A future
//! parameterized-expansion feature would make this module do real expansion
//! work; today it only fills defaults.
//!
//! # What the record carries, and what it deliberately does not
//!
//! - **Summons** carry their command, resolved `reuse`, resolved `runtime`,
//!   declared inputs and bindings, declared slots, and resolved `policy`.
//!   `after` is *not* recorded here: an `after` declaration exists only to
//!   produce a derived ordering edge, and that edge is already carried by the
//!   record's edge list, so repeating it would be redundant rather than
//!   additional semantic content.
//! - **Expansion sites and gathers** carry exactly their normalized record
//!   ([`expansion_record`], [`gather_record`]): neither has a settled default
//!   to resolve.
//! - **The derived edge list** carries `producer`, `consumer`, and the
//!   binding list authored between them. Per
//!   `docs/persistence-schema-freeze-requirements.md` §16, "no separate
//!   order-only edge class exists; edge class must not appear as a durable
//!   discriminator" — so, unlike [`crate::graph::DerivedEdge`]'s in-memory
//!   `kind` field, the record has no `kind` member. An order-only edge is
//!   simply an edge whose binding list is empty; the settled invariant that
//!   both kinds participate identically in the hashed structure falls out of
//!   there being nothing to discriminate.
//! - **Structural relations** carry `producer`, `consumer`, and `kind`
//!   (`collection` / `template` / `gathered`). This `kind` is not the edge
//!   activation discriminator §16 forbids: it names *which* expansion-wiring
//!   relation this is, not whether a value was bound, and expansion wiring
//!   has no other way to state that fact.
//! - **`EffectivePolicy::is_explicit`** is deliberately not recorded. Two
//!   Rituals that resolve to the same effective policy — one by omission, one
//!   by authoring the default explicitly — elaborate to the same graph; only
//!   the *normalized* record distinguishes how the author got there.
//!
//! # Ordering
//!
//! Object members follow RFC 8785 as everywhere else. `entries`, each
//! Summon's `input` and `binding`, and each edge's `binding` list are
//! canonical sets: ordered by canonical bytes and deduplicated, via the same
//! [`canonical_set`] rule normalization uses, so that authored order never
//! reaches this identity. The `summon`, `expansion`, and `gather` tables are
//! keyed objects, RFC-8785-ordered by construction. The `edge` and `relation`
//! arrays keep the producer-then-consumer lexicographic order
//! [`crate::graph::ValidatedRitual`] already derives them in — that order is
//! already canonical (it does not depend on authored declaration order), so
//! re-sorting here would only duplicate work already done.

use crate::canonical_json::CanonicalJson;
use crate::document_normalization::{
    access_keyword, binding_record, canonical_set, expansion_record, gather_record, input_record,
    member, names, push_keyed_constructs, push_unless_empty, reuse_keyword, runtime_record,
    schema_marker,
};
use crate::graph::{
    DerivedEdge, EdgeBinding, EffectivePolicy, RelationKind, StructuralRelation, ValidatedRitual,
    ValueSource,
};
use crate::ritual::{Disposition, Runtime, Summon};
use giwri_core::{ContentDigest, DigestDomain};

/// The canonical record of the elaborated graph `graph` describes, digested
/// under [`DigestDomain::ElaboratedGraph`] by [`elaborated_graph_digest`].
#[must_use]
pub fn elaborated_graph_record(graph: &ValidatedRitual) -> CanonicalJson {
    let ritual = graph.ritual();
    let entries: Vec<_> = graph.entries().iter().cloned().collect();

    let mut members = vec![
        schema_marker(),
        member("name", CanonicalJson::string(ritual.name.as_str())),
        member(
            "entries",
            CanonicalJson::array(canonical_set(names(&entries))),
        ),
    ];

    let summons = ritual
        .summons
        .iter()
        .map(|(name, summon)| {
            let policy = &graph.policies()[name];
            member(name.as_str(), elaborated_summon_record(summon, policy))
        })
        .collect();
    members.push(member(
        "summon",
        CanonicalJson::object_of_distinct_members(summons),
    ));

    push_keyed_constructs(
        &mut members,
        "expansion",
        &ritual.expansions,
        expansion_record,
    );
    push_keyed_constructs(&mut members, "gather", &ritual.gathers, gather_record);

    let edges = graph.edges().iter().map(elaborated_edge_record).collect();
    push_unless_empty(&mut members, "edge", edges);

    let relations = graph
        .relations()
        .iter()
        .map(elaborated_relation_record)
        .collect();
    push_unless_empty(&mut members, "relation", relations);

    CanonicalJson::object_of_distinct_members(members)
}

/// The content identity of the elaborated graph `graph` describes.
#[must_use]
pub fn elaborated_graph_digest(graph: &ValidatedRitual) -> ContentDigest {
    ContentDigest::compute(
        DigestDomain::ElaboratedGraph,
        &elaborated_graph_record(graph).to_canonical_bytes(),
    )
}

fn elaborated_summon_record(summon: &Summon, policy: &EffectivePolicy) -> CanonicalJson {
    let mut members = vec![member(
        "command",
        CanonicalJson::array(summon.command.iter().map(CanonicalJson::string)),
    )];

    members.push(member(
        "reuse",
        CanonicalJson::string(reuse_keyword(summon.reuse.unwrap_or_default())),
    ));

    let default_runtime = Runtime::default();
    let runtime = summon.runtime.as_ref().unwrap_or(&default_runtime);
    members.push(member("runtime", runtime_record(runtime)));

    let inputs = summon.inputs.iter().map(input_record).collect();
    push_unless_empty(&mut members, "input", canonical_set(inputs));

    let bindings = summon.bindings.iter().map(binding_record).collect();
    push_unless_empty(&mut members, "binding", canonical_set(bindings));

    if !summon.slots.is_empty() {
        let slots = summon
            .slots
            .iter()
            .map(|(name, slot)| {
                member(
                    name.as_str(),
                    CanonicalJson::object_of_distinct_members(vec![
                        member("path", CanonicalJson::string(slot.path.as_str())),
                        member("kind", CanonicalJson::string(slot.kind.to_string())),
                    ]),
                )
            })
            .collect();
        members.push(member(
            "slots",
            CanonicalJson::object_of_distinct_members(slots),
        ));
    }

    members.push(member("policy", elaborated_policy_record(policy)));

    CanonicalJson::object_of_distinct_members(members)
}

/// Every disposition class, always present, routed to its resolved
/// successors: the settled default made explicit rather than omitted.
fn elaborated_policy_record(policy: &EffectivePolicy) -> CanonicalJson {
    let classes = Disposition::ALL
        .into_iter()
        .map(|disposition| {
            let successors = policy.successors(disposition).to_vec();
            member(
                disposition.key(),
                CanonicalJson::array(canonical_set(names(&successors))),
            )
        })
        .collect();
    CanonicalJson::object_of_distinct_members(classes)
}

fn elaborated_edge_record(edge: &DerivedEdge) -> CanonicalJson {
    let mut members = vec![
        member("producer", CanonicalJson::string(edge.producer.as_str())),
        member("consumer", CanonicalJson::string(edge.consumer.as_str())),
    ];
    let bindings = edge
        .bindings
        .iter()
        .map(elaborated_binding_record)
        .collect();
    push_unless_empty(&mut members, "binding", canonical_set(bindings));
    CanonicalJson::object_of_distinct_members(members)
}

fn elaborated_binding_record(binding: &EdgeBinding) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member("slot", CanonicalJson::string(binding.slot.as_str())),
        member(
            "source",
            CanonicalJson::string(source_keyword(binding.source)),
        ),
        member("target", CanonicalJson::string(binding.target.as_str())),
        member(
            "access",
            CanonicalJson::string(access_keyword(binding.access)),
        ),
    ])
}

const fn source_keyword(source: ValueSource) -> &'static str {
    match source {
        ValueSource::Resolution => "resolution",
        ValueSource::Evidence => "evidence",
    }
}

fn elaborated_relation_record(relation: &StructuralRelation) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member(
            "producer",
            CanonicalJson::string(relation.producer.as_str()),
        ),
        member(
            "consumer",
            CanonicalJson::string(relation.consumer.as_str()),
        ),
        member(
            "kind",
            CanonicalJson::string(relation_kind_keyword(relation.kind)),
        ),
    ])
}

const fn relation_kind_keyword(kind: RelationKind) -> &'static str {
    match kind {
        RelationKind::Collection => "collection",
        RelationKind::Template => "template",
        RelationKind::Gathered => "gathered",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::RitualDocument;
    use crate::graph::ValidatedRitual;

    fn graph(text: &str) -> ValidatedRitual {
        let document = RitualDocument::parse(text).expect("fixture must parse");
        ValidatedRitual::validate(&document.ritual).expect("fixture must validate")
    }

    fn rendered(graph: &ValidatedRitual) -> String {
        String::from_utf8(elaborated_graph_record(graph).to_canonical_bytes()).unwrap()
    }

    /// The canonical authoring style of the surface documentation.
    const KEYED_STYLE: &str = concat!(
        "schema_version = 1\n",
        "\n",
        "[ritual]\n",
        "name = \"styled\"\n",
        "entries = [\"build\", \"lint\"]\n",
        "\n",
        "[ritual.summon.build]\n",
        "command = [\"make\", \"build\"]\n",
        "binding = [\n",
        "  { kind = \"output\", path = \"/dist/\" },\n",
        "]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "\n",
        "[ritual.summon.lint]\n",
        "command = [\"make\", \"lint\"]\n"
    );

    /// The same definition authored in a different style: comments, reordered
    /// tables, reordered keys, a differently ordered set, array-of-tables
    /// instead of an inline table, and different whitespace throughout.
    const EXPANDED_STYLE: &str = concat!(
        "schema_version = 1\n",
        "\n",
        "# The bones remember the graph, not the formatting.\n",
        "\n",
        "[ritual.summon.lint]\n",
        "command = [\"make\",   \"lint\"]\n",
        "\n",
        "[ritual]\n",
        "entries = [\n",
        "  \"lint\",   # a declared root set, not a sequence\n",
        "  \"build\",\n",
        "]\n",
        "name = \"styled\"\n",
        "\n",
        "[ritual.summon.build]\n",
        "command = [ \"make\",\n",
        "            \"build\" ]\n",
        "slots.artifacts = { kind = \"tree\", path = \"/dist/\" }\n",
        "\n",
        "[[ritual.summon.build.binding]]\n",
        "kind = \"output\"\n",
        "path = \"/dist/\"\n"
    );

    #[test]
    fn authoring_style_never_reaches_the_elaborated_identity() {
        let keyed = elaborated_graph_digest(&graph(KEYED_STYLE));
        let expanded = elaborated_graph_digest(&graph(EXPANDED_STYLE));
        assert_eq!(
            keyed, expanded,
            "style-equivalent documents elaborate to the same graph"
        );
        assert_eq!(keyed.domain(), DigestDomain::ElaboratedGraph);
    }

    /// The point of the phase: an explicit default and an omitted field are
    /// distinct NORMALIZED identities but the same ELABORATED identity.
    #[test]
    fn an_explicit_default_and_an_omitted_field_elaborate_identically() {
        use crate::document_identity::DocumentIdentity;

        let omitted = "schema_version = 1\n[ritual]\nname = \"r\"\nentries = [\"only\"]\n\
                        [ritual.summon.only]\ncommand = [\"true\"]\n";
        let explicit = "schema_version = 1\n[ritual]\nname = \"r\"\nentries = [\"only\"]\n\
                         [ritual.summon.only]\ncommand = [\"true\"]\nreuse = \"never\"\n";

        let omitted_digest = elaborated_graph_digest(&graph(omitted));
        let explicit_digest = elaborated_graph_digest(&graph(explicit));
        assert_eq!(
            omitted_digest, explicit_digest,
            "an explicit 'never' and an omitted reuse elaborate to the same graph"
        );

        let omitted_document = RitualDocument::parse(omitted).unwrap();
        let explicit_document = RitualDocument::parse(explicit).unwrap();
        let omitted_identity = DocumentIdentity::compute(omitted, &omitted_document).unwrap();
        let explicit_identity = DocumentIdentity::compute(explicit, &explicit_document).unwrap();
        assert_ne!(
            omitted_identity.normalized_definition(),
            explicit_identity.normalized_definition(),
            "the settled two-layer split: normalized identity still distinguishes them"
        );
    }

    #[test]
    fn a_minimal_ritual_records_resolved_defaults_rather_than_absence() {
        let text = concat!(
            "schema_version = 1\n[ritual]\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n"
        );
        let record = rendered(&graph(text));
        assert!(
            record.contains(r#""reuse":"never""#),
            "an omitted reuse is elaborated to its explicit default: {record}"
        );
        assert!(
            record.contains(r#""runtime":{}"#),
            "an omitted runtime is elaborated to its explicit empty record: {record}"
        );
        assert!(
            record.contains(concat!(
                r#""policy":{"abandoned":[],"contract_failed":[],"#,
                r#""execution_failed":[],"resolved":[],"skipped":[]}"#
            )),
            "an omitted policy is elaborated to its explicit default: {record}"
        );
        assert!(
            !record.contains("\"after\""),
            "after is redundant with the edge list and is not repeated: {record}"
        );
    }

    #[test]
    fn a_wired_pair_elaborates_its_edge_with_no_kind_discriminator() {
        let text = concat!(
            "schema_version = 1\n[ritual]\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "slots.out = { path = \"/a-out\", kind = \"file\" }\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\n",
            "input = [{ from = \"a.out\", target = \"/in\", access = \"read\" }]\n"
        );
        let record = rendered(&graph(text));
        assert!(
            record.contains(concat!(
                r#"{"binding":[{"access":"read","slot":"out","source":"resolution","#,
                r#""target":"/in"}],"consumer":"b","producer":"a"}"#
            )),
            "the edge record has no 'kind' member: {record}"
        );
    }

    #[test]
    fn an_order_only_edge_elaborates_with_an_empty_binding_list() {
        let text = concat!(
            "schema_version = 1\n[ritual]\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\nafter = [\"a\"]\n"
        );
        let record = rendered(&graph(text));
        assert!(
            record.contains(r#""edge":[{"consumer":"b","producer":"a"}]"#),
            "an order-only edge carries no binding member at all: {record}"
        );
    }

    #[test]
    fn the_worked_example_records_expansion_and_gather_wiring() {
        let record = rendered(&graph(crate::document::tests::WORKED_EXAMPLE));
        assert!(
            record.contains(r#""expansion":{"scenario-runs""#),
            "{record}"
        );
        assert!(
            record.contains(r#""gather":{"scenario-results""#),
            "{record}"
        );
        assert!(
            record.contains(concat!(
                r#"{"consumer":"scenario-runs","kind":"collection","producer":"list-scenarios"},"#,
                r#"{"consumer":"scenario-results","kind":"gathered","producer":"run-scenario"},"#,
                r#"{"consumer":"run-scenario","kind":"template","producer":"scenario-runs"}"#
            )),
            "structural relations keep their producer-then-consumer order: {record}"
        );
    }

    /// A slot binding declared twice, in different authored order, collapses
    /// through the same canonical-set rule normalization uses.
    #[test]
    fn edge_bindings_are_a_canonical_set_independent_of_authored_order() {
        let forward = concat!(
            "schema_version = 1\n[ritual]\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "slots.first = { path = \"/first\", kind = \"file\" }\n",
            "slots.second = { path = \"/second\", kind = \"file\" }\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\nafter = [\"a\"]\ninput = [\n",
            "  { from = \"a.first\", target = \"/in/first\", access = \"read\" },\n",
            "  { from = \"a.second\", target = \"/in/second\", access = \"read\" },\n",
            "]\n"
        );
        let reversed = concat!(
            "schema_version = 1\n[ritual]\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "slots.first = { path = \"/first\", kind = \"file\" }\n",
            "slots.second = { path = \"/second\", kind = \"file\" }\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\nafter = [\"a\"]\ninput = [\n",
            "  { from = \"a.second\", target = \"/in/second\", access = \"read\" },\n",
            "  { from = \"a.first\", target = \"/in/first\", access = \"read\" },\n",
            "]\n"
        );
        assert_eq!(
            elaborated_graph_digest(&graph(forward)),
            elaborated_graph_digest(&graph(reversed)),
            "the two authored orders elaborate to the same graph"
        );
    }
}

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
//! - an omitted `ambiguous_retry` becomes the explicit effective policy
//!   [`Summon::effective_ambiguous_retry`] derives from declared
//!   external-effect authority;
//! - an omitted `policy` becomes the explicit *effective* policy — every
//!   disposition class present, routed to the derived successors on
//!   `resolved` and to nothing otherwise, exactly as
//!   [`crate::graph::effective_policy`] resolves it;
//! - an omitted `runtime` becomes the explicit name of the Ritual's
//!   `default-runtime`, so every executable Summon states the exact Runtime
//!   definition it resolved to rather than leaving a default to be re-resolved
//!   later from a name whose meaning may since have changed.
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
//! - **Runtime definitions** are carried once, in the Ritual's own `runtime`
//!   table, exactly as normalization records them: a definition has no settled
//!   default to resolve. Each Summon then carries only the *name* it resolved
//!   to, which is what pins the exact definition this graph executes under.
//!   `default-runtime` itself is not recorded — it is fully resolved into every
//!   Summon's explicit reference, so repeating it would be redundant rather
//!   than additional semantic content, exactly as `after` is.
//! - **Summons** carry their command, resolved `reuse`, resolved `runtime`
//!   reference, authored `timeout`,
//!   declared inputs and bindings, declared slots, and resolved `policy`.
//!   `after` is *not* recorded here: an `after` declaration exists only to
//!   produce a derived ordering edge, and that edge is already carried by the
//!   record's edge list, so repeating it would be redundant rather than
//!   additional semantic content.
//! - **Canonical node paths.** Every path is stated as the node it names, with
//!   the inert trailing slash an author may have written dropped. `/dist` and
//!   `/dist/` are two authorings of one elaborated graph; only the
//!   *normalized* record, which digests the authored document, distinguishes
//!   how the author spelled it.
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
    PathSpelling, binding_record, canonical_set, capture_summon_record, expansion_record,
    gather_record, input_record, member, names, publish_summon_record, push_keyed_constructs,
    push_unless_empty, runtime_definition_record, schema_marker, stdin_record, summon_slot_record,
};
use crate::graph::{
    DerivedEdge, EdgeBinding, EffectivePolicy, StructuralRelation, ValidatedRitual,
};
use crate::name::Name;
use crate::ritual::{BoundarySummon, DiagnosticCapture, Disposition, RuntimeDefinition, Summon};
use giwri_core::{ContentDigest, DigestDomain};

/// The canonical record member names this encoder writes that coincide, today,
/// with an authored key of [`crate::grammar`].
///
/// They are deliberately **not** imported from there. A record's layout is
/// versioned by [`CANONICAL_RECORD_SCHEMA`](crate::CANONICAL_RECORD_SCHEMA)
/// and its identity composed from `DomainSchemas`, never from the authored
/// constant, so an authored-key rename — a `giwri_schema` change — must never
/// silently alter recorded bytes
/// (`docs/persistence-schema-freeze-requirements.md`). A test below pins each
/// pair as equal today; a future inequality is deliberate, reviewed divergence
/// rather than a bug.
mod record_members {
    pub(super) const RUNTIME: &str = "runtime";
    pub(super) const SUMMON: &str = "summon";
    pub(super) const COMMAND: &str = "command";
    pub(super) const TIMEOUT: &str = "timeout";
}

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

    push_keyed_constructs(
        &mut members,
        record_members::RUNTIME,
        &ritual.runtimes,
        runtime_definition_record,
    );

    let summons = ritual
        .summons
        .iter()
        .map(|(name, summon)| {
            // Both maps are total over the declared Summons: validation refuses
            // a Ritual in which any Summon lacks an effective policy or an
            // effective Runtime, so indexing states that invariant rather than
            // adding a branch that only restates it.
            let policy = &graph.policies()[name];
            // A boundary Summon runs in the engine and selects no Runtime, so
            // the two maps that are total over *command* Summons are consulted
            // only for one. Its record is the transition and its routing.
            let selection = graph.runtime_selection().get(name).map(|runtime| {
                let definition = &ritual.runtimes[runtime];
                (runtime, definition)
            });
            member(
                name.as_str(),
                elaborated_summon_record(summon, selection, policy, ritual.diagnostic_capture),
            )
        })
        .collect();
    members.push(member(
        record_members::SUMMON,
        CanonicalJson::object_of_distinct_members(summons),
    ));

    push_keyed_constructs(&mut members, "expansion", &ritual.expansions, |expansion| {
        expansion_record(expansion, PathSpelling::Node)
    });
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

fn elaborated_summon_record(
    summon: &Summon,
    selection: Option<(&Name, &RuntimeDefinition)>,
    policy: &EffectivePolicy,
    ritual_capture: Option<DiagnosticCapture>,
) -> CanonicalJson {
    // A boundary Summon has no command to state, no Runtime to pin, no reuse
    // substitution to resolve, and no Waking whose ambiguity could be
    // classified. Recording those keys as filled-in defaults would state
    // resolutions that were never available, so the record carries the
    // transition itself and the routing that transition may take.
    let mut members = match summon.boundary() {
        Some(BoundarySummon::Capture(capture)) => {
            vec![member("capture", capture_summon_record(capture))]
        }
        Some(BoundarySummon::Publish(publish)) => {
            vec![member("publish", publish_summon_record(publish))]
        }
        None => {
            let (runtime, definition) =
                selection.expect("validation gives every command Summon an effective Runtime");
            let mut members = vec![member(
                record_members::COMMAND,
                CanonicalJson::array(summon.command.iter().map(CanonicalJson::string)),
            )];
            members.push(member(
                "reuse",
                CanonicalJson::string(summon.reuse.unwrap_or_default().keyword()),
            ));

            // The effective policy is always recorded, whether declared or
            // derived: the elaborated graph is what an instance executes, and
            // recovery consults one value rather than re-deriving it. Which of
            // the two produced it is a fact of the authored document, and
            // stays in the normalized record.
            members.push(member(
                "ambiguous_retry",
                CanonicalJson::string(summon.effective_ambiguous_retry(definition).keyword()),
            ));

            // The pinned Runtime reference sits beside the effective policy
            // whose derivation consumed it, so that policy stays explainable
            // from the record without re-resolving a name whose meaning may
            // since have changed.
            members.push(member(
                record_members::RUNTIME,
                CanonicalJson::string(runtime.as_str()),
            ));

            // Recorded always, declared or derived, for the reason
            // `ambiguous_retry` is: the elaborated graph is what an instance
            // executes, and the terminal boundary consults one value rather
            // than re-deriving it from a Ritual-wide setting and a Runtime's
            // secret list. Which of the four precedence arms produced it is a
            // fact of the authored document and stays in the normalized record.
            members.push(member(
                "diagnostic_capture",
                CanonicalJson::string(
                    summon
                        .effective_diagnostic_capture(ritual_capture, definition)
                        .keyword(),
                ),
            ));
            if let Some(timeout) = &summon.timeout {
                members.push(member(
                    record_members::TIMEOUT,
                    CanonicalJson::string(timeout.to_string()),
                ));
            }
            if let Some(stdin) = &summon.stdin {
                members.push(member("stdin", stdin_record(stdin)));
            }
            members
        }
    };

    // The elaborated record is the resolved graph's identity, so every path is
    // stated as the node it names: `/dist` and `/dist/` are one elaborated
    // graph, and only the normalized record distinguishes them.
    let inputs = summon
        .inputs
        .iter()
        .map(|input| input_record(input, PathSpelling::Node))
        .collect();
    push_unless_empty(&mut members, "input", canonical_set(inputs));

    let bindings = summon
        .bindings
        .iter()
        .map(|binding| binding_record(binding, PathSpelling::Node))
        .collect();
    push_unless_empty(&mut members, "binding", canonical_set(bindings));

    push_keyed_constructs(&mut members, "slots", &summon.slots, |slot| {
        summon_slot_record(slot, PathSpelling::Node)
    });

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
        member("source", CanonicalJson::string(binding.source.keyword())),
        member("target", CanonicalJson::string(binding.target.as_node())),
        member("access", CanonicalJson::string(binding.access.keyword())),
    ])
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
        member("kind", CanonicalJson::string(relation.kind.keyword())),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::RitualDocument;
    use crate::graph::ValidatedRitual;

    fn graph(text: &str) -> ValidatedRitual {
        let document = RitualDocument::parse(text).expect("fixture must parse");
        ValidatedRitual::validate(document.ritual).expect("fixture must validate")
    }

    fn rendered(graph: &ValidatedRitual) -> String {
        String::from_utf8(elaborated_graph_record(graph).to_canonical_bytes()).unwrap()
    }

    /// The canonical authoring style of the surface documentation.
    const KEYED_STYLE: &str = concat!(
        "giwri_schema = \"0.3.1\"\n",
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"styled\"\n",
        "entries = [\"build\", \"lint\"]\n",
        "\n",
        "[ritual.summon.build]\n",
        "command = [\"make\", \"build\"]\n",
        "binding = [\n",
        "  { kind = \"create\", path = \"/dist/\" },\n",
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
        "giwri_schema = \"0.3.1\"\n",
        "\n",
        "# The bones remember the graph, not the formatting.\n",
        "\n",
        "[ritual.summon.lint]\n",
        "command = [\"make\",   \"lint\"]\n",
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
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
        "kind = \"create\"\n",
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

        let omitted = "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
                        [ritual.summon.only]\ncommand = [\"true\"]\n";
        let explicit = "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
                         [ritual.summon.only]\ncommand = [\"true\"]\nreuse = \"never\"\n";

        let omitted_digest = elaborated_graph_digest(&graph(omitted));
        let explicit_digest = elaborated_graph_digest(&graph(explicit));
        assert_eq!(
            omitted_digest, explicit_digest,
            "an explicit 'never' and an omitted reuse elaborate to the same graph"
        );

        let (omitted_identity, _) = DocumentIdentity::compute(omitted).unwrap();
        let (explicit_identity, _) = DocumentIdentity::compute(explicit).unwrap();
        assert_ne!(
            omitted_identity.normalized_definition(),
            explicit_identity.normalized_definition(),
            "the settled two-layer split: normalized identity still distinguishes them"
        );
    }

    /// The two-layer split applied to a spelling rather than to a default: a
    /// path written with and without its inert trailing slash is one
    /// elaborated graph and two authored documents.
    #[test]
    fn two_spellings_of_one_node_elaborate_identically_and_normalize_apart() {
        use crate::document_identity::DocumentIdentity;

        let text = |slot: &str, target: &str| {
            format!(
                "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n\
                 [ritual.summon.a]\ncommand = [\"true\"]\n\
                 slots.tree = {{ path = \"{slot}\", kind = \"tree\" }}\n\
                 [ritual.summon.b]\ncommand = [\"true\"]\n\
                 input = [{{ from = \"a.tree\", target = \"{target}\", access = \"read\" }}]\n"
            )
        };
        let slashed = text("/dist/", "/in/");
        let bare = text("/dist", "/in");

        let record = rendered(&graph(&bare));
        assert_eq!(
            rendered(&graph(&slashed)),
            record,
            "the elaborated record states the node, however the author spelled it"
        );
        assert!(
            record.contains(r#""target":"/in""#),
            "and states it as the node it names: {record}"
        );
        assert!(
            record.contains(r#""path":"/dist""#),
            "the slot adapter states it the same way: {record}"
        );

        let (slashed_identity, _) = DocumentIdentity::compute(&slashed).unwrap();
        let (bare_identity, _) = DocumentIdentity::compute(&bare).unwrap();
        assert_ne!(
            slashed_identity.normalized_definition(),
            bare_identity.normalized_definition(),
            "the normalized record still preserves which spelling was authored"
        );
    }

    #[test]
    fn a_minimal_ritual_records_resolved_defaults_rather_than_absence() {
        let text = concat!(
            "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n"
        );
        let record = rendered(&graph(text));
        assert!(
            record.contains(r#""reuse":"never""#),
            "an omitted reuse is elaborated to its explicit default: {record}"
        );
        assert!(
            record.contains(r#""runtime":{"local":{}}"#),
            "the Ritual's Runtime definitions are pinned in the graph: {record}"
        );
        assert!(
            record.contains(r#""runtime":"local""#),
            "an unselected Runtime is elaborated to the resolved default's name: {record}"
        );
        assert!(
            !record.contains("\"timeout\""),
            "an unauthored ceiling has no settled default to fill: {record}"
        );
        assert!(
            !record.contains("\"default-runtime\""),
            "the default is resolved into every Summon rather than repeated: {record}"
        );
        assert!(
            record.contains(concat!(
                r#""policy":{"abandoned":[],"contract_failed":[],"#,
                r#""execution_failed":[],"input_conflicted":[],"publish_ambiguous":[],"resolved":[],"skipped":[]}"#
            )),
            "an omitted policy is elaborated to its explicit default: {record}"
        );
        assert!(
            record.contains(r#""ambiguous_retry":"safe""#),
            "a Summon with no declared external authority elaborates to safe: {record}"
        );
        assert!(
            !record.contains("\"after\""),
            "after is redundant with the edge list and is not repeated: {record}"
        );
    }

    /// The elaborated record always states the *effective* policy, and the
    /// authored/derived distinction that the normalized record keeps is exactly
    /// the one this record deliberately drops — the same two-layer split
    /// `reuse` already demonstrates, over a default that is derived rather than
    /// constant.
    ///
    /// This is also where the re-routed derivation is stated end to end: the
    /// authority it reads now comes from the *resolved* Runtime, so selecting a
    /// different Runtime — or moving the same authority from an explicit
    /// selection into the Ritual default — is what moves the derived value.
    #[test]
    fn ambiguous_retry_elaborates_to_its_effective_value_however_it_was_reached() {
        use crate::document_identity::DocumentIdentity;

        let summon = |body: &str| {
            format!(
                "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\n\
                 runtime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\n\
                 name = \"r\"\nentries = [\"only\"]\n\
                 [ritual.summon.only]\ncommand = [\"true\"]\n{body}"
            )
        };
        let effectful = "runtime = \"net\"\n";

        // Derived unsafe and declared unsafe are one elaborated graph.
        let derived = summon(effectful);
        let declared = summon(&format!("{effectful}ambiguous_retry = \"unsafe\"\n"));
        assert!(
            rendered(&graph(&derived)).contains(r#""ambiguous_retry":"unsafe""#),
            "declared network authority derives the conservative default"
        );
        assert_eq!(
            elaborated_graph_digest(&graph(&derived)),
            elaborated_graph_digest(&graph(&declared)),
            "an explicit declaration equal to the derived value is the same graph"
        );

        let (derived_identity, _) = DocumentIdentity::compute(&derived).unwrap();
        let (declared_identity, _) = DocumentIdentity::compute(&declared).unwrap();
        assert_ne!(
            derived_identity.normalized_definition(),
            declared_identity.normalized_definition(),
            "AR-03/AR-04: the authored document still records that it was declared"
        );

        // An override that contradicts the derived default reaches the record.
        let overridden = summon(&format!("{effectful}ambiguous_retry = \"safe\"\n"));
        assert!(
            rendered(&graph(&overridden)).contains(r#""ambiguous_retry":"safe""#),
            "an explicit safe override wins over the effectful default"
        );
        assert_ne!(
            elaborated_graph_digest(&graph(&overridden)),
            elaborated_graph_digest(&graph(&derived)),
            "and the two resolve to different graphs"
        );

        // The Runtime reference is resolved before the derivation runs, so the
        // same Summon body derives opposite policies under two Runtimes.
        let offline = rendered(&graph(&summon("")));
        assert!(
            offline.contains(r#""ambiguous_retry":"safe""#)
                && offline.contains(r#""runtime":"local""#),
            "the inert default Runtime grants nothing: {offline}"
        );

        // And the same is true when the authority arrives through the Ritual
        // default rather than an explicit selection: one derivation, two ways
        // of reaching the definition it reads.
        let by_default =
            summon("").replace("default-runtime = \"local\"", "default-runtime = \"net\"");
        let defaulted = rendered(&graph(&by_default));
        assert!(
            defaulted.contains(r#""ambiguous_retry":"unsafe""#)
                && defaulted.contains(r#""runtime":"net""#),
            "effect-capable authority reached by Ritual default derives the same: {defaulted}"
        );
        assert_eq!(
            elaborated_graph_digest(&graph(&by_default)),
            elaborated_graph_digest(&graph(&derived)),
            "and selecting that Runtime explicitly is the same elaborated graph"
        );

        // The authored ceiling reaches the elaborated Summon rather than the
        // Runtime it selects.
        let timed = rendered(&graph(&summon("timeout = \"90s\"\n")));
        assert!(timed.contains(r#""timeout":"90s""#), "{timed}");
    }

    /// Every executable Summon resolves to exactly one Runtime definition,
    /// directly or by Ritual default, and both references must resolve.
    #[test]
    fn every_summon_resolves_to_exactly_one_declared_runtime() {
        use crate::graph_error::GraphErrorKind;
        use crate::name::Name;

        let ritual = |body: &str| {
            let text = format!(
                "giwri_schema = \"0.3.1\"\n[ritual]\nname = \"r\"\nentries = [\"only\"]\n{body}"
            );
            let document = RitualDocument::parse(&text).expect("fixture must parse");
            ValidatedRitual::validate(document.ritual)
        };

        let unselected = ritual("[ritual.summon.only]\ncommand = [\"true\"]\n")
            .err()
            .unwrap();
        assert_eq!(unselected.location(), "ritual.summon.only");
        assert_eq!(
            unselected.kind(),
            &GraphErrorKind::UnselectedRuntime(Name::new("only").unwrap()),
            "there is no implicit third source of a Runtime selection"
        );

        let dangling_default = ritual(concat!(
            "default-runtime = \"missing\"\n",
            "[ritual.runtime.local]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
            "runtime = \"local\"\n"
        ))
        .err()
        .unwrap();
        assert_eq!(dangling_default.location(), "ritual.default-runtime");
        assert_eq!(
            dangling_default.kind(),
            &GraphErrorKind::UndeclaredRuntime(Name::new("missing").unwrap()),
            "an unusable default is refused where it was written, not where it would be used"
        );

        let dangling_selection = ritual(concat!(
            "default-runtime = \"local\"\n",
            "[ritual.runtime.local]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
            "runtime = \"agent\"\n"
        ))
        .err()
        .unwrap();
        assert_eq!(dangling_selection.location(), "ritual.summon.only.runtime");
        assert_eq!(
            dangling_selection.kind(),
            &GraphErrorKind::UndeclaredRuntime(Name::new("agent").unwrap())
        );

        // A Runtime no Summon selects is not an error: declaring more Runtimes
        // than one graph traversal needs is the least-authority idiom, not a
        // dead declaration the surface has to refuse.
        let resolved = ritual(concat!(
            "default-runtime = \"local\"\n",
            "[ritual.runtime.local]\n",
            "[ritual.runtime.unused]\n",
            "capabilities = [\"network\"]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n"
        ))
        .unwrap();
        let only = Name::new("only").unwrap();
        assert_eq!(
            resolved.runtime_selection()[&only],
            Name::new("local").unwrap()
        );
        assert!(
            resolved
                .runtime(&only)
                .expect("a declared Summon has a resolved Runtime")
                .capabilities
                .is_empty()
        );
        assert!(
            resolved.runtime(&Name::new("absent").unwrap()).is_none(),
            "a name this Ritual never declares has no resolved Runtime"
        );
    }

    #[test]
    fn a_wired_pair_elaborates_its_edge_with_no_kind_discriminator() {
        let text = concat!(
            "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n",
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
            "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n",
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
        let record = rendered(&graph(crate::worked_example::WORKED_EXAMPLE));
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
                r#"{"consumer":"run-scenario","kind":"template","producer":"scenario-runs"},"#,
                r#"{"consumer":"scenario-results","kind":"gathered","producer":"scenario-runs"}"#
            )),
            "structural relations keep their producer-then-consumer order: {record}"
        );
    }

    /// A slot binding declared twice, in different authored order, collapses
    /// through the same canonical-set rule normalization uses.
    #[test]
    fn edge_bindings_are_a_canonical_set_independent_of_authored_order() {
        let forward = concat!(
            "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "slots.first = { path = \"/first\", kind = \"file\" }\n",
            "slots.second = { path = \"/second\", kind = \"file\" }\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\nafter = [\"a\"]\ninput = [\n",
            "  { from = \"a.first\", target = \"/in/first\", access = \"read\" },\n",
            "  { from = \"a.second\", target = \"/in/second\", access = \"read\" },\n",
            "]\n"
        );
        let reversed = concat!(
            "giwri_schema = \"0.3.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n",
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

    /// The STDIO members, layered exactly as `timeout` and `ambiguous_retry`
    /// are: the authored ceiling only when authored, the effective retention
    /// policy always.
    #[test]
    fn the_stdio_members_are_layered_like_the_ceiling_and_the_retry_policy() {
        let with_summon = |extra: &str, slot: &str| {
            format!(
                concat!(
                    "giwri_schema = \"0.3.1\"\n[ritual]\n",
                    "runtime.local.capabilities = []\n",
                    "runtime.keyed.secrets = [{{ ref = \"token\", env = \"GIWRI_TOKEN\" }}]\n",
                    "default-runtime = \"local\"\n",
                    "name = \"r\"\nentries = [\"a\"]\n",
                    "[ritual.summon.a]\ncommand = [\"true\"]\n",
                    "slots.out = {{ path = \"/out\", kind = \"file\" }}\n",
                    "policy.resolved = [\"b\"]\n",
                    "[ritual.summon.b]\ncommand = [\"true\"]\n{}{}"
                ),
                slot, extra
            )
        };

        let bounded = rendered(&graph(&with_summon(
            "",
            "slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
        )));
        assert!(
            bounded.contains(r#""said":{"kind":"file","limit":"4KiB","stream":"stdout"}"#),
            "the authored ceiling is stated as it was written: {bounded}"
        );

        let unbounded = rendered(&graph(&with_summon(
            "",
            "slots.said = { stream = \"stdout\", kind = \"file\" }\n",
        )));
        assert!(
            unbounded.contains(r#""said":{"kind":"file","stream":"stdout"}"#)
                && !unbounded.contains("\"limit\""),
            "an omitted ceiling stays omitted; the effective value is the Waking's: {unbounded}"
        );

        assert!(
            rendered(&graph(&with_summon("", ""))).contains(r#""diagnostic_capture":"retain""#),
            "the effective retention policy is always recorded, derived or declared"
        );
        assert!(
            rendered(&graph(&with_summon(
                "diagnostic_capture = \"discard\"\n",
                ""
            )))
            .contains(r#""diagnostic_capture":"discard""#)
        );
        assert!(
            rendered(&graph(&with_summon("runtime = \"keyed\"\n", "")))
                .contains(r#""diagnostic_capture":"discard""#),
            "a Runtime declaring a secret derives the refusal into the executed graph"
        );

        let piped = rendered(&graph(&with_summon("stdin = { from = \"a.out\" }\n", "")));
        assert!(
            piped.contains(r#""stdin":{"from":"a.out"}"#),
            "the stdin edge's source is stated in the graph an instance executes: {piped}"
        );
        assert!(
            !rendered(&graph(&with_summon("", ""))).contains("\"stdin\""),
            "and is absent when nothing was declared"
        );
    }

    /// The elaborated record's member names are pinned to the authored keys
    /// they coincide with today, for the reason
    /// `document_normalization`'s pin states: the two vocabularies are
    /// versioned separately, and a divergence must be a decision rather than
    /// an accident.
    #[test]
    fn every_record_member_name_equals_its_authored_key_today() {
        use crate::grammar::ritual_document::{ritual, summon};

        assert_eq!(record_members::RUNTIME, ritual::RUNTIME);
        assert_eq!(record_members::RUNTIME, summon::RUNTIME);
        assert_eq!(record_members::SUMMON, ritual::SUMMON);
        assert_eq!(record_members::COMMAND, summon::COMMAND);
        assert_eq!(record_members::TIMEOUT, summon::TIMEOUT);
    }
}

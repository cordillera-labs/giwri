//! Diagnostics for cross-construct graph validation.
//!
//! These rejections are properties of the whole `[ritual]` domain rather than
//! of one authored key, but every one of them still names the authored
//! location that carries the offending reference — a dangling `from`, the
//! entry list, the Summon that can never activate — because a graph-level
//! failure is only actionable when the author knows which line to edit.

use giwri_grammar::ViewPath;
use giwri_grammar::{BindingKind, Disposition, SlotKind};
use giwri_grammar::{Name, SlotRef};
use std::fmt;

/// Renders a chant-circle witness as `a -> b -> a`.
fn render_cycle(path: &[Name]) -> String {
    path.iter()
        .map(Name::as_str)
        .collect::<Vec<_>>()
        .join(" -> ")
}

/// What was wrong about the graph the authored constructs describe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphErrorKind {
    /// One Summon declares the same input entry twice.
    DuplicateInputEntry { declared_at: String },
    /// A Runtime reference names no declared Runtime definition.
    UndeclaredRuntime(Name),
    /// A Summon selects no Runtime and the Ritual declares no default one.
    /// Every executable Summon resolves to exactly one Runtime definition,
    /// directly or by Ritual default; there is no implicit third source.
    UnselectedRuntime(Name),
    /// A Summon declares `reuse = "exact"` while its resolved Runtime grants
    /// authority capable of changing external mutable reality.
    ///
    /// `exact` is the author's assertion that this Summon's result is a
    /// function of its execution contract alone, and substituting a prior
    /// result is precisely a decision not to run the command. A command that
    /// may change the world outside its private view is one whose *effect* is
    /// part of what running it means, so the two declarations contradict each
    /// other: honouring `exact` would silently withhold an effect the author
    /// asked for, and honouring the effect would make `exact` a word with no
    /// consequence. There is no authored way to declare an effect idempotent
    /// yet, so this is refused rather than reconciled.
    EffectfulExactReuse {
        /// The Summon that declared `exact`.
        summon: Name,
        /// The Runtime whose declared capabilities grant the authority.
        runtime: Name,
    },
    /// A reference names a producer no construct declares.
    UndeclaredProducer(Name),
    /// The referenced producer declares no slot of that name.
    UndeclaredSlot(SlotRef),
    /// The reserved `project` producer exposes only its Captured state.
    UndeclaredProjectSlot(Name),
    /// An expansion site is a wiring construct, not a value producer.
    ExpansionIsNotAValueProducer(SlotRef),
    /// Evidence is retained per Waking, so only a Summon can supply it.
    EvidenceProducerIsNotASummon(Name),
    /// Boundary Summons are Summons but never create Wakings, so they cannot supply evidence.
    EvidenceProducerIsNotAWaking(Name),
    /// Publish accepts one immutable file or tree value, never a collection.
    CollectionCannotBePublished(SlotRef),
    /// A `stdin` source names a slot whose declared kind is not one file value.
    ///
    /// A stdin declaration materializes exactly one immutable file value as an
    /// ephemeral descriptor. A tree has no single byte sequence to be, and a
    /// collection delivered as its canonical bytes would make the surface's one
    /// structured value type indistinguishable from a file that happens to hold
    /// JSON — a widening `docs/state-transition-and-dataflow-semantics.md` §3.1
    /// deliberately does not take.
    StdinSourceKind {
        /// The source that was named.
        reference: SlotRef,
        /// The kind that source declares.
        kind: SlotKind,
    },
    /// Only a Publish boundary Activation can reach `publish_ambiguous`, so
    /// routing that class from anything else is wiring nothing can traverse.
    PublishAmbiguousOnNonPublishSummon,
    /// `publish_ambiguous` says GIWRI could not establish what the destination
    /// now holds. Routing it straight into another Publish would make an
    /// automatic second attempt at the mutation whose outcome is unknown.
    AutomaticPublishRecovery(Name),
    /// An input-derived edge exists but the producer can never activate it.
    InputEdgeNeverActivated { producer: Name, consumer: Name },
    /// `from` requires an `ActivationResolution`, which this disposition lacks.
    ResolutionInputUnavailable {
        reference: SlotRef,
        disposition: Disposition,
    },
    /// `evidence-from` requires a failure Waking, which this disposition lacks.
    EvidenceInputUnavailable {
        reference: SlotRef,
        disposition: Disposition,
    },
    /// An expansion consumes a Summon's recorded collection slot.
    CollectionProducerIsNotASummon(Name),
    /// The referenced slot exists but is not a collection.
    CollectionSlotIsNotACollection { reference: SlotRef, kind: SlotKind },
    /// An expansion template must be a declared Summon.
    TemplateIsNotASummon(Name),
    /// An expansion template must be a command Summon.
    ///
    /// A mapped expansion populates its members from a frozen
    /// `GatherPopulation` schema-1 encoding, and a boundary Summon has nothing
    /// that encoding describes: no Waking, no member attempt, and — for
    /// Publish — no slot to gather. `docs/authored-surface-schema.md` offered
    /// either prohibiting this or evolving that frozen encoding; the
    /// prohibition is the arm GIWRI took, so the encoding stays where it was.
    TemplateIsABoundarySummon(Name),
    /// A gather must name a declared expansion site.
    UndeclaredExpansion(Name),
    /// A gather's member slot must be declared on its expansion's template.
    UndeclaredMemberSlot { template: Name, slot: Name },
    /// A policy successor must be a declared Summon.
    UndeclaredSuccessor(Name),
    /// A template's activation flows through its declared expansion site,
    /// not a policy successor.
    SuccessorIsAnExpansionTemplate(Name),
    /// An `after` predecessor must be a declared Summon.
    UndeclaredPredecessor(Name),
    /// An entry must be a declared Summon.
    UndeclaredEntry(Name),
    /// A template's activation flows through its declared expansion site,
    /// not an entry declaration, so declaring one as a second activation
    /// root is a contradiction.
    EntryIsAnExpansionTemplate(Name),
    /// A root that waits on a predecessor could never activate.
    EntryHasIncomingEdge { entry: Name, producer: Name },
    /// An `after` or `input` declaration routed a derived edge into a
    /// template, whose activation flows through its declared expansion site
    /// instead.
    TemplateHasIncomingEdge { template: Name, producer: Name },
    /// A Summon with no derived incoming edges that declares no entry role.
    SilentRoot(Name),
    /// A Summon no declared entry can reach.
    UnreachableSummon(Name),
    /// A dependency cycle: the witness path returns to its own first node.
    ChantCircle(Vec<Name>),
    /// Two input entries claim overlapping targets in one view.
    OverlappingInputTargets { first: ViewPath, second: ViewPath },
    /// A new typed input, route, or recurrence reference could not be proved
    /// compatible with the graph's declared values and scopes.
    InvalidTypedControl { reason: String },
    /// A route rule names a target that is not a derived consumer edge.
    RouteTargetHasNoDerivedEdge { source: Name, target: Name },
    /// A control graph has recurrence annotations or a cycle shape the
    /// bounded first slice cannot represent.
    InvalidRecurrence { reason: String },
    /// Two declarations of one node of the view contradict each other. The
    /// node is the whole of the comparison: a trailing slash is inert, so
    /// `/x` and `/x/` reach this the same way two identical spellings do.
    ContradictoryScopes { path: ViewPath, declared_at: String },
    /// A narrower scope cannot refine the broader one it sits inside.
    IncoherentRefinement {
        broad: BindingKind,
        broad_path: ViewPath,
        narrow: BindingKind,
        narrow_path: ViewPath,
    },
}

impl fmt::Display for GraphErrorKind {
    #[allow(clippy::too_many_lines)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateInputEntry { declared_at } => write!(
                f,
                "this input entry is identical to the one declared at {declared_at}; each derived binding is stated exactly once"
            ),
            Self::UndeclaredRuntime(runtime) => write!(
                f,
                "no Runtime definition named '{runtime}' is declared; a Runtime is declared once at Ritual scope and selected by name"
            ),
            Self::UnselectedRuntime(summon) => write!(
                f,
                "Summon '{summon}' selects no Runtime and this Ritual declares no 'default-runtime'; every executable Summon resolves to exactly one Runtime definition"
            ),
            Self::EffectfulExactReuse { summon, runtime } => write!(
                f,
                "Summon '{summon}' declares reuse = \"exact\" and runs under Runtime '{runtime}', whose declared capabilities grant external effect authority; an asserted-deterministic Summon cannot also be one whose running changes the world outside its view"
            ),
            Self::UndeclaredProducer(producer) => write!(
                f,
                "no Summon, expansion site, or gather named '{producer}' is declared"
            ),
            Self::UndeclaredSlot(reference) => write!(
                f,
                "producer '{}' declares no slot named '{}'",
                reference.producer, reference.slot
            ),
            Self::UndeclaredProjectSlot(slot) => write!(
                f,
                "the reserved project producer exposes only 'project.capture', not '{slot}'"
            ),
            Self::ExpansionIsNotAValueProducer(reference) => write!(
                f,
                "expansion site '{}' declares no slots; consume its gather instead",
                reference.producer
            ),
            Self::EvidenceProducerIsNotASummon(producer) => write!(
                f,
                "'{producer}' is not a Summon, and evidence is retained per Waking"
            ),
            Self::EvidenceProducerIsNotAWaking(producer) => write!(
                f,
                "boundary Summon '{producer}' creates no Waking and therefore supplies no Waking evidence"
            ),
            Self::StdinSourceKind { reference, kind } => write!(
                f,
                "stdin source '{reference}' is a {kind}; standard input materializes one immutable file value"
            ),
            Self::CollectionCannotBePublished(reference) => write!(
                f,
                "Publish source '{reference}' is a collection; safe Publish accepts one immutable file or tree value"
            ),
            Self::PublishAmbiguousOnNonPublishSummon => f.write_str(
                "only a Publish Summon reaches 'publish_ambiguous'; this Summon can never route that class"
            ),
            Self::AutomaticPublishRecovery(successor) => write!(
                f,
                "'publish_ambiguous' cannot route to Publish Summon '{successor}': uncertain partial publication is diagnosed, never automatically republished"
            ),
            Self::InputEdgeNeverActivated { producer, consumer } => write!(
                f,
                "input edge '{producer}' -> '{consumer}' can never activate under the producer's effective policy"
            ),
            Self::ResolutionInputUnavailable {
                reference,
                disposition,
            } => write!(
                f,
                "resolution input '{reference}' is unavailable on '{}'; `from` requires the producer to resolve",
                disposition.key()
            ),
            Self::EvidenceInputUnavailable {
                reference,
                disposition,
            } => write!(
                f,
                "evidence input '{reference}' is unavailable on '{}'; `evidence-from` is only valid on execution_failed or contract_failed",
                disposition.key()
            ),
            Self::CollectionProducerIsNotASummon(producer) => write!(
                f,
                "'{producer}' is not a Summon, and an expansion consumes a Summon's collection slot"
            ),
            Self::CollectionSlotIsNotACollection { reference, kind } => write!(
                f,
                "expansion collection '{reference}' is a {kind} slot, not a collection"
            ),
            Self::TemplateIsABoundarySummon(template) => write!(
                f,
                "expansion template '{template}' is a boundary Summon, and only a command Summon \
                 can be expanded"
            ),
            Self::TemplateIsNotASummon(template) => {
                write!(
                    f,
                    "expansion template '{template}' is not a declared Summon"
                )
            }
            Self::UndeclaredExpansion(expansion) => {
                write!(f, "no expansion site named '{expansion}' is declared")
            }
            Self::UndeclaredMemberSlot { template, slot } => write!(
                f,
                "template '{template}' declares no slot named '{slot}' to gather"
            ),
            Self::UndeclaredSuccessor(successor) => {
                write!(f, "policy successor '{successor}' is not a declared Summon")
            }
            Self::SuccessorIsAnExpansionTemplate(successor) => write!(
                f,
                "'{successor}' is an expansion template, and its activation flows through its \
                 declared expansion site rather than a policy successor"
            ),
            Self::UndeclaredPredecessor(producer) => {
                write!(f, "'{producer}' is not a declared Summon to order after")
            }
            Self::UndeclaredEntry(entry) => {
                write!(f, "entry '{entry}' is not a declared Summon")
            }
            Self::EntryIsAnExpansionTemplate(entry) => write!(
                f,
                "entry '{entry}' is an expansion template, and its activation flows through its \
                 declared expansion site rather than an entry declaration"
            ),
            Self::EntryHasIncomingEdge { entry, producer } => write!(
                f,
                "entry '{entry}' has a derived incoming edge from '{producer}' and could never activate"
            ),
            Self::TemplateHasIncomingEdge { template, producer } => write!(
                f,
                "expansion template '{template}' has a derived incoming edge from '{producer}', \
                 but its activation flows through its declared expansion site rather than a \
                 derived edge"
            ),
            Self::SilentRoot(summon) => write!(
                f,
                "'{summon}' has no derived incoming edges but is neither a declared entry nor an expansion template"
            ),
            Self::UnreachableSummon(summon) => write!(
                f,
                "'{summon}' is not reachable from any declared entry and is not an expansion template"
            ),
            Self::ChantCircle(path) => write!(
                f,
                "chant circle: dependencies cycle through {}",
                render_cycle(path)
            ),
            Self::OverlappingInputTargets { first, second } => write!(
                f,
                "input target '{second}' overlaps the target '{first}' of another input"
            ),
            Self::RouteTargetHasNoDerivedEdge { source, target } => write!(
                f,
                "route target '{target}' from '{source}' has no derived edge; add an input binding or `after` relation"
            ),
            Self::InvalidTypedControl { reason } | Self::InvalidRecurrence { reason } => {
                f.write_str(reason)
            }
            Self::ContradictoryScopes { path, declared_at } => write!(
                f,
                "'{path}' is already declared at {declared_at}; equal scopes are contradictions rather than priorities"
            ),
            Self::IncoherentRefinement {
                broad,
                broad_path,
                narrow,
                narrow_path,
            } => write!(
                f,
                "{narrow} '{narrow_path}' cannot refine {broad} '{broad_path}', which replaces the inherited content beneath it"
            ),
        }
    }
}

/// A rejection of the graph an authored Ritual describes, located at the
/// authored key that carries the offending reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphError {
    location: String,
    kind: GraphErrorKind,
}

impl GraphError {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: GraphErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    /// The authored key path that failed, such as
    /// `ritual.summon.report.input[0].from`.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &GraphErrorKind {
        &self.kind
    }
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for GraphError {}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::ViewPath;

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    #[test]
    fn errors_render_their_location_and_kind() {
        let error = GraphError::new(
            "ritual.summon.report.input[0].from",
            GraphErrorKind::UndeclaredProducer(name("builds")),
        );
        assert_eq!(error.location(), "ritual.summon.report.input[0].from");
        assert_eq!(
            error.kind(),
            &GraphErrorKind::UndeclaredProducer(name("builds"))
        );
        assert_eq!(
            error.to_string(),
            concat!(
                "ritual.summon.report.input[0].from: ",
                "no Summon, expansion site, or gather named 'builds' is declared"
            )
        );
    }

    /// Asserts every rendering in one table, so a changed message is a
    /// changed assertion rather than a silently reworded diagnostic.
    fn assert_messages(cases: &[(GraphErrorKind, &str)]) {
        for (kind, message) in cases {
            assert_eq!(&kind.to_string(), message);
        }
    }

    /// The refusal the one-way STDIO boundary adds: a stdin source that is
    /// not one immutable file value.
    #[test]
    fn a_stdin_source_of_the_wrong_kind_has_a_stable_message() {
        assert_messages(&[
            (
                GraphErrorKind::StdinSourceKind {
                    reference: SlotRef::parse("build.artifacts").unwrap(),
                    kind: SlotKind::Tree,
                },
                concat!(
                    "stdin source 'build.artifacts' is a tree; standard input ",
                    "materializes one immutable file value"
                ),
            ),
            (
                GraphErrorKind::StdinSourceKind {
                    reference: SlotRef::parse("list.items").unwrap(),
                    kind: SlotKind::Collection,
                },
                concat!(
                    "stdin source 'list.items' is a collection; standard input ",
                    "materializes one immutable file value"
                ),
            ),
        ]);
    }

    /// The two refusals boundary Summons add: a Waking-evidence edge asked of
    /// a Summon that creates no Waking, and a collection offered to a Publish
    /// that accepts one file or tree.
    #[test]
    fn every_boundary_summon_reference_has_a_stable_message() {
        assert_messages(&[
            (
                GraphErrorKind::EvidenceProducerIsNotAWaking(name("snapshot")),
                concat!(
                    "boundary Summon 'snapshot' creates no Waking and therefore ",
                    "supplies no Waking evidence"
                ),
            ),
            (
                GraphErrorKind::PublishAmbiguousOnNonPublishSummon,
                concat!(
                    "only a Publish Summon reaches 'publish_ambiguous'; this Summon ",
                    "can never route that class"
                ),
            ),
            (
                GraphErrorKind::AutomaticPublishRecovery(name("retry")),
                concat!(
                    "'publish_ambiguous' cannot route to Publish Summon 'retry': ",
                    "uncertain partial publication is diagnosed, never automatically republished"
                ),
            ),
            (
                GraphErrorKind::CollectionCannotBePublished(
                    SlotRef::parse("scenarios.population").unwrap(),
                ),
                concat!(
                    "Publish source 'scenarios.population' is a collection; safe ",
                    "Publish accepts one immutable file or tree value"
                ),
            ),
        ]);
    }

    #[test]
    fn every_unresolvable_reference_has_a_stable_message() {
        let reference = SlotRef::parse("build.artifacts").unwrap();
        assert_messages(&[
            (
                GraphErrorKind::DuplicateInputEntry {
                    declared_at: "ritual.summon.report.input[0]".to_owned(),
                },
                concat!(
                    "this input entry is identical to the one declared at ",
                    "ritual.summon.report.input[0]; each derived binding is stated exactly once"
                ),
            ),
            (
                GraphErrorKind::UndeclaredRuntime(name("agent")),
                concat!(
                    "no Runtime definition named 'agent' is declared; a Runtime is declared ",
                    "once at Ritual scope and selected by name"
                ),
            ),
            (
                GraphErrorKind::UnselectedRuntime(name("build")),
                concat!(
                    "Summon 'build' selects no Runtime and this Ritual declares no ",
                    "'default-runtime'; every executable Summon resolves to exactly one ",
                    "Runtime definition"
                ),
            ),
            (
                GraphErrorKind::EffectfulExactReuse {
                    summon: name("publish"),
                    runtime: name("net"),
                },
                concat!(
                    "Summon 'publish' declares reuse = \"exact\" and runs under Runtime 'net', ",
                    "whose declared capabilities grant external effect authority; an ",
                    "asserted-deterministic Summon cannot also be one whose running changes ",
                    "the world outside its view"
                ),
            ),
            (
                GraphErrorKind::UndeclaredProducer(name("build")),
                "no Summon, expansion site, or gather named 'build' is declared",
            ),
            (
                GraphErrorKind::UndeclaredSlot(reference.clone()),
                "producer 'build' declares no slot named 'artifacts'",
            ),
            (
                GraphErrorKind::UndeclaredProjectSlot(name("workspace")),
                "the reserved project producer exposes only 'project.capture', not 'workspace'",
            ),
            (
                GraphErrorKind::ExpansionIsNotAValueProducer(reference.clone()),
                "expansion site 'build' declares no slots; consume its gather instead",
            ),
            (
                GraphErrorKind::EvidenceProducerIsNotASummon(name("results")),
                "'results' is not a Summon, and evidence is retained per Waking",
            ),
            (
                GraphErrorKind::CollectionProducerIsNotASummon(name("results")),
                "'results' is not a Summon, and an expansion consumes a Summon's collection slot",
            ),
            (
                GraphErrorKind::CollectionSlotIsNotACollection {
                    reference: reference.clone(),
                    kind: SlotKind::Tree,
                },
                "expansion collection 'build.artifacts' is a tree slot, not a collection",
            ),
            (
                GraphErrorKind::TemplateIsNotASummon(name("runs")),
                "expansion template 'runs' is not a declared Summon",
            ),
            (
                GraphErrorKind::TemplateIsABoundarySummon(name("snapshot")),
                "expansion template 'snapshot' is a boundary Summon, and only a command Summon \
                 can be expanded",
            ),
            (
                GraphErrorKind::UndeclaredExpansion(name("runs")),
                "no expansion site named 'runs' is declared",
            ),
            (
                GraphErrorKind::UndeclaredMemberSlot {
                    template: name("run"),
                    slot: name("result"),
                },
                "template 'run' declares no slot named 'result' to gather",
            ),
        ]);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn every_graph_shape_failure_has_a_stable_message() {
        let reference = SlotRef::parse("build.artifacts").unwrap();
        assert_messages(&[
            (
                GraphErrorKind::UndeclaredSuccessor(name("report")),
                "policy successor 'report' is not a declared Summon",
            ),
            (
                GraphErrorKind::SuccessorIsAnExpansionTemplate(name("run")),
                "'run' is an expansion template, and its activation flows through its declared expansion site rather than a policy successor",
            ),
            (
                GraphErrorKind::UndeclaredPredecessor(name("build")),
                "'build' is not a declared Summon to order after",
            ),
            (
                GraphErrorKind::UndeclaredEntry(name("start")),
                "entry 'start' is not a declared Summon",
            ),
            (
                GraphErrorKind::EntryIsAnExpansionTemplate(name("run")),
                "entry 'run' is an expansion template, and its activation flows through its declared expansion site rather than an entry declaration",
            ),
            (
                GraphErrorKind::EntryHasIncomingEdge {
                    entry: name("start"),
                    producer: name("build"),
                },
                "entry 'start' has a derived incoming edge from 'build' and could never activate",
            ),
            (
                GraphErrorKind::TemplateHasIncomingEdge {
                    template: name("run"),
                    producer: name("list"),
                },
                "expansion template 'run' has a derived incoming edge from 'list', but its activation flows through its declared expansion site rather than a derived edge",
            ),
            (
                GraphErrorKind::SilentRoot(name("orphan")),
                concat!(
                    "'orphan' has no derived incoming edges but is neither a declared entry ",
                    "nor an expansion template"
                ),
            ),
            (
                GraphErrorKind::UnreachableSummon(name("island")),
                "'island' is not reachable from any declared entry and is not an expansion template",
            ),
            (
                GraphErrorKind::ChantCircle(vec![name("a"), name("b"), name("a")]),
                "chant circle: dependencies cycle through a -> b -> a",
            ),
            (
                GraphErrorKind::InputEdgeNeverActivated {
                    producer: name("build"),
                    consumer: name("report"),
                },
                "input edge 'build' -> 'report' can never activate under the producer's effective policy",
            ),
            (
                GraphErrorKind::ResolutionInputUnavailable {
                    reference: reference.clone(),
                    disposition: Disposition::ContractFailed,
                },
                "resolution input 'build.artifacts' is unavailable on 'contract_failed'; `from` requires the producer to resolve",
            ),
            (
                GraphErrorKind::EvidenceInputUnavailable {
                    reference,
                    disposition: Disposition::Resolved,
                },
                "evidence input 'build.artifacts' is unavailable on 'resolved'; `evidence-from` is only valid on execution_failed or contract_failed",
            ),
            (
                GraphErrorKind::OverlappingInputTargets {
                    first: ViewPath::new("/workspace/").unwrap(),
                    second: ViewPath::new("/workspace/report.json").unwrap(),
                },
                concat!(
                    "input target '/workspace/report.json' overlaps the target ",
                    "'/workspace/' of another input"
                ),
            ),
            (
                GraphErrorKind::RouteTargetHasNoDerivedEdge {
                    source: name("review"),
                    target: name("publish"),
                },
                "route target 'publish' from 'review' has no derived edge; add an input binding or `after` relation",
            ),
            (
                GraphErrorKind::ContradictoryScopes {
                    path: ViewPath::new("/app/src/").unwrap(),
                    declared_at: "ritual.summon.build.binding[0].path".to_owned(),
                },
                concat!(
                    "'/app/src/' is already declared at ritual.summon.build.binding[0].path; ",
                    "equal scopes are contradictions rather than priorities"
                ),
            ),
            (
                GraphErrorKind::IncoherentRefinement {
                    broad: BindingKind::Create,
                    broad_path: ViewPath::new("/app/src/").unwrap(),
                    narrow: BindingKind::Edit,
                    narrow_path: ViewPath::new("/app/src/cli/").unwrap(),
                },
                concat!(
                    "edit '/app/src/cli/' cannot refine create '/app/src/', ",
                    "which replaces the inherited content beneath it"
                ),
            ),
        ]);
    }
}

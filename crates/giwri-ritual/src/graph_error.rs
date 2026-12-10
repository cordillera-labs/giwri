//! Diagnostics for cross-construct graph validation.
//!
//! These rejections are properties of the whole `[ritual]` domain rather than
//! of one authored key, but every one of them still names the authored
//! location that carries the offending reference — an undeclared Runtime,
//! the entry list, a contradictory scope — because a graph-level
//! failure is only actionable when the author knows which line to edit.

use giwri_grammar::BindingKind;
use giwri_grammar::Name;
use giwri_grammar::ViewPath;
use std::fmt;

/// What was wrong about the graph the authored constructs describe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphErrorKind {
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
    /// Two declarations of one node of the view contradict each other. The
    /// node is the whole of the comparison: a trailing slash is inert, so
    /// `/x` and `/x/` reach this the same way two identical spellings do.
    ContradictoryScopes { path: ViewPath, declared_at: String },
    /// Two inputs of one Summon name the same node of the view, or one names
    /// a node beneath the other's. Incoming values must have disjoint
    /// targets. The message's witness is the node both describe: the
    /// narrower target, whose canonical node is the longer of the two.
    OverlappingInputTargets {
        input: usize,
        target: ViewPath,
        earlier_input: usize,
        earlier_target: ViewPath,
    },
    /// A declared node of the view equals, contains, or lies inside a cache
    /// binding's path. A cache is its own mount over the view, so it composes
    /// with nothing — another cache, a binding, an input target, or a slot
    /// that would read a value out of it.
    OverlappingCacheScope { path: ViewPath, cache: ViewPath },
    /// A narrower scope cannot refine the broader one it sits inside.
    IncoherentRefinement {
        broad: BindingKind,
        broad_path: ViewPath,
        narrow: BindingKind,
        narrow_path: ViewPath,
    },
}

impl fmt::Display for GraphErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            Self::ContradictoryScopes { path, declared_at } => write!(
                f,
                "'{path}' is already declared at {declared_at}; equal scopes are contradictions rather than priorities"
            ),
            Self::OverlappingInputTargets {
                input,
                target,
                earlier_input,
                earlier_target,
            } => {
                // One target contains the other, so the longer node is the
                // narrower one: the node both describe.
                let witness = if target.as_node().len() >= earlier_target.as_node().len() {
                    target.as_node()
                } else {
                    earlier_target.as_node()
                };
                write!(
                    f,
                    "input[{input}] target {target} overlaps input[{earlier_input}] target {earlier_target} at {witness}; the inputs of one Summon must have disjoint targets"
                )
            }
            Self::OverlappingCacheScope { path, cache } => write!(
                f,
                "'{path}' overlaps the cache binding at '{cache}'; a cache is its own mount, and nothing else in the view may equal, contain, or lie inside it"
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

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    #[test]
    fn errors_render_their_location_and_kind() {
        let error = GraphError::new(
            "ritual.summon.build.runtime",
            GraphErrorKind::UndeclaredRuntime(name("agent")),
        );
        assert_eq!(error.location(), "ritual.summon.build.runtime");
        assert_eq!(
            error.kind(),
            &GraphErrorKind::UndeclaredRuntime(name("agent"))
        );
        assert!(
            error
                .to_string()
                .starts_with("ritual.summon.build.runtime: no Runtime definition named 'agent'")
        );
    }

    /// Asserts every rendering in one table, so a changed message is a
    /// changed assertion rather than a silently reworded diagnostic.
    #[test]
    fn every_graph_failure_has_a_stable_message() {
        let cases = [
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
                GraphErrorKind::OverlappingInputTargets {
                    input: 1,
                    target: ViewPath::new("/in/a/").unwrap(),
                    earlier_input: 0,
                    earlier_target: ViewPath::new("/in/a").unwrap(),
                },
                concat!(
                    "input[1] target /in/a/ overlaps input[0] target /in/a at /in/a; ",
                    "the inputs of one Summon must have disjoint targets"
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
            (
                GraphErrorKind::OverlappingCacheScope {
                    path: ViewPath::new("/c/inner").unwrap(),
                    cache: ViewPath::new("/c").unwrap(),
                },
                concat!(
                    "'/c/inner' overlaps the cache binding at '/c'; a cache is its own ",
                    "mount, and nothing else in the view may equal, contain, or lie inside it"
                ),
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }
}

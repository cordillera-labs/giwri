//! How two declared path scopes of one execution view relate, and which
//! refinements the settled scope algebra permits.
//!
//! Every scope is one node and everything beneath it, so the relation between
//! two of them is pure segment-prefix containment over the nodes they name —
//! there is no file-versus-directory case to weigh, and the trailing slash an
//! author may have written is not consulted.
//!
//! Views compose by specificity rather than by a global mode priority: a
//! more-specific scope may refine a less-specific one when their origin and
//! lifecycle semantics stay coherent. Equal scopes compose only where the
//! algebra defines a join: inherited `read` plus private writable `edit`
//! becomes one effective `edit`; incompatible equal scopes remain
//! contradictory. A writable-from-fresh ancestor cannot host an `edit`
//! descendant that depends on inherited content the ancestor removed.

use crate::ritual::BindingKind;
use crate::scope::{CapturePattern, ViewPath};

/// How one declared scope sits relative to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Containment {
    /// Both declarations address the same node of the view.
    Equal,
    /// The first scope sits above the second in the view tree.
    Contains,
    /// The second scope sits above the first in the view tree.
    ContainedBy,
}

/// Whether `outer` sits strictly above `inner`, on a segment boundary.
///
/// The root is the one node whose canonical spelling is its own separator, so
/// its prefix is the empty string rather than `/`.
fn contains(outer: &str, inner: &str) -> bool {
    let outer = outer.strip_suffix('/').unwrap_or(outer);
    inner.starts_with(&format!("{outer}/"))
}

/// The one containment relation, over the canonical nodes of whichever
/// coordinate system the caller addresses.
fn related(first: &str, second: &str) -> Option<Containment> {
    if first == second {
        return Some(Containment::Equal);
    }
    if contains(first, second) {
        return Some(Containment::Contains);
    }
    if contains(second, first) {
        return Some(Containment::ContainedBy);
    }
    None
}

/// Reports how two declared scopes overlap, or `None` when they are disjoint.
#[must_use]
pub fn containment(first: &ViewPath, second: &ViewPath) -> Option<Containment> {
    related(first.as_node(), second.as_node())
}

/// Reports how two Capture boundary entries overlap, or `None` when they are
/// disjoint.
///
/// Capture entries address project-relative content rather than an execution
/// view, but they are the same scope model and are related by exactly the same
/// segment-boundary containment as [`containment`].
#[must_use]
pub fn capture_containment(first: &CapturePattern, second: &CapturePattern) -> Option<Containment> {
    related(first.path().as_str(), second.path().as_str())
}

/// Whether `scope` covers `pattern` — equals it, or sits above it.
///
/// This is the asymmetric half of [`capture_containment`], and the direction is
/// the whole content of it: a scope covers what it equals and what sits beneath
/// it, and nothing above it.
pub(crate) fn covers(scope: &CapturePattern, pattern: &CapturePattern) -> bool {
    matches!(
        capture_containment(scope, pattern),
        Some(Containment::Equal | Containment::Contains)
    )
}

/// The effective binding kind when two declarations name exactly one scope.
///
/// Equal-scope `read` plus `edit` is not precedence: the inherited content
/// supplied by `read` and the private mutation authority supplied by `edit`
/// describe one coherent editable execution-view scope. No other mixed-mode
/// equal-scope join is defined in V1.
#[must_use]
pub const fn equal_scope_join(left: BindingKind, right: BindingKind) -> Option<BindingKind> {
    match (left, right) {
        (BindingKind::Read, BindingKind::Edit) | (BindingKind::Edit, BindingKind::Read) => {
            Some(BindingKind::Edit)
        }
        _ => None,
    }
}

/// Whether `narrow` may refine the broader scope it sits inside.
///
/// Only the two settled incoherent ancestries are rejected: `edit` begins from
/// inherited content, and a `create` or `scratch` ancestor replaces exactly
/// that inherited content with a fresh namespace.
#[must_use]
pub const fn refines(broad: BindingKind, narrow: BindingKind) -> bool {
    !matches!(
        (broad, narrow),
        (
            BindingKind::Create | BindingKind::Scratch,
            BindingKind::Edit
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(value: &str) -> ViewPath {
        ViewPath::new(value).unwrap()
    }

    #[test]
    fn a_recursive_directory_contains_every_descendant_scope() {
        assert_eq!(
            containment(&path("/app/"), &path("/app/src/main.rs")),
            Some(Containment::Contains)
        );
        assert_eq!(
            containment(&path("/app/src/"), &path("/app/")),
            Some(Containment::ContainedBy)
        );
        assert_eq!(
            containment(&path("/"), &path("/app/")),
            Some(Containment::Contains),
            "the view root contains every declared scope"
        );
    }

    #[test]
    fn an_unslashed_scope_contains_its_descendants_exactly_as_a_slashed_one_does() {
        assert_eq!(
            containment(&path("/app"), &path("/app/src")),
            Some(Containment::Contains),
            "the trailing slash is not what makes a scope hold descendants"
        );
        assert_eq!(
            containment(&path("/app/src"), &path("/app")),
            Some(Containment::ContainedBy)
        );
    }

    #[test]
    fn disjoint_scopes_do_not_overlap() {
        assert_eq!(containment(&path("/app/"), &path("/apple/")), None);
        assert_eq!(
            containment(&path("/app"), &path("/appliance")),
            None,
            "containment is settled on segment boundaries, not text prefixes"
        );
        assert_eq!(containment(&path("/a/b"), &path("/a/c")), None);
    }

    #[test]
    fn the_same_node_is_equal_whichever_way_it_is_spelled() {
        assert_eq!(
            containment(&path("/app/"), &path("/app/")),
            Some(Containment::Equal)
        );
        assert_eq!(
            containment(&path("/app"), &path("/app/")),
            Some(Containment::Equal),
            "the trailing slash is inert, so both spellings name one node"
        );
    }

    #[test]
    fn capture_entries_are_related_by_the_same_containment_as_view_paths() {
        fn pattern(value: &str) -> CapturePattern {
            CapturePattern::new(value).unwrap()
        }

        assert_eq!(
            capture_containment(&pattern("src/"), &pattern("src/generated/")),
            Some(Containment::Contains)
        );
        assert_eq!(
            capture_containment(&pattern("src/lib.rs"), &pattern("src/")),
            Some(Containment::ContainedBy)
        );
        assert_eq!(
            capture_containment(&pattern("src/"), &pattern("src")),
            Some(Containment::Equal),
            "the trailing slash is inert here too"
        );
        assert_eq!(
            capture_containment(&pattern("src/"), &pattern("srcery/")),
            None,
            "containment is settled on segment boundaries, not text prefixes"
        );
    }

    #[test]
    fn equal_read_and_edit_scopes_join_to_one_editable_scope() {
        assert_eq!(
            equal_scope_join(BindingKind::Read, BindingKind::Edit),
            Some(BindingKind::Edit)
        );
        assert_eq!(
            equal_scope_join(BindingKind::Edit, BindingKind::Read),
            Some(BindingKind::Edit)
        );
        assert_eq!(
            equal_scope_join(BindingKind::Edit, BindingKind::Create),
            None
        );
        assert_eq!(equal_scope_join(BindingKind::Read, BindingKind::Read), None);
    }

    #[test]
    fn only_an_edit_inside_a_fresh_namespace_is_an_incoherent_refinement() {
        assert!(!refines(BindingKind::Create, BindingKind::Edit));
        assert!(!refines(BindingKind::Scratch, BindingKind::Edit));

        for (broad, narrow) in [
            (BindingKind::Read, BindingKind::Edit),
            (BindingKind::Read, BindingKind::Create),
            (BindingKind::Read, BindingKind::Scratch),
            (BindingKind::Edit, BindingKind::Read),
            (BindingKind::Edit, BindingKind::Create),
            (BindingKind::Edit, BindingKind::Scratch),
            (BindingKind::Create, BindingKind::Scratch),
            (BindingKind::Scratch, BindingKind::Create),
            (BindingKind::Read, BindingKind::Read),
        ] {
            assert!(refines(broad, narrow), "{narrow} inside {broad} is settled");
        }
    }
}

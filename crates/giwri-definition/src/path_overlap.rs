//! How two declared path scopes of one execution view relate, and which
//! refinements the settled scope algebra permits.
//!
//! Views compose by specificity rather than by a global mode priority: a
//! more-specific scope may refine a less-specific one when their origin and
//! lifecycle semantics stay coherent, contradictory equal scopes are invalid,
//! and a writable-from-fresh ancestor cannot host an `edit` descendant that
//! depends on inherited content the ancestor removed.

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

/// The path body without its scope-marking trailing slash, so that a file and
/// a directory declaration of the same path are recognized as one node.
fn body(path: &ViewPath) -> &str {
    let text = path.as_str();
    text.strip_suffix('/').unwrap_or(text)
}

/// Whether `outer` sits strictly above `inner`, on a segment boundary.
///
/// The declared scope of `outer` is deliberately not consulted: a file scope
/// that sits above another declared path is an overlap rather than a disjoint
/// pair, because the same node would have to be both one exact file and the
/// directory holding that descendant. The scope algebra rejects that; leaving
/// it out of the overlap relation would silently accept it instead.
fn contains(outer: &str, inner: &str) -> bool {
    inner.starts_with(&format!("{outer}/"))
}

/// The one containment relation, over the scope-stripped path bodies of
/// whichever coordinate system the caller addresses.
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
    related(body(first), body(second))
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

/// Whether `narrow` may refine the broader scope it sits inside.
///
/// Only the two settled incoherent ancestries are rejected: `edit` begins from
/// inherited content, and a `output` or `scratch` ancestor replaces exactly
/// that inherited content with a fresh namespace.
#[must_use]
pub const fn refines(broad: BindingKind, narrow: BindingKind) -> bool {
    !matches!(
        (broad, narrow),
        (
            BindingKind::Output | BindingKind::Scratch,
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
    fn a_file_scope_sitting_above_another_path_still_overlaps_it() {
        assert_eq!(
            containment(&path("/app"), &path("/app/src")),
            Some(Containment::Contains),
            "the same node cannot be both one exact file and a directory"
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
    fn the_same_node_is_equal_whichever_scope_marker_is_authored() {
        assert_eq!(
            containment(&path("/app/"), &path("/app/")),
            Some(Containment::Equal)
        );
        assert_eq!(
            containment(&path("/app"), &path("/app/")),
            Some(Containment::Equal),
            "one node cannot be both a file and a directory"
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
            "the trailing slash marks scope, not a different node"
        );
        assert_eq!(
            capture_containment(&pattern("src/"), &pattern("srcery/")),
            None,
            "containment is settled on segment boundaries, not text prefixes"
        );
    }

    #[test]
    fn only_an_edit_inside_a_fresh_namespace_is_an_incoherent_refinement() {
        assert!(!refines(BindingKind::Output, BindingKind::Edit));
        assert!(!refines(BindingKind::Scratch, BindingKind::Edit));

        for (broad, narrow) in [
            (BindingKind::Read, BindingKind::Edit),
            (BindingKind::Read, BindingKind::Output),
            (BindingKind::Read, BindingKind::Scratch),
            (BindingKind::Edit, BindingKind::Read),
            (BindingKind::Edit, BindingKind::Output),
            (BindingKind::Edit, BindingKind::Scratch),
            (BindingKind::Output, BindingKind::Scratch),
            (BindingKind::Scratch, BindingKind::Output),
            (BindingKind::Read, BindingKind::Read),
        ] {
            assert!(refines(broad, narrow), "{narrow} inside {broad} is settled");
        }
    }
}

use super::*;
use giwri_domain::{ContentDigest, DigestDomain};
use std::fs;
use tempfile::TempDir;

/// The anchor decision, pinned as a value rather than as a side effect: a
/// relative destination is resolved from the working directory and records
/// exactly the path the caller spelled, and an absolute one is resolved
/// from `/`, which is the anchor rather than a node the walk creates.
#[test]
fn the_anchor_is_the_working_directory_or_the_root_and_evidence_stays_verbatim() {
    let (relative, skipped) = anchor_for(Path::new("out/deep")).expect("the anchor opens");
    assert_eq!(skipped, 0, "a relative destination skips no ancestor");
    // The working-directory anchor is a held descriptor like every other,
    // so it is identified by what it lists rather than by a marker: the
    // entries of `.` at the moment the anchor was opened.
    assert!(format!("{relative:?}").contains("held descriptor"));
    let mut listed = relative
        .entry_names()
        .expect("the working-directory anchor lists")
        .into_iter()
        .collect::<Vec<_>>();
    listed.sort_unstable();
    let mut expected = fs::read_dir(".")
        .expect("the working directory reads")
        .map(|entry| entry.expect("an entry").file_name())
        .collect::<Vec<_>>();
    expected.sort_unstable();
    assert_eq!(listed, expected, "the anchor is the working directory");

    let ancestors = required_directories(Path::new("out/deep"));
    let plan = [
        PlannedEntry {
            path: PathBuf::from("leaf"),
            node: PlannedNode::Directory,
        },
        PlannedEntry {
            path: PathBuf::from("leaf/inner"),
            node: PlannedNode::Symlink {
                target: ContentDigest::compute(DigestDomain::FileContent, b"t"),
            },
        },
    ];
    let steps = plan_steps(Path::new("out/deep"), &ancestors, &plan);
    assert_eq!(
        steps
            .iter()
            .map(|step| step.recorded.clone())
            .collect::<Vec<_>>(),
        [
            PathBuf::from("out"),
            PathBuf::from("out/deep"),
            PathBuf::from("out/deep/leaf"),
            PathBuf::from("out/deep/leaf/inner"),
        ],
        "every recorded path is the caller's own spelling"
    );
    assert_eq!(
        steps
            .iter()
            .map(|step| step.name.clone())
            .collect::<Vec<_>>(),
        ["out", "deep", "leaf", "inner"],
        "while resolution is one component at a time"
    );
    assert_eq!(
        steps.iter().map(|step| step.parent).collect::<Vec<_>>(),
        [None, Some(0), Some(1), Some(2)]
    );

    let (absolute, skipped) = anchor_for(Path::new("/a/b")).expect("the anchor opens");
    assert_eq!(skipped, 1, "the root ancestor is the anchor, not a step");
    assert!(format!("{absolute:?}").contains("held descriptor"));
    let ancestors = required_directories(Path::new("/a/b"));
    let steps = plan_steps(Path::new("/a/b"), &ancestors, &[]);
    assert_eq!(
        steps
            .iter()
            .map(|step| step.recorded.clone())
            .collect::<Vec<_>>(),
        [PathBuf::from("/a"), PathBuf::from("/a/b")],
        "and `/` names no component to descend"
    );
    assert_eq!(final_component(Path::new("")), None);
    assert_eq!(final_component(Path::new("/")), None);
    assert_eq!(final_component(Path::new("..")), Some("..".into()));
}
/// The destination's own pre-state comes out of the same descent that
/// inspected everything else — including the two edges: an anchor that *is*
/// the destination, and a destination the walk never reached because
/// something above it obstructed the descent.
#[test]
fn the_destination_pre_state_is_read_out_of_the_descent_that_found_it() {
    let workspace = TempDir::new().expect("a temporary workspace");
    let anchor = Directory::open(workspace.path()).expect("the anchor opens");

    let empty = Descent {
        open: Vec::new(),
        presence: Vec::new(),
        found: Vec::new(),
    };
    assert_eq!(
        destination_state(&anchor, &empty, 0).expect("the anchor answers for itself"),
        NodeState::Directory,
        "a destination that is its own anchor is asked of the anchor"
    );

    let unreached = Descent {
        open: vec![None],
        presence: vec![Presence::Obstructed],
        found: vec![None],
    };
    assert_eq!(
        destination_state(&anchor, &unreached, 1).expect("answers"),
        NodeState::Absent,
        "a name that does not resolve names nothing that could be overwritten"
    );
}
#[test]
fn a_relative_destination_names_only_real_directories() {
    assert_eq!(
        required_directories(Path::new("out/deep")),
        [PathBuf::from("out"), PathBuf::from("out/deep")],
        "the empty tail of a relative path's ancestors names nothing"
    );
    assert_eq!(
        required_directories(Path::new("/a/b")),
        [
            PathBuf::from("/"),
            PathBuf::from("/a"),
            PathBuf::from("/a/b")
        ]
    );
}

//! The unwind's proof that a created ancestor is still the one it created.
//!
//! These drive [`Ancestry::unwind`] directly rather than through a whole
//! publication, because what is being pinned is a race: the state the unwind
//! has to distinguish is one no ordinary Publish can be persuaded to produce,
//! since producing it means another process acting between two syscalls of
//! this one.
use super::*;
use std::ffi::OsString;
use std::fs;
use tempfile::TempDir;

/// One created ancestor, held open exactly as the descent holds it.
fn ancestry(root: &TempDir, name: &str) -> Ancestry {
    let anchor = Directory::open(root.path()).expect("the anchor opens");
    anchor
        .create_directory(OsStr::new(name))
        .expect("the ancestor is created");
    let made = anchor.descend(OsStr::new(name)).expect("and held open");
    Ancestry {
        anchor,
        steps: vec![Step {
            recorded: PathBuf::from(name),
            name: OsString::from(name),
            parent: None,
            node: PlannedNode::Directory,
        }],
        open: vec![Some(made)],
        created: vec![0],
        deepest: Some(0),
    }
}

/// Undisturbed, the ancestor this attempt made goes away again.
#[test]
fn a_created_ancestor_is_removed() {
    let root = TempDir::new().expect("a temporary root");
    let ancestry = ancestry(&root, "made");

    assert!(
        ancestry.unwind(&HostMutations).is_empty(),
        "nothing was refused"
    );
    assert!(
        !root.path().join("made").exists(),
        "and the directory this attempt created is gone"
    );
}

/// A replacement standing under the name is left exactly where it is.
#[test]
fn a_replaced_ancestor_is_left_standing_and_reported() {
    let root = TempDir::new().expect("a temporary root");
    let ancestry = ancestry(&root, "made");
    // A directory that existed alongside the one this attempt created, so
    // the two are two objects however the allocator would have reused an
    // inode freed between a removal and a creation.
    fs::create_dir(root.path().join("theirs")).expect("the racer's own directory");
    fs::rename(root.path().join("made"), root.path().join("taken")).expect("the racer moves");
    fs::rename(root.path().join("theirs"), root.path().join("made")).expect("and replaces");

    let refused = ancestry.unwind(&HostMutations);

    assert_eq!(refused.len(), 1, "the one ancestor was refused");
    assert_eq!(refused[0].path(), PathBuf::from("made"));
    let message = refused[0].message();
    assert!(
        message.contains("a concurrent writer replaced it"),
        "and the refusal says why: {message}"
    );
    assert!(
        root.path().join("made").is_dir(),
        "the replacement is still standing rather than deleted as this attempt's own"
    );
}

/// A name something else already emptied is reported, not re-removed.
#[test]
fn an_ancestor_already_gone_is_reported() {
    let root = TempDir::new().expect("a temporary root");
    let ancestry = ancestry(&root, "made");
    fs::remove_dir(root.path().join("made")).expect("the racer removes it first");

    let refused = ancestry.unwind(&HostMutations);

    assert_eq!(refused.len(), 1);
    let message = refused[0].message();
    assert!(
        message.contains("already removed it"),
        "the refusal says the name holds nothing: {message}"
    );
}

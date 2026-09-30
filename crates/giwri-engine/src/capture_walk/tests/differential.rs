use super::*;

/// The final CAS tree is a function of the final filesystem state, not the
/// sequence of prior captures. An incremental store may retain superseded
/// immutable values, but its current root must match a clean capture exactly.
#[test]
fn incremental_capture_converges_with_a_clean_capture_of_the_same_final_tree() {
    const CAPTURE: &str = concat!(
        "[capture]\ninclude = [\"README.md\", \"link\", \"notes/\", ",
        "\"run.sh\", \"src/\", \"target/\"]\n"
    );

    let incremental_store = store();
    let incremental_root = project();

    let initial = digest_of(&incremental_store, incremental_root.path(), CAPTURE);
    let initial_tree = incremental_store
        .load_tree(&initial)
        .expect("the initial tree loads");
    let old_readme = initial_tree
        .lookup("README.md")
        .expect("the initial README is captured")
        .child()
        .to_owned();
    let unchanged_src = initial_tree
        .lookup("src")
        .expect("the initial src subtree is captured")
        .child()
        .to_owned();

    write(
        incremental_root.path(),
        "README.md",
        b"updated after the initial capture\n",
    );
    write(
        incremental_root.path(),
        "notes/observation.txt",
        b"new in the final state\n",
    );
    let incremental_final = digest_of(&incremental_store, incremental_root.path(), CAPTURE);
    let incremental_tree = incremental_store
        .load_tree(&incremental_final)
        .expect("the incrementally captured final tree loads");

    let clean_store = store();
    let clean_root = project();
    write(
        clean_root.path(),
        "README.md",
        b"updated after the initial capture\n",
    );
    write(
        clean_root.path(),
        "notes/observation.txt",
        b"new in the final state\n",
    );
    let clean_final = digest_of(&clean_store, clean_root.path(), CAPTURE);
    let clean_tree = clean_store
        .load_tree(&clean_final)
        .expect("the cleanly captured final tree loads");

    assert_ne!(initial, incremental_final, "the observed state changed");
    assert_eq!(incremental_final, clean_final);
    assert_eq!(incremental_tree, clean_tree);
    let notes = incremental_tree
        .lookup("notes")
        .expect("the final tree includes the newly granted notes directory");
    assert_eq!(notes.kind(), TreeEntryKind::Directory);
    let notes_tree = incremental_store
        .load_tree(notes.child())
        .expect("the notes subtree loads");
    let observation = notes_tree
        .lookup("observation.txt")
        .expect("the final tree includes the new observation");
    assert_eq!(
        incremental_store
            .load(observation.child())
            .expect("the new note loads"),
        b"new in the final state\n"
    );
    assert_eq!(
        incremental_tree
            .lookup("src")
            .expect("src remains present")
            .child(),
        &unchanged_src,
        "the unchanged subtree retains its identity across the incremental capture"
    );
    assert!(
        incremental_store
            .contains(&old_readme)
            .expect("the incremental store can inspect the prior leaf")
    );
    assert!(
        !clean_store
            .contains(&old_readme)
            .expect("the clean store can inspect the prior leaf")
    );
}

//! Explicit Capture and Publish Summons on the 0.6 surface, run through a
//! real `invoke`, checked by the payload, by the project's own filesystem,
//! by the recorded crossing facts, and by a cold resume that finds the
//! settled branch has no work (`docs/boundary-summon-semantics.md` §§4–6).

use super::super::tests::project;
use super::delivery_tests::input_set;
use super::tests::{attempted, awaken, leaves, resume};
use giwri_domain::RecordKind;
use giwri_engine::{AdmittedInput, BoundaryFailure, CaptureRecord, PublishAttempt};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry};
use std::fs;
use std::path::Path;
use std::sync::Arc;

/// Every recorded body of one family, decoded.
fn recorded<T>(root: &Path, kind: RecordKind, decode: impl Fn(&[u8]) -> T) -> Vec<T> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    registry
        .enumerate(Some(kind))
        .unwrap()
        .into_iter()
        .map(|entry| decode(&content.load(&entry.digest()).unwrap()))
        .collect()
}

fn created(payload: &super::super::AwakenPayload, summon: &str) -> Option<usize> {
    payload
        .visits
        .iter()
        .find(|visit| visit.summon == summon)
        .and_then(|visit| visit.created)
}

/// A Capture whose tree a command reads, two Publishes (of the command's
/// file and of the Capture's tree), and consumers of the Capture's
/// disposition and of each Publish's.
pub(super) const CROSSINGS: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "crossings"
entries = ["observe"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.observe]
capture = { source = "incoming/" }
slots.tree = { kind = "tree" }
[ritual.summon.checked]
command = ["sh", "-c", "grep -q resolved in/d.json"]
input = [{ from = "observe.disposition", target = "/in/d.json", access = "read" }]
[ritual.summon.build]
command = ["sh", "-c", "cp in/tree/note out/built"]
input = [{ from = "observe.tree", target = "/in/tree", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.built = { path = "/out/built", kind = "file" }
[ritual.summon.release]
publish = { from = "build.built", destination = "released/built" }
[ritual.summon.mirror]
publish = { from = "observe.tree", destination = "released/mirror/" }
[ritual.summon.announce]
command = ["true"]
when = { producer = "release", disposition = "resolved" }
[ritual.summon.diagnose]
command = ["true"]
when = { producer = "release", disposition = "execution_failed" }
[ritual.summon.review]
command = ["true"]
when = { producer = "mirror", disposition = "publish_ambiguous" }
"#
);

pub(super) fn prepared() -> super::super::tests::Project {
    let project = project();
    fs::create_dir(project.path().join("incoming")).unwrap();
    fs::write(project.path().join("incoming/note"), b"observed\n").unwrap();
    fs::create_dir(project.path().join("released")).unwrap();
    project
}

#[test]
fn a_capture_feeds_consumers_and_publishes_create_their_destinations() {
    let project = prepared();
    let (payload, sound) = awaken(project.path(), CROSSINGS).expect("the crossings run");
    assert!(sound, "{payload:?}");
    for summon in [
        "observe", "checked", "build", "release", "mirror", "announce",
    ] {
        assert_eq!(attempted(&payload, summon), ["resolved"], "{summon}");
    }
    assert_eq!(attempted(&payload, "diagnose"), Vec::<String>::new());
    assert_eq!(attempted(&payload, "review"), Vec::<String>::new());
    let observe = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "observe")
        .unwrap();
    assert!(!observe.attempted, "a boundary crossing runs no Waking");
    assert_eq!(created(&payload, "observe"), Some(0));
    assert_eq!(created(&payload, "release"), Some(1));
    assert_eq!(
        fs::read(project.path().join("released/built")).unwrap(),
        b"observed\n"
    );
    assert_eq!(
        fs::read(project.path().join("released/mirror/note")).unwrap(),
        b"observed\n"
    );

    // The Capture is its own resolution fact, caused by its Activation, and
    // the Publish pins the value it published as its one position.
    let captures = recorded(project.path(), RecordKind::Capture, |bytes| {
        CaptureRecord::decode(bytes).unwrap()
    });
    assert_eq!(
        captures.len(),
        2,
        "the admission Capture and the explicit one"
    );
    assert_eq!(
        recorded(project.path(), RecordKind::PublishAttempt, |bytes| {
            PublishAttempt::decode(bytes).unwrap()
        })
        .len(),
        2
    );
    let pinned = input_set(project.path(), "release");
    assert!(matches!(
        pinned.admission().unwrap(),
        [AdmittedInput::Value { .. }]
    ));

    let (resumed, _) = resume(project.path()).expect("the crossings are settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
    assert_eq!(leaves(&resumed), leaves(&payload));
}

/// §6: a collision established before mutation is `execution_failed` with
/// the destination unchanged; a Capture that cannot observe, or whose slot
/// is not a tree, fails the same way; each records its `BoundaryFailure`.
#[test]
fn refused_crossings_fail_recorded_and_leave_the_destination_alone() {
    let project = prepared();
    fs::write(project.path().join("released/built"), b"mine\n").unwrap();
    let text = CROSSINGS.replace(
        "[ritual.summon.announce]",
        "[ritual.summon.missing]\ncapture = { source = \"elsewhere/\" }\nwhen = { producer = \"observe\", disposition = \"resolved\" }\nslots.tree = { kind = \"tree\" }\n\
         [ritual.summon.filed]\ncapture = { source = \"incoming/note\" }\nwhen = { producer = \"observe\", disposition = \"resolved\" }\nslots.note = { kind = \"file\" }\n\
         [ritual.summon.announce]",
    );
    let (payload, sound) = awaken(project.path(), &text).expect("the refusals are outcomes");
    assert!(!sound);
    assert_eq!(attempted(&payload, "release"), ["execution_failed"]);
    assert_eq!(attempted(&payload, "missing"), ["execution_failed"]);
    assert_eq!(attempted(&payload, "filed"), ["execution_failed"]);
    assert_eq!(attempted(&payload, "diagnose"), ["resolved"]);
    assert_eq!(attempted(&payload, "announce"), Vec::<String>::new());
    let diagnostic = |summon: &str| {
        payload
            .visits
            .iter()
            .find(|visit| visit.summon == summon)
            .and_then(|visit| visit.diagnostic.clone())
            .unwrap_or_default()
    };
    assert!(
        diagnostic("filed").contains("produces a tree"),
        "{payload:?}"
    );
    assert_eq!(
        fs::read(project.path().join("released/built")).unwrap(),
        b"mine\n",
        "the destination is exactly as its owner left it"
    );
    let failures = recorded(project.path(), RecordKind::BoundaryFailure, |bytes| {
        BoundaryFailure::decode(bytes).unwrap()
    });
    assert_eq!(failures.len(), 3, "{failures:?}");

    let (resumed, _) = resume(project.path()).expect("the refusals are settled");
    assert_eq!(leaves(&resumed), leaves(&payload));
}

/// §6: a Publish stopped after creation began is `publish_ambiguous`; its
/// consumer runs, and nothing publishes again.
#[test]
fn a_publish_stopped_mid_creation_is_ambiguous_and_never_replayed() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = prepared();
    let sealed = project.path().join("released");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).unwrap();
    let ran = awaken(project.path(), CROSSINGS);
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).unwrap();
    let (payload, _) = ran.expect("an ambiguous Publish is an outcome");
    assert_eq!(attempted(&payload, "mirror"), ["publish_ambiguous"]);
    assert_eq!(attempted(&payload, "review"), ["resolved"]);
    assert_eq!(
        recorded(project.path(), RecordKind::PublishAttempt, |bytes| {
            PublishAttempt::decode(bytes).unwrap()
        })
        .len(),
        2,
        "one attempt per Publish, and no second one"
    );

    let (resumed, _) = resume(project.path()).expect("the ambiguous Publish is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
    assert_eq!(leaves(&resumed), leaves(&payload));
}

/// A command edits the captured project and the result is merged back. The
/// edit waits for `go`, so a test can change the project meanwhile.
const MERGE_BACK: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "merge-back"
entries = ["edit"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.edit]
command = ["sh", "-c", "set -e; cp -R in/project out/work; chmod -R u+w out/work; printf 'theirs\\n' > out/work/incoming/note; __MEANWHILE__"]
input = [{ from = "project.capture", target = "/in/project", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.work = { path = "/out/work", kind = "tree" }
[ritual.summon.deliver]
publish = { from = "edit.work", destination = ".", mode = "merge", base = "project.capture" }
[ritual.summon.announce]
command = ["true"]
when = { producer = "deliver", disposition = "resolved" }
[ritual.summon.reconcile]
command = ["true"]
when = { producer = "deliver", disposition = "publish_conflict" }
"#
);

/// A Publish Summon merges a result into the project's own root: the edited
/// file is replaced, and an edit made elsewhere during the run stands.
#[test]
fn a_publish_merges_a_result_into_the_project_root() {
    let project = prepared();
    let root = project.path().display().to_string();
    let text = MERGE_BACK.replace(
        "__MEANWHILE__",
        &format!("printf 'mine\\\\n' > {root}/released/mine"),
    );
    let (payload, sound) = awaken(project.path(), &text).expect("the merge runs");
    assert!(sound, "{payload:?}");
    assert_eq!(attempted(&payload, "deliver"), ["resolved"]);
    assert_eq!(attempted(&payload, "announce"), ["resolved"]);
    assert_eq!(attempted(&payload, "reconcile"), Vec::<String>::new());
    let read = |path: &str| fs::read_to_string(project.path().join(path)).unwrap();
    assert_eq!(read("incoming/note"), "theirs\n");
    assert_eq!(read("released/mine"), "mine\n");
    assert!(project.path().join(".giwri").is_dir());
}

/// When the project changed the same file meanwhile, the Publish settles
/// `publish_conflict`, changes nothing, and admits the consumer that names it.
#[test]
fn a_conflicting_merge_changes_nothing_and_admits_its_consumer() {
    let project = prepared();
    let root = project.path().display().to_string();
    let text = MERGE_BACK.replace(
        "__MEANWHILE__",
        &format!("printf 'mine\\\\n' > {root}/incoming/note"),
    );
    let (payload, _) = awaken(project.path(), &text).expect("the merge runs");
    assert_eq!(attempted(&payload, "deliver"), ["publish_conflict"]);
    let (_, shown, _) =
        super::verdict_tests::giwri(project.path(), &["show", "--latest", "deliver"]);
    let shown = String::from_utf8(shown).unwrap();
    assert!(
        shown.starts_with("deliver  publish_conflict\n\n  conflicted: 1 path"),
        "the refusal is its detail: {shown}"
    );
    assert_eq!(attempted(&payload, "announce"), Vec::<String>::new());
    assert_eq!(attempted(&payload, "reconcile"), ["resolved"]);
    assert_eq!(
        fs::read(project.path().join("incoming/note")).unwrap(),
        b"mine\n"
    );
    let failures = recorded(project.path(), RecordKind::BoundaryFailure, |bytes| {
        giwri_engine::BoundaryFailure::decode(bytes).unwrap()
    });
    assert_eq!(
        failures.len(),
        1,
        "the conflict is recorded with its reason"
    );
}

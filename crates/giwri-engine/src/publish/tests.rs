use super::*;
use crate::attribution_fixture::fixture_project;
use crate::capture::capture;
use crate::capture_walk::preserve_root;
use crate::execution_view::aliases_beneath;
use crate::publish_mutation::{PUBLISHER, Publisher, REFUSED_GROUP};
use giwri_domain::{
    ClockQuality, Interface, InvocationCause, ObservationTimestamp, PrincipalCandidates, RecordId,
    RecordKind, TreeEntry, TreeRecord,
};
use giwri_grammar::ProjectConfig;
use giwri_store::AssumedDurable;
use giwri_store::{
    DurabilityObservation, MemoryObjectStore, MemoryRecordRegistry, RecordingDurability,
    RegistryFailPoint, verify,
};
use posix::unistd::{getegid, geteuid};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::ffi::OsStringExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::sync::Arc;
use tempfile::TempDir;

type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

fn store() -> Store {
    ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
}

fn authority() -> AuthorityContext {
    AuthorityContext::new(
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        PrincipalCandidates::none().select(),
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
        fixture_project(),
    )
}

fn config() -> ProjectConfig {
    ProjectConfig::parse(concat!(
            giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = [\"README.md\", \"absolute\", \"dangling\", \"relative\", \"run.sh\", \"src\"]\n"
        ))
            .expect("the fixture configuration parses")
}

/// A small project exercising every entry kind the frozen tree vocabulary
/// admits: an ordinary file, an executable file, a nested directory, and
/// three symlinks — relative, absolute, and dangling.
fn project() -> TempDir {
    let root = TempDir::new().expect("a temporary root");
    let at = |name: &str| root.path().join(name);
    fs::write(at("README.md"), b"readme\n").expect("the fixture is written");
    fs::create_dir(at("src")).expect("the fixture directory");
    fs::write(at("src/lib.rs"), b"pub fn main() {}\n").expect("the fixture is written");
    fs::write(at("run.sh"), b"#!/bin/sh\necho hello\n").expect("the fixture is written");
    fs::set_permissions(at("run.sh"), fs::Permissions::from_mode(0o755))
        .expect("the fixture is made executable");
    std::os::unix::fs::symlink("README.md", at("relative")).expect("the fixture link");
    std::os::unix::fs::symlink("/etc/hostname", at("absolute")).expect("the fixture link");
    std::os::unix::fs::symlink("../nowhere/at/all", at("dangling")).expect("the fixture link");
    root
}

/// Preserves a fixture directory as an immutable tree.
///
/// The boundary is [`WholeRoot`], not a project grant: this is the helper
/// that turns an arbitrary laid-out directory into the tree a publication
/// applies, so what participates is everything the fixture laid out. A
/// project grant here would silently narrow every source tree in the
/// module to whatever that grant happened to name.
fn source(store: &Store, root: &Path) -> ContentDigest {
    preserve_root(store, root, crate::capture_walk::WholeRoot)
        .expect("the fixture project preserves")
        .digest()
}

fn cache(project: &Path) -> MaterializationCache {
    MaterializationCache::under(project)
}

/// Every path beneath `root`, relative and sorted, with what it holds — the
/// comparable form of "the destination is byte-identical".
fn contents(root: &Path) -> BTreeMap<PathBuf, (NodeState, u32, Vec<u8>)> {
    let mut found = BTreeMap::new();
    collect(root, root, &mut found);
    found
}

fn collect(
    root: &Path,
    directory: &Path,
    found: &mut BTreeMap<PathBuf, (NodeState, u32, Vec<u8>)>,
) {
    let held = Directory::open(directory).expect("the directory opens");
    for entry in fs::read_dir(directory).expect("the directory reads") {
        let path = entry.expect("the entry reads").path();
        let name = path.file_name().expect("an entry has a name");
        let state = held.observe(name).expect("the entry is observable");
        let metadata = fs::symlink_metadata(&path).expect("the entry stats");
        let payload = match state {
            NodeState::Symlink => held.read_symlink(name).expect("the link reads").into_vec(),
            NodeState::File => fs::read(&path).expect("the file reads"),
            _ => Vec::new(),
        };
        let relative = path
            .strip_prefix(root)
            .expect("the entry is beneath the root")
            .to_path_buf();
        found.insert(
            relative,
            (state, metadata.permissions().mode() & 0o777, payload),
        );
        if state == NodeState::Directory {
            collect(root, &path, found);
        }
    }
}

#[test]
fn one_file_is_published_byte_exact_at_mode_0644_and_recorded() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = store
        .preserve(DigestDomain::FileContent, b"review round\n")
        .expect("the fixture value preserves")
        .digest();
    let destination = workspace.path().join("published.json");

    let published =
        publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

    assert_eq!(published.record().source(), source);
    assert_eq!(
        published.record().destination().pre_state(),
        NodeState::Absent
    );
    assert_eq!(fs::read(&destination).unwrap(), b"review round\n");
    assert_eq!(
        fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert_eq!(published.outcome().keyword(), "created");
    assert_eq!(
        published.outcome().created(),
        std::slice::from_ref(&destination)
    );
    assert_eq!(published.finalized().len(), 1);
}

#[test]
fn an_occupied_file_destination_refuses_before_mutation() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = store
        .preserve(DigestDomain::FileContent, b"new\n")
        .expect("the fixture value preserves")
        .digest();
    let destination = workspace.path().join("published.txt");
    fs::write(&destination, b"old\n").unwrap();

    let published =
        publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

    assert_eq!(fs::read(&destination).unwrap(), b"old\n");
    assert_eq!(published.outcome().keyword(), "refused_collision");
    assert_eq!(published.outcome().created(), &[] as &[std::path::PathBuf]);
    assert_eq!(
        published.outcome().collisions().len(),
        1,
        "exactly one collision names the occupied destination"
    );
    let collision = &published.outcome().collisions()[0];
    assert_eq!(collision.found(), NodeState::File);
    assert_eq!(collision.needed(), NodeState::File);
    assert_eq!(
        published.record().destination().pre_state(),
        NodeState::File
    );
}

/// The destination's pre-state and the collision's occupant are the same
/// observation tree Publish records, so a directory in the way is recorded
/// as a directory rather than flattened to "file".
#[test]
fn a_directory_at_the_file_destination_is_recorded_as_a_directory() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = store
        .preserve(DigestDomain::FileContent, b"bytes\n")
        .expect("the fixture value preserves")
        .digest();
    let destination = workspace.path().join("occupied");
    fs::create_dir(&destination).unwrap();

    let published =
        publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

    assert_eq!(
        published.outcome().collisions().len(),
        1,
        "exactly one collision names the occupied destination"
    );
    let collision = &published.outcome().collisions()[0];
    assert_eq!(collision.found(), NodeState::Directory);
    assert_eq!(collision.needed(), NodeState::File);
    assert_eq!(
        published.record().destination().pre_state(),
        NodeState::Directory
    );
    let body = String::from_utf8(published.record().to_canonical_bytes().unwrap()).unwrap();
    assert!(body.contains("\"found\":\"directory\""), "{body}");
    assert!(body.contains("\"pre_state\":\"directory\""), "{body}");
}

#[test]
fn a_symlink_at_the_file_destination_is_recorded_as_a_symlink() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = store
        .preserve(DigestDomain::FileContent, b"bytes\n")
        .expect("the fixture value preserves")
        .digest();
    let destination = workspace.path().join("occupied");
    std::os::unix::fs::symlink("nowhere/at/all", &destination).unwrap();

    let published =
        publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

    assert_eq!(
        published.outcome().collisions().len(),
        1,
        "exactly one collision names the occupied destination"
    );
    let collision = &published.outcome().collisions()[0];
    assert_eq!(collision.found(), NodeState::Symlink);
    assert_eq!(
        published.record().destination().pre_state(),
        NodeState::Symlink
    );
    let body = String::from_utf8(published.record().to_canonical_bytes().unwrap()).unwrap();
    assert!(body.contains("\"found\":\"symlink\""), "{body}");
}

/// The content exists — it is merely not a file — so the refusal names the
/// kind instead of pretending the value is missing, and it lands before
/// any destination path is inspected.
#[test]
fn a_non_file_source_is_refused_naming_the_kind_before_any_mutation() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = ContentDigest::compute(DigestDomain::Tree, b"a tree, not a file");
    let destination = workspace.path().join("out");

    let error = publish_safe_file(tree, &destination, authority(), &store, &registry).unwrap_err();

    assert_eq!(failure(&error), "source_kind");
    let rendered = error.to_string();
    assert!(rendered.contains("tree"), "{rendered}");
    assert!(rendered.contains("file-content"), "{rendered}");
    assert!(!destination.exists());
}

/// An occupied destination is refused before the source's bytes are
/// read: the refusal needs no bytes, so a no-op re-publish never pays
/// the load — even for a source the store cannot produce. The
/// absent-destination path still loads, and still fails on a source
/// that is missing, before anything external is touched.
#[test]
fn an_occupied_destination_is_refused_before_source_bytes_are_read() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = ContentDigest::compute(DigestDomain::FileContent, b"never preserved");
    let destination = workspace.path().join("out");
    fs::write(&destination, b"already here\n").unwrap();

    let published =
        publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();
    assert_eq!(published.outcome().keyword(), "refused_collision");
    assert_eq!(fs::read(&destination).unwrap(), b"already here\n");

    let absent = workspace.path().join("fresh");
    let error = publish_safe_file(source, &absent, authority(), &store, &registry).unwrap_err();
    assert!(matches!(error, PublishFailure::Source(_)));
    assert!(!absent.exists());
}

/// The pre-flight can still observe an unwritable parent's child, so the
/// exclusive creation is what gets refused — the same partial shape the
/// tree suite drives, one node earlier, with nothing created.
#[test]
fn an_unwritable_parent_stops_a_file_attempt_at_a_recorded_partial() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = store
        .preserve(DigestDomain::FileContent, b"bytes\n")
        .expect("the fixture value preserves")
        .digest();
    let destination = workspace.path().join("out");
    let mut permissions = fs::metadata(workspace.path()).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(workspace.path(), permissions.clone()).unwrap();

    let published =
        publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

    permissions.set_mode(0o755);
    fs::set_permissions(workspace.path(), permissions).unwrap();
    assert_eq!(published.outcome().keyword(), "partial");
    assert_eq!(published.outcome().created(), &[] as &[std::path::PathBuf]);
    assert_eq!(
        published.outcome().refusal().unwrap().path(),
        destination.as_path()
    );
    assert!(!destination.exists());
    assert_eq!(published.finalized().len(), 1);
}

/// Parents are not synthesized for a bare file: a file source contains no
/// directory structure to publish, so a missing or non-directory parent is
/// a failure with no attempt record and no external effect.
#[test]
fn a_missing_or_non_directory_parent_is_a_destination_failure() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = store
        .preserve(DigestDomain::FileContent, b"bytes\n")
        .expect("the fixture value preserves")
        .digest();

    let missing = workspace.path().join("absent").join("out");
    let error = publish_safe_file(source, &missing, authority(), &store, &registry).unwrap_err();
    assert!(matches!(error, PublishFailure::Destination(_)));
    assert!(!workspace.path().join("absent").exists());

    let blocker = workspace.path().join("blocker");
    fs::write(&blocker, b"a file where the parent must be\n").unwrap();
    let beneath = blocker.join("out");
    let error = publish_safe_file(source, &beneath, authority(), &store, &registry).unwrap_err();
    assert!(
        matches!(&error, PublishFailure::Destination(refusal)
                if refusal.path() == blocker.as_path()
                    && refusal.message().contains("not a directory")),
        "a non-directory parent is a destination failure: {error}"
    );
}

/// A missing parent is refused naming the step that resolves it, and the
/// refusal creates nothing beneath the path it names.
#[test]
fn a_missing_parent_refusal_names_the_next_step_and_creates_nothing() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = store
        .preserve(DigestDomain::FileContent, b"bytes\n")
        .expect("the fixture value preserves")
        .digest();

    let missing = workspace.path().join("absent");
    let destination = missing.join("out");
    let error =
        publish_safe_file(source, &destination, authority(), &store, &registry).unwrap_err();
    assert!(
        matches!(&error, PublishFailure::Destination(refusal)
                if refusal.path() == missing.as_path()
                    && refusal.message()
                        == "destination parent does not exist; create the directory, then publish again"),
        "a missing parent names the next step: {error}"
    );
    assert!(!missing.exists());
}

/// A destination spelling a `.` or `..` segment is refused before anything
/// external is observed: `..` asked of a held descriptor names that
/// directory's *parent*, so a component renamed mid-attempt could send the
/// walk outside the chain the pre-flight inspected.
#[test]
fn a_dot_or_dotdot_segment_in_the_destination_is_refused_unobserved() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let project = project();
    let source = source(&store, project.path());
    let workspace = TempDir::new().expect("a temporary workspace");
    fs::create_dir(workspace.path().join("dir")).expect("the fixture directory");

    for spelled in ["dir/../out", "./out", ".."] {
        let destination = workspace.path().join(spelled);
        let error = publish_safe(
            &source,
            &destination,
            authority(),
            &store,
            &cache(project.path()),
            &registry,
        )
        .unwrap_err();
        assert!(
            matches!(&error, PublishFailure::Destination(refusal)
                    if refusal.path() == destination.as_path()
                        && refusal.message().contains("segment")),
            "{spelled} is a spelling refusal: {error}"
        );
    }
    assert!(!workspace.path().join("out").exists());

    let file_source = store
        .preserve(DigestDomain::FileContent, b"bytes\n")
        .expect("the fixture value preserves")
        .digest();
    let error = publish_safe_file(
        file_source,
        &workspace.path().join("dir/../out"),
        authority(),
        &store,
        &registry,
    )
    .unwrap_err();
    assert!(matches!(error, PublishFailure::Destination(_)));
    assert!(!workspace.path().join("out").exists());
}

/// A destination with no parent has no parent pre-flight to run: the
/// filesystem root reaches the ordinary pre-state observation directly
/// and is refused as the directory collision it is, untouched.
#[test]
fn a_destination_with_no_parent_skips_the_parent_preflight() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let source = store
        .preserve(DigestDomain::FileContent, b"rootward\n")
        .expect("the fixture value preserves")
        .digest();

    let published =
        publish_safe_file(source, Path::new("/"), authority(), &store, &registry).unwrap();

    assert_eq!(published.outcome().keyword(), "refused_collision");
    assert_eq!(published.outcome().created(), &[] as &[std::path::PathBuf]);
    assert_eq!(
        published.record().destination().pre_state(),
        NodeState::Directory
    );
}

/// The happy path, and most of the fidelity contract with it: every entry
/// kind arrives, the executable bit survives, symlinks are the recorded
/// target bytes rather than what they resolve to, a missing destination
/// parent is created (§13.1 "may create destination paths that do not
/// exist"), and the published output aliases nothing (storage §17 case 17).
#[test]
fn a_safe_publish_creates_the_whole_tree_with_fidelity_and_no_aliases() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let cache = cache(workspace.path());
    let destination = workspace.path().join("out").join("deep");

    let outcome = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
        .expect("the attempt completes");

    assert_eq!(outcome.outcome().keyword(), "created");
    assert_eq!(outcome.outcome().collisions(), &[] as &[Collision]);
    assert!(outcome.outcome().refusal().is_none());
    let published = contents(&destination);
    assert_eq!(
        published.keys().cloned().collect::<Vec<_>>(),
        [
            "README.md",
            "absolute",
            "dangling",
            "relative",
            "run.sh",
            "src",
            "src/lib.rs",
        ]
        .map(PathBuf::from)
        .to_vec()
    );
    assert_eq!(
        published[Path::new("README.md")],
        (NodeState::File, PUBLISHED_MODE, b"readme\n".to_vec())
    );
    assert_eq!(
        published[Path::new("run.sh")],
        (
            NodeState::File,
            PUBLISHED_EXECUTABLE_MODE,
            b"#!/bin/sh\necho hello\n".to_vec()
        ),
        "the one mode bit the tree records survives publication"
    );
    assert_eq!(published[Path::new("src")].0, NodeState::Directory);
    for (link, target) in [
        ("relative", "README.md"),
        ("absolute", "/etc/hostname"),
        ("dangling", "../nowhere/at/all"),
    ] {
        let (state, _, recorded) = &published[Path::new(link)];
        assert_eq!(*state, NodeState::Symlink);
        assert_eq!(recorded, target.as_bytes(), "{link} publishes verbatim");
    }

    // The created list names the missing parent it had to make and every
    // path beneath it, parents before children, and nothing else.
    assert_eq!(
        outcome.outcome().created(),
        [
            workspace.path().join("out"),
            destination.clone(),
            destination.join("README.md"),
            destination.join("absolute"),
            destination.join("dangling"),
            destination.join("relative"),
            destination.join("run.sh"),
            destination.join("src"),
            destination.join("src/lib.rs"),
        ]
    );

    // §17 case 17: nothing published leads back into engine-authoritative
    // storage, by resolution or by shared inode.
    assert_eq!(
        aliases_beneath(&destination, cache.engine_root()).expect("the walk completes"),
        Vec::new()
    );
    assert_eq!(
        fs::symlink_metadata(destination.join("README.md"))
            .expect("stats")
            .nlink(),
        1,
        "a published file is a private copy, never a link into the cache"
    );

    // The attempt is authoritative and its body is the one preserved.
    assert_eq!(outcome.finalized().len(), 1);
    let registered = registry
        .lookup(outcome.record().id())
        .expect("reads")
        .expect("the attempt is authoritative");
    assert_eq!(
        store.load(&registered.digest()).expect("the body loads"),
        outcome.record().to_canonical_bytes().expect("encodes")
    );
    assert!(verify(&store, &registry).is_clean());
}

/// §20 case 16: safe Publish refuses an overwrite collision without
/// mutating the destination. §20 case 23, in the same fixture: the
/// immutable source is neither invalidated nor mutated by the failure.
#[test]
fn a_collision_refuses_the_attempt_without_mutating_the_destination() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let cache = cache(workspace.path());

    // A destination that already holds a different README, an occupied
    // `src`, and a file where a link belongs.
    let destination = workspace.path().join("out");
    fs::create_dir(&destination).expect("the fixture directory");
    fs::write(destination.join("README.md"), b"mine, not yours\n").expect("written");
    fs::write(
        destination.join("src"),
        b"a file, where a directory is needed\n",
    )
    .expect("written");
    fs::write(destination.join("relative"), b"not a link\n").expect("written");
    let before = contents(&destination);

    let outcome = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
        .expect("a refusal is an outcome, not a failure");

    assert_eq!(outcome.record().outcome().keyword(), "refused_collision");
    assert_eq!(
        outcome
            .outcome()
            .collisions()
            .iter()
            .map(|collision| (
                collision.path().to_path_buf(),
                collision.found(),
                collision.needed()
            ))
            .collect::<Vec<_>>(),
        vec![
            (
                destination.join("README.md"),
                NodeState::File,
                NodeState::File
            ),
            (
                destination.join("relative"),
                NodeState::File,
                NodeState::Symlink
            ),
            (
                destination.join("src"),
                NodeState::File,
                NodeState::Directory
            ),
        ]
    );
    assert_eq!(outcome.outcome().created(), &[] as &[std::path::PathBuf]);

    // Nothing was written: not the colliding paths, and not the
    // non-colliding ones either. The refusal is all-or-nothing.
    assert_eq!(contents(&destination), before);
    assert!(!destination.join("run.sh").exists());

    // §20 case 23: the source is exactly what it was.
    assert_eq!(
        store
            .load_tree(&tree)
            .expect("the tree still loads")
            .digest(),
        tree
    );
    assert_eq!(source(&store, root.path()), tree);
    assert!(verify(&store, &registry).is_clean());
}

/// §16: publishing does not change source identity. One tree, three
/// destinations, three distinct attempts naming one source.
#[test]
fn one_source_publishes_to_several_destinations_as_distinct_attempts() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let cache = cache(workspace.path());

    // The middle destination is occupied, so one of the three refuses —
    // exactly the P1 success / P2 conflict / P3 success shape §16 draws.
    let blocked = workspace.path().join("b");
    fs::create_dir_all(&blocked).expect("the fixture directory");
    fs::write(blocked.join("README.md"), b"occupied\n").expect("written");

    let outcomes: Vec<_> = ["a", "b", "c"]
        .into_iter()
        .map(|name| {
            publish_safe(
                &tree,
                &workspace.path().join(name),
                authority(),
                &store,
                &cache,
                &registry,
            )
            .expect("each attempt completes")
        })
        .collect();

    assert_eq!(
        outcomes
            .iter()
            .map(|outcome| outcome.outcome().keyword())
            .collect::<Vec<_>>(),
        ["created", "refused_collision", "created"]
    );
    let mut identities: Vec<_> = outcomes
        .iter()
        .map(|outcome| outcome.record().attempt().to_string())
        .collect();
    identities.sort_unstable();
    identities.dedup();
    assert_eq!(
        identities.len(),
        3,
        "each attempt is its own historical fact"
    );

    for outcome in &outcomes {
        assert_eq!(
            outcome.record().source(),
            tree,
            "one immutable source under every attempt"
        );
    }
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::PublishAttempt))
            .expect("reads")
            .len(),
        3
    );
    assert_eq!(
        contents(&workspace.path().join("a")),
        contents(&workspace.path().join("c")),
        "the same tree published twice produces the same destination"
    );
    assert!(verify(&store, &registry).is_clean());
}

/// `docs/storage-and-execution-view-semantics.md` §17 case 16: Record and
/// Publish remain distinguishable in persisted history. A Capture records
/// no attempt; only an invoked Publish does.
#[test]
fn only_an_invoked_publish_creates_a_publish_attempt() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");

    let captured = capture(
        root.path(),
        &config(),
        giwri_grammar::UnmappedPolicy::Warn,
        authority(),
        &store,
        &registry,
    )
    .expect("the Capture completes");
    assert!(
        registry
            .enumerate(Some(RecordKind::PublishAttempt))
            .expect("reads")
            .is_empty(),
        "preserving and recording an immutable state never publishes it"
    );

    let outcome = publish_safe(
        &captured.tree(),
        &workspace.path().join("out"),
        authority(),
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect("the attempt completes");

    assert_eq!(
        identities(&registry, RecordKind::PublishAttempt),
        vec![outcome.record().id()]
    );
    assert_eq!(
        identities(&registry, RecordKind::Capture),
        vec![captured.record().id()],
        "and the Capture is still exactly one Capture"
    );
    assert_eq!(outcome.record().id().kind(), RecordKind::PublishAttempt);
    assert_ne!(outcome.record().id(), captured.record().id());
    assert!(verify(&store, &registry).is_clean());
}

/// §13 calls safe Publish appropriate for outputs "intended to coexist with
/// existing project content", so an existing directory where a directory is
/// planned is coexistence rather than a collision — and is not claimed as
/// something this attempt created.
#[test]
fn an_existing_directory_is_coexistence_rather_than_a_collision() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let destination = workspace.path().join("out");
    fs::create_dir_all(destination.join("src")).expect("the fixture directories");
    fs::write(destination.join("src/theirs.rs"), b"pre-existing\n").expect("written");

    let outcome = publish_safe(
        &tree,
        &destination,
        authority(),
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect("the attempt completes");

    assert_eq!(outcome.outcome().keyword(), "created");
    assert_eq!(
        fs::read(destination.join("src/theirs.rs")).expect("reads"),
        b"pre-existing\n",
        "the coexisting file is untouched"
    );
    assert_eq!(
        fs::read(destination.join("src/lib.rs")).expect("reads"),
        b"pub fn main() {}\n"
    );
    assert!(
        !outcome
            .outcome()
            .created()
            .contains(&destination.join("src")),
        "an attempt never claims to have created what was already there"
    );
    assert_eq!(
        outcome.record().destination().pre_state(),
        NodeState::Directory
    );
    assert_eq!(outcome.record().destination().root(), destination);
}

/// §18: an outcome that became uncertain after the attempt began writing is
/// recorded truthfully rather than resolved into a false success or undone
/// by a mode that may never delete.
#[test]
fn a_refusal_after_the_first_creation_is_a_truthful_partial() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let destination = workspace.path().join("out");

    // `src` already exists as a directory, so the pre-flight clears it as
    // coexistence — and then refuses new entries, so the attempt stops
    // after it has already created earlier paths.
    let occupied = destination.join("src");
    fs::create_dir_all(&occupied).expect("the fixture directories");
    fs::write(occupied.join("theirs.rs"), b"pre-existing\n").expect("written");
    fs::set_permissions(&occupied, fs::Permissions::from_mode(0o555)).expect("sealed");

    let outcome = publish_safe(
        &tree,
        &destination,
        authority(),
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect("an ambiguous outcome is still an outcome");

    assert_eq!(outcome.outcome().keyword(), "partial");
    assert!(
        outcome.outcome().collisions().is_empty(),
        "the pre-flight cleared every path; what stopped it came later"
    );
    let refusal = outcome.outcome().refusal().expect("a partial was refused");
    let created = outcome.outcome().created();
    assert_eq!(refusal.path(), occupied.join("lib.rs"));
    assert_ne!(refusal.message(), "");
    assert_eq!(
        created,
        [
            destination.join("README.md"),
            destination.join("absolute"),
            destination.join("dangling"),
            destination.join("relative"),
            destination.join("run.sh"),
        ],
        "exactly what this attempt brought into existence, and nothing it did not"
    );

    // Nothing pre-existing was touched, and nothing created was rolled
    // back: a partially published destination is the truthful state.
    assert_eq!(
        fs::read(occupied.join("theirs.rs")).expect("reads"),
        b"pre-existing\n"
    );
    assert!(!occupied.join("lib.rs").exists());
    for path in created {
        assert!(fs::symlink_metadata(path).is_ok(), "a creation was undone");
    }
    assert!(verify(&store, &registry).is_clean());

    fs::set_permissions(&occupied, fs::Permissions::from_mode(0o755)).expect("restored");
}

/// Today's behavior, pinned deliberately: a symbolic link anywhere along the
/// destination — an ancestor included — is a recorded collision refusal
/// rather than a path the attempt resolves through. The descriptor walk
/// keeps it that way, and now keeps it without a window.
#[test]
fn a_symlink_ancestor_is_a_recorded_collision_rather_than_a_resolution() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let real = workspace.path().join("real");
    fs::create_dir(&real).expect("the fixture directory");
    let link = workspace.path().join("link");
    std::os::unix::fs::symlink(&real, &link).expect("the fixture link");

    let published = publish_safe(
        &tree,
        &link.join("out"),
        authority(),
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect("the refusal is recorded rather than raised");

    assert_eq!(published.outcome().keyword(), "refused_collision");
    let collisions = published.outcome().collisions();
    assert_eq!(collisions.len(), 1, "reported once, where it actually is");
    assert_eq!(collisions[0].path(), link.as_path());
    assert_eq!(collisions[0].found(), NodeState::Symlink);
    assert_eq!(collisions[0].needed(), NodeState::Directory);
    assert!(
        fs::read_dir(&real)
            .expect("the real directory reads")
            .next()
            .is_none(),
        "and nothing was published through the link"
    );
    assert_eq!(published.finalized().len(), 1);
}

/// A value the cache cannot produce stops the attempt at the path it was
/// bound for, keeping the paths it did create and recording a truthful
/// partial rather than leaving an empty file there.
#[test]
fn an_unproducible_value_refuses_at_the_path_it_was_bound_for() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());

    // The expansion tier cannot write, so every value is unavailable at the
    // moment of placement even though the store holds all of them.
    let sealed = workspace.path().join("sealed");
    fs::create_dir(&sealed).expect("the fixture directory");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");
    let destination = workspace.path().join("out");

    let published = publish_safe(
        &tree,
        &destination,
        authority(),
        &store,
        &cache(&sealed),
        &registry,
    )
    .expect("the attempt is recorded");

    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
    assert_eq!(published.outcome().keyword(), "partial");
    let refusal = published.outcome().refusal().expect("a partial names one");
    assert_eq!(refusal.path(), destination.join("README.md"));
    assert_ne!(refusal.message(), "");
    assert_eq!(
        published.outcome().created(),
        [destination.as_path()],
        "the directory it did create is claimed, and nothing else is"
    );
    assert!(!destination.join("README.md").exists());
    assert!(verify(&store, &registry).is_clean());
}

/// The pre-flight's answer is never trusted at the moment of writing, and
/// — now that the walk holds descriptors rather than paths — the races that
/// matter can actually be staged rather than admitted to be unstageable.
///
/// A directory already descended is *held*. Replacing it afterwards with a
/// symbolic link pointing anywhere the racer likes cannot redirect what the
/// walk goes on to create there, because the walk is no longer resolving
/// that name at all. The assertion is physical: the file lands inside the
/// directory the walk descended, and the racer's target stays empty.
#[test]
fn a_component_replaced_after_it_was_descended_cannot_redirect_creation() {
    let workspace = TempDir::new().expect("a temporary workspace");
    let inside = workspace.path().join("inside");
    let elsewhere = workspace.path().join("elsewhere");
    fs::create_dir(&inside).expect("the fixture directory");
    fs::create_dir(&elsewhere).expect("the racer's target");

    let anchor = Directory::open(workspace.path()).expect("the anchor opens");
    let held = anchor
        .descend(OsStr::new("inside"))
        .expect("the walk descends and holds it");

    // The racer swaps the descended component for a link aimed outside.
    // The directory itself survives under another name, which is what makes
    // the held descriptor's target observable from the test.
    let moved = workspace.path().join("moved");
    fs::rename(&inside, &moved).expect("the racer moves it aside");
    std::os::unix::fs::symlink(&elsewhere, &inside).expect("the racer aims it away");

    let mut created = Vec::new();
    place_file_bytes(
        &held,
        OsStr::new("landed"),
        b"ours\n",
        PUBLISHED_MODE,
        &inside.join("landed"),
        &mut created,
    )
    .expect("the held descriptor still writes where it always pointed");

    assert!(
        !elsewhere.join("landed").exists(),
        "the racer's target received nothing"
    );
    assert_eq!(
        fs::read(moved.join("landed")).expect("reads"),
        b"ours\n",
        "and the bytes are in the directory the walk descended"
    );
    assert_eq!(
        created,
        [inside.join("landed")],
        "while the evidence path stays the one the caller spelled"
    );
}

/// A component the racer replaces *before* the walk reaches it — a
/// to-be-created node, which no descriptor can yet be held for — fails
/// closed instead. `O_EXCL | O_NOFOLLOW` refuses it, and the attempt keeps
/// the same truthful partial a collision would have kept.
#[test]
fn a_symlink_swapped_in_at_a_to_be_created_node_fails_closed() {
    let workspace = TempDir::new().expect("a temporary workspace");
    let elsewhere = workspace.path().join("elsewhere");
    fs::create_dir(&elsewhere).expect("the racer's target");
    let anchor = Directory::open(workspace.path()).expect("the anchor opens");

    // The pre-flight found `aimed` absent; the racer got there first.
    std::os::unix::fs::symlink(elsewhere.join("captured"), workspace.path().join("aimed"))
        .expect("the racer aims a link at a path it wants written");

    let mut created = Vec::new();
    let refused = place_file_bytes(
        &anchor,
        OsStr::new("aimed"),
        b"ours\n",
        PUBLISHED_MODE,
        &workspace.path().join("aimed"),
        &mut created,
    )
    .expect_err("exclusive, no-follow creation refuses an occupant");
    assert_eq!(refused.path(), workspace.path().join("aimed"));
    assert!(created.is_empty(), "a refused creation created nothing");
    assert!(
        !elsewhere.join("captured").exists(),
        "and wrote nothing through the racer's link"
    );

    // The same refusal for the other two creation primitives.
    assert_eq!(
        anchor
            .create_directory(OsStr::new("aimed"))
            .expect_err("a link is not a directory to coexist with")
            .error()
            .kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        anchor
            .create_symlink(OsStr::new("aimed"), b"ours")
            .expect_err("a link creation is exclusive by definition")
            .kind(),
        io::ErrorKind::AlreadyExists
    );
}

/// The narrowest window of all: between the exclusive creation of a file
/// and the application of its mode. A path-based `chmod` there would follow
/// whatever the name means by then; `fchmod` on the creation descriptor
/// cannot, so the mode lands on the file that was created and the racer's
/// file keeps the mode it had.
#[test]
fn a_link_swapped_in_after_creation_cannot_receive_the_mode() {
    let workspace = TempDir::new().expect("a temporary workspace");
    let decoy = workspace.path().join("decoy");
    fs::write(&decoy, b"theirs\n").expect("the racer's file");
    fs::set_permissions(&decoy, fs::Permissions::from_mode(0o600)).expect("the racer's mode");
    let anchor = Directory::open(workspace.path()).expect("the anchor opens");

    // Create exclusively, then let the racer replace the name with a link
    // aimed at its own file before the mode would have been applied by
    // name. `create_file` has already applied it to the descriptor.
    let mut created = Vec::new();
    place_file_bytes(
        &anchor,
        OsStr::new("published"),
        b"#!/bin/sh\n",
        PUBLISHED_EXECUTABLE_MODE,
        &workspace.path().join("published"),
        &mut created,
    )
    .expect("created");
    let published = workspace.path().join("published");
    let landed = fs::symlink_metadata(&published)
        .expect("stats")
        .permissions()
        .mode()
        & 0o777;
    fs::remove_file(&published).expect("the racer removes it");
    std::os::unix::fs::symlink(&decoy, &published).expect("the racer aims it away");

    assert_eq!(
        landed, PUBLISHED_EXECUTABLE_MODE,
        "the mode landed at creation"
    );
    assert_eq!(
        fs::symlink_metadata(&decoy)
            .expect("stats")
            .permissions()
            .mode()
            & 0o777,
        0o600,
        "and the racer's file was never chmodded"
    );
}

/// Coexistence and refusal, asked of the creation primitives directly.
#[test]
fn exclusive_creation_refuses_an_occupant_the_pre_flight_cleared() {
    let workspace = TempDir::new().expect("a temporary workspace");
    let occupied = workspace.path().join("occupied");
    fs::write(&occupied, b"theirs\n").expect("the racer got there first");
    let anchor = Directory::open(workspace.path()).expect("the anchor opens");
    let mut created = Vec::new();

    assert_eq!(
        anchor
            .create_directory(OsStr::new("occupied"))
            .expect_err("a file is not a directory to coexist with")
            .error()
            .kind(),
        io::ErrorKind::AlreadyExists
    );
    let file = place_file_bytes(
        &anchor,
        OsStr::new("occupied"),
        b"ours\n",
        PUBLISHED_MODE,
        &occupied,
        &mut created,
    )
    .expect_err("exclusive creation refuses an occupied path");
    assert_eq!(file.path(), occupied);
    assert_eq!(
        anchor
            .create_symlink(OsStr::new("occupied"), b"ours")
            .expect_err("symlink refuses an occupied path")
            .kind(),
        io::ErrorKind::AlreadyExists
    );

    assert!(created.is_empty(), "a refused creation created nothing");
    assert_eq!(
        fs::read(&occupied).expect("reads"),
        b"theirs\n",
        "and never touched what was there"
    );

    // A directory that is genuinely a directory is coexistence, and is not
    // claimed as created.
    fs::create_dir(workspace.path().join("existing")).expect("the fixture directory");
    assert_eq!(
        anchor
            .create_directory(OsStr::new("existing"))
            .expect("an existing directory coexists"),
        Created::AlreadyPresent
    );
}

/// A value the cache cannot produce stops the attempt at the path it was
/// bound for, rather than leaving an empty file there.
#[test]
fn an_unproducible_value_refuses_its_own_creation() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let cache = cache(workspace.path());
    let never = ContentDigest::compute(DigestDomain::FileContent, b"never preserved");
    let destination = workspace.path().join("out");

    // A tree naming a value the store never received: the plan proves every
    // leaf available before one path is inspected, so this is refused as a
    // source failure with the destination untouched.
    let record = TreeRecord::new(vec![
        TreeEntry::new("leaf", TreeEntryKind::File, never).expect("a valid entry"),
    ])
    .expect("a valid record");
    let bytes = record.encode();
    let tree = store
        .preserve(DigestDomain::Tree, &bytes)
        .expect("the tree body preserves")
        .digest();
    let refused = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
        .expect_err("the leaf value is unavailable");
    assert_eq!(failure(&refused), "source");
    assert!(!destination.exists(), "nothing was created");
    assert!(registry.is_empty(), "no attempt was recorded");
}

/// An immutable source that cannot be fully produced is an infrastructure
/// failure with no external effect at all: no record, and a destination
/// that was never touched.
#[test]
fn an_unproducible_source_refuses_before_the_destination_is_touched() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let destination = workspace.path().join("out");
    let cache = cache(workspace.path());

    let absent = ContentDigest::compute(DigestDomain::Tree, b"never preserved");
    let refused = publish_safe(
        &absent,
        &destination,
        authority(),
        &store,
        &cache,
        &registry,
    )
    .expect_err("the tree itself is unavailable");
    assert_eq!(failure(&refused), "source");
    assert!(std::error::Error::source(&refused).is_some());

    // A tree whose own bytes are present but whose leaf is not fails the
    // same way, and still before anything is created.
    let root = project();
    let tree = source(&store, root.path());
    let entries = store.load_tree(&tree).expect("loads");
    let hollow = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    hollow
        .preserve(DigestDomain::Tree, &entries.encode())
        .expect("only the tree record is preserved");
    let hollow_refusal = publish_safe(&tree, &destination, authority(), &hollow, &cache, &registry)
        .expect_err("the tree's leaves are unavailable");
    assert_eq!(failure(&hollow_refusal), "source");
    assert!(
        hollow_refusal
            .to_string()
            .contains("no preserved value is stored")
    );

    assert!(!destination.exists(), "nothing was created");
    assert!(registry.is_empty(), "no attempt was recorded");
}

/// A destination that cannot be inspected has no honest pre-flight answer,
/// so the attempt refuses rather than writing blind.
#[test]
fn an_uninspectable_destination_refuses_rather_than_writing_blind() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let sealed = workspace.path().join("sealed");
    fs::create_dir(&sealed).expect("the fixture directory");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o000)).expect("sealed");

    let refused = publish_safe(
        &tree,
        &sealed.join("out"),
        authority(),
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect_err("the destination cannot be inspected");
    assert_eq!(failure(&refused), "destination");
    assert!(refused.to_string().contains("out"));
    assert!(std::error::Error::source(&refused).is_none());
    assert!(registry.is_empty(), "no attempt was recorded");

    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
}

/// The same refusal reached one level deeper: a planned path beneath an
/// unsearchable directory cannot be inspected either.
#[test]
fn an_uninspectable_planned_path_refuses_the_whole_attempt() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let destination = workspace.path().join("out");
    fs::create_dir_all(destination.join("src")).expect("the fixture directories");
    fs::set_permissions(destination.join("src"), fs::Permissions::from_mode(0o000))
        .expect("sealed");

    let refused = publish_safe(
        &tree,
        &destination,
        authority(),
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect_err("a planned path cannot be inspected");
    assert_eq!(failure(&refused), "destination");
    assert!(
        !destination.join("README.md").exists(),
        "nothing was written"
    );

    fs::set_permissions(destination.join("src"), fs::Permissions::from_mode(0o755))
        .expect("restored");
}

/// Publish has no authority to remove a socket, a fifo, or a device node,
/// and no way to coexist with one. It is a collision like any other.
#[test]
fn something_that_is_neither_file_nor_directory_is_a_collision() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let destination = workspace.path().join("out");
    fs::create_dir(&destination).expect("the fixture directory");
    let _socket = std::os::unix::net::UnixListener::bind(destination.join("README.md"))
        .expect("the fixture socket");

    let outcome = publish_safe(
        &tree,
        &destination,
        authority(),
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect("a refusal is an outcome");

    let collisions = outcome.outcome().collisions();
    assert_eq!(collisions.len(), 1);
    assert!(outcome.outcome().refusal().is_none());
    assert_eq!(outcome.outcome().created(), &[] as &[std::path::PathBuf]);
    assert_eq!(collisions[0].found(), NodeState::Other);
    assert_eq!(collisions[0].needed(), NodeState::File);
    assert!(
        collisions[0]
            .to_string()
            .contains("a other is already here and a file is needed")
    );
}

/// An attempt whose clock reading has no canonical spelling is refused
/// before it can be recorded under a time it does not mean. The external
/// effect already happened, which is exactly why the record must not be
/// written wrong — and exactly why the refusal has to say the effect
/// happened rather than reporting a bare encoding error a caller would read
/// as "nothing was written".
#[test]
fn an_unencodable_reading_is_refused_rather_than_recorded_as_something_else() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let impossible = AuthorityContext::new(
        ObservationTimestamp::new(i64::MAX, ClockQuality::Unknown),
        PrincipalCandidates::none().select(),
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
        fixture_project(),
    );

    let refused = publish_safe(
        &tree,
        &workspace.path().join("out"),
        impossible,
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect_err("2^63-1 has no exact JCS number");
    assert_eq!(failure(&refused), "unrecorded");
    let (outcome, reason) = refused
        .unrecorded()
        .expect("a post-mutation refusal carries its outcome");
    assert_eq!(failure(reason), "encoding");
    assert!(
        reason.unrecorded().is_none(),
        "the reason is the plain fault"
    );
    assert!(
        std::error::Error::source(reason).is_some(),
        "the plain fault carries its own cause"
    );
    assert!(outcome.mutated(), "the whole tree was created");
    let wrote_the_readme = outcome
        .created()
        .iter()
        .any(|path| path.ends_with("README.md"));
    assert!(
        wrote_the_readme,
        "the unrecorded outcome names what it wrote: {outcome:?}"
    );
    assert!(
        refused
            .to_string()
            .contains(&format!("the reading {} has no exact", i64::MAX))
    );
    assert!(refused.to_string().contains("could not be recorded"));
    assert!(std::error::Error::source(&refused).is_some());
    assert!(registry.is_empty(), "nothing was recorded");
}

/// Preserve before Record, under interruption: the attempt is admitted only
/// after its body is durable, so an interrupted Publish leaves reclaimable
/// residue and never authority naming absent content.
#[test]
fn an_interrupted_publish_leaves_residue_rather_than_unsupported_authority() {
    let store = store();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let destination = workspace.path().join("out");

    let observer = Arc::new(RecordingDurability::aborting_at_registry(
        RegistryFailPoint::BeforeFinalizationBarrier,
    ));
    let interrupted =
        MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer.clone()));

    let refused = publish_safe(
        &tree,
        &destination,
        authority(),
        &store,
        &cache(workspace.path()),
        &interrupted,
    )
    .expect_err("the observer stops the admission at its barrier");
    // Not "storage". A storage refusal says the operation did not happen,
    // and this one happened: the destination already holds the whole tree,
    // and a Publish will not delete it. The refusal carries the outcome so
    // the caller can route the uncertainty it actually has, rather than
    // reading "no record" as "no effect".
    assert_eq!(failure(&refused), "unrecorded");
    let (outcome, reason) = refused
        .unrecorded()
        .expect("a post-mutation refusal carries its outcome");
    assert_eq!(failure(reason), "storage");
    assert_eq!(outcome.keyword(), "created");
    assert!(
        std::error::Error::source(&refused).is_some(),
        "the underlying fault is reachable through the wrapper"
    );
    assert!(
        outcome
            .created()
            .iter()
            .any(|path| path.ends_with("README.md")),
        "the established progress facts travel with the refusal"
    );
    assert!(
        observer
            .registry_reached()
            .contains(&RegistryFailPoint::BeforeFinalizationBarrier)
    );

    assert!(interrupted.is_empty(), "no attempt became authoritative");
    assert!(verify(&store, &interrupted).is_clean());
    assert!(
        destination.join("README.md").exists(),
        "the external effect had already happened; only the record did not"
    );
}

/// Which of the six ways an attempt can fail to reach an outcome this is,
/// as one comparable value so a mismatch says what actually happened.
fn failure(error: &PublishFailure) -> &'static str {
    match error {
        PublishFailure::Source(_) => "source",
        PublishFailure::SourceKind { .. } => "source_kind",
        PublishFailure::Destination(_) => "destination",
        PublishFailure::Encoding(_) => "encoding",
        PublishFailure::Storage(_) => "storage",
        PublishFailure::Unrecorded { .. } => "unrecorded",
        PublishFailure::MissingBase => "missing_base",
    }
}

/// The body is pinned for each of the three outcomes: which attempt, which
/// source, which destination and what stood there, which mode, and what
/// actually happened.
#[test]
fn a_publish_attempt_body_is_pinned_to_exactly_these_bytes() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let cache = cache(workspace.path());
    let payload = store
        .preserve(DigestDomain::FileContent, b"only\n")
        .expect("preserved");
    let record =
        TreeRecord::new([
            TreeEntry::new("only.txt", TreeEntryKind::File, payload.digest())
                .expect("the entry is valid"),
        ])
        .expect("the tree is valid");
    let tree = store
        .preserve_tree(&record, &[payload])
        .expect("preserved")
        .digest();

    let destination = workspace.path().join("out");
    let created = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
        .expect("the attempt completes");
    let envelope = concat!(
        r#""authority":{"invocation":{"cause":"direct","interface":"cli"},"#,
        r#""principal":{"assurance":"asserted","principal":{"kind":"unknown"},"#,
        r#""selection_source":"unknown"},"#,
        r#""project":"01920000-0000-7000-8000-000000000001","#,
        r#""timestamp":{"clock":"synchronized","utc_ms":1724700000000}}"#
    );
    assert_eq!(
        encoded(created.record()),
        format!(
            concat!(
                "{{{envelope},",
                r#""destination":{{"pre_state":"absent","root":"{destination}"}},"#,
                r#""id":"{id}","mode":"safe","#,
                r#""outcome":{{"created":["{destination}","{destination}/only.txt"],"kind":"created"}},"#,
                r#""schema":1,"source":"{tree}"}}"#
            ),
            envelope = envelope,
            destination = destination.display(),
            id = created.record().id(),
            tree = tree,
        )
    );

    // The same tree over the destination it just made: every path collides.
    let refused = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
        .expect("a refusal is an outcome");
    assert_eq!(
        encoded(refused.record()),
        format!(
            concat!(
                "{{{envelope},",
                r#""destination":{{"pre_state":"directory","root":"{destination}"}},"#,
                r#""id":"{id}","mode":"safe","#,
                r#""outcome":{{"collisions":[{{"found":"file","needed":"file","#,
                r#""path":"{destination}/only.txt"}}],"kind":"refused_collision"}},"#,
                r#""schema":1,"source":"{tree}"}}"#
            ),
            envelope = envelope,
            destination = destination.display(),
            id = refused.record().id(),
            tree = tree,
        )
    );

    // And a partial, staged by sealing the destination it must write into.
    let partial_root = workspace.path().join("sealed");
    fs::create_dir(&partial_root).expect("the fixture directory");
    fs::set_permissions(&partial_root, fs::Permissions::from_mode(0o555)).expect("sealed");
    let partial = publish_safe(&tree, &partial_root, authority(), &store, &cache, &registry)
        .expect("an ambiguous outcome is still an outcome");
    let body = encoded(partial.record());
    assert!(body.contains(r#""kind":"partial""#), "{body}");
    assert!(body.contains(r#""created":[]"#), "{body}");
    assert!(
        body.contains(&format!(r#""path":"{}/only.txt""#, partial_root.display())),
        "{body}"
    );
    assert_eq!(partial.outcome().created(), &[] as &[std::path::PathBuf]);
    assert!(partial.outcome().to_string().starts_with("partial after 0"));
    fs::set_permissions(&partial_root, fs::Permissions::from_mode(0o755)).expect("restored");

    assert_eq!(PublishAttempt::DOMAIN, DigestDomain::PublishAttempt);
    assert_eq!(created.record().mode(), PublicationMode::Safe);
    assert_eq!(created.record().mode().to_string(), "safe");
    assert_eq!(created.record().authority(), &authority());
    assert_eq!(
        created.record().attempt().as_uuid(),
        created.record().id().as_uuid()
    );
    assert!(format!("{:?}", created.record()).contains("PublishAttempt"));
    assert!(format!("{created:?}").contains("PublishOutcome"));
    assert_eq!(created.record().clone(), created.record().to_owned());
    assert_eq!(created.outcome().to_string(), "created 2 path(s)");
    assert_eq!(refused.outcome().to_string(), "refused: 1 collision(s)");
    assert_eq!(NodeState::Absent.to_string(), "absent");
    assert_eq!(NodeState::Symlink.to_string(), "symlink");
    assert_eq!(NodeState::Other.to_string(), "other");
    assert!(verify(&store, &registry).is_clean());
}

/// An attempt caused by a boundary Activation carries the Activation and
/// the run's continuation in the envelope it digests, pinned to exactly
/// these bytes. The safe-mode pin above is untouched: it encodes a `direct`
/// cause, and this variant is additive over the cause keyword.
#[test]
fn a_boundary_caused_attempt_is_pinned_to_exactly_these_bytes() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let workspace = TempDir::new().expect("a temporary workspace");
    let source = store
        .preserve(DigestDomain::FileContent, b"released\n")
        .expect("the fixture value preserves")
        .digest();
    let destination = workspace.path().join("released.txt");
    let continuation = giwri_domain::ExecutionContinuationId::generate();
    let activation = giwri_domain::ActivationId::generate();
    let executor = giwri_domain::ExecutorInstanceId::generate();
    let caused = AuthorityContext::new(
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        PrincipalCandidates::none().select(),
        InvocationCause::Boundary {
            continuation,
            activation,
        },
        fixture_project(),
    )
    .with_executor(Some(executor));

    let published =
        publish_safe_file(source, &destination, caused.clone(), &store, &registry).unwrap();

    assert_eq!(
        encoded(published.record()),
        format!(
            concat!(
                r#"{{"authority":{{"executor":"{executor}","#,
                r#""invocation":{{"activation":"{activation}","cause":"boundary","#,
                r#""continuation":"{continuation}"}},"#,
                r#""principal":{{"assurance":"asserted","principal":{{"kind":"unknown"}},"#,
                r#""selection_source":"unknown"}},"#,
                r#""project":"01920000-0000-7000-8000-000000000001","#,
                r#""timestamp":{{"clock":"synchronized","utc_ms":1724700000000}}}},"#,
                r#""destination":{{"pre_state":"absent","root":"{destination}"}},"#,
                r#""id":"{id}","mode":"safe","#,
                r#""outcome":{{"created":["{destination}"],"kind":"created"}},"#,
                r#""schema":1,"source":"{source}"}}"#
            ),
            executor = executor,
            activation = activation,
            continuation = continuation,
            destination = destination.display(),
            id = published.record().id(),
            source = source,
        )
    );
    assert_eq!(published.record().authority(), &caused);
}

/// Every outcome shape survives the round trip through the decoder that
/// sits beside the encoder — including the authority envelope, which is
/// read by the one canonical reader rather than a second one here.
#[test]
fn every_recorded_attempt_shape_decodes_back_to_the_record_it_was() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let expansion = cache(workspace.path());
    let tree = source(&store, root.path());
    let destination = workspace.path().join("out");

    let created = publish_safe(
        &tree,
        &destination,
        authority(),
        &store,
        &expansion,
        &registry,
    )
    .expect("the attempt completes");
    let refused = publish_safe(
        &tree,
        &destination,
        authority(),
        &store,
        &expansion,
        &registry,
    )
    .expect("a refusal is an outcome");

    let sealed = workspace.path().join("sealed");
    fs::create_dir(&sealed).expect("the fixture directory");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");
    let partial = publish_safe(
        &tree,
        &sealed,
        authority(),
        &store,
        &cache(&sealed),
        &registry,
    )
    .expect("a partial is an outcome");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");

    for attempt in [created.record(), refused.record(), partial.record()] {
        let shape = attempt.outcome().keyword();
        let bytes = attempt.to_canonical_bytes().expect("encodes");
        assert_eq!(
            &PublishAttempt::decode(&bytes).expect("decodes"),
            attempt,
            "the round trip is lossless for {shape}"
        );
    }

    // A body from another family is refused rather than adopted, and so is
    // a mode this build cannot execute.
    let bytes = created.record().to_canonical_bytes().expect("encodes");
    let text = String::from_utf8(bytes.clone()).expect("UTF-8");
    for (from, to) in [
        (
            created.record().id().to_string(),
            format!("capture:{}", created.record().id().as_uuid()),
        ),
        (
            r#""mode":"safe""#.to_owned(),
            r#""mode":"reckless""#.to_owned(),
        ),
        (
            r#""kind":"created""#.to_owned(),
            r#""kind":"merged""#.to_owned(),
        ),
        (
            r#""pre_state":"absent""#.to_owned(),
            r#""pre_state":"haunted""#.to_owned(),
        ),
    ] {
        let corrupted = text.replace(&from, &to);
        assert_ne!(corrupted, text, "the case rewrites something: {from}");
        assert!(
            PublishAttempt::decode(corrupted.as_bytes()).is_err(),
            "'{to}' is not read generously"
        );
    }
}

/// The outcome-to-disposition mapping, row by row over the whole outcome
/// vocabulary. A refused collision established its failure without
/// mutating anything; a partial did not, and is therefore ambiguous rather
/// than failed.
#[test]
fn every_safe_publish_outcome_maps_to_exactly_one_disposition() {
    let rows = [
        (
            PublishAttemptOutcome::Created {
                created: vec![PathBuf::from("out")],
            },
            Disposition::Resolved,
        ),
        (
            PublishAttemptOutcome::Created {
                created: Vec::new(),
            },
            Disposition::Resolved,
        ),
        (
            PublishAttemptOutcome::RefusedCollision {
                collisions: vec![Collision::new(
                    PathBuf::from("out"),
                    NodeState::File,
                    NodeState::Directory,
                )],
            },
            Disposition::ExecutionFailed,
        ),
        (
            PublishAttemptOutcome::Partial {
                created: vec![PathBuf::from("out")],
                refusal: Refusal::at(PathBuf::from("out/one"), "refused".to_owned()),
            },
            Disposition::PublishAmbiguous,
        ),
        (
            PublishAttemptOutcome::Partial {
                created: Vec::new(),
                refusal: Refusal::at(PathBuf::from("out"), "refused".to_owned()),
            },
            Disposition::PublishAmbiguous,
        ),
    ];
    let mut seen: Vec<&'static str> = Vec::new();
    for (outcome, expected) in rows {
        let shape = outcome.keyword();
        assert_eq!(publish_disposition(&outcome), expected, "for {shape}");
        seen.push(shape);
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen,
        ["created", "partial", "refused_collision"],
        "every outcome the vocabulary admits has a row"
    );
}

/// Force preserves before it destroys, and the preservation is the whole
/// destination rather than whatever the project's `[capture]` grant would
/// have taken (D5): the data-loss law is not a grant, and a grant that
/// could make somebody's file unrecoverable would not be a boundary at all.
#[test]
fn force_preserves_the_whole_destination_before_it_replaces_anything() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("kept.txt", Laid::File(b"new\n"))]);
    // `target/` and `node_modules/` are the kind of thing a project's
    // Capture grant routinely excludes. Preservation takes them anyway.
    let destination = bench.destination(
        "out",
        &[
            ("kept.txt", Laid::File(b"old\n")),
            ("target/artifact", Laid::File(b"excluded\n")),
            ("node_modules/dep.js", Laid::File(b"also excluded\n")),
        ],
    );

    let applied = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    assert_eq!(applied.outcome().keyword(), "applied");

    let preserved = applied
        .record()
        .preserved_pre_state()
        .expect("a displacing attempt records what it displaced");
    let before = projected(&bench.store, &preserved).expect("the pre-state reads back");
    for path in ["kept.txt", "target/artifact", "node_modules/dep.js"] {
        assert!(
            before.contains_key(Path::new(path)),
            "preservation is grant-independent, so it holds {path}: {before:?}"
        );
    }

    // And the preserved tree is the *prior* content, not the new one.
    let restored = TempDir::new().expect("a temporary root");
    publish_safe(
        &preserved,
        &restored.path().join("was"),
        authority(),
        &bench.store,
        &bench.cache(),
        &bench.registry,
    )
    .expect("the pre-state publishes back");
    assert_eq!(
        fs::read(restored.path().join("was/kept.txt")).expect("the restored file"),
        b"old\n"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A preservation that cannot be made refuses the whole attempt with the
/// destination untouched. A fifo is the case: no tree can represent one, so
/// the pre-state cannot be made recoverable, so nothing may be displaced.
#[test]
fn a_destination_whose_pre_state_cannot_be_preserved_is_refused_unmutated() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"new\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"old\n"))]);
    let fifo = destination.join("pipe");
    posix::unistd::mkfifo(&fifo, posix::sys::stat::Mode::from_bits_truncate(0o644))
        .expect("the fixture fifo");

    let before = state(&destination);
    let refused = bench
        .force(&target, None, &destination)
        .expect_err("an unrepresentable node refuses the transition");
    assert_eq!(failure(&refused), "destination");
    assert!(
        refused.to_string().contains("could not be preserved"),
        "{refused}"
    );
    assert_eq!(state(&destination), before, "nothing was displaced");
    assert!(bench.registry.is_empty(), "no attempt was made");
}

/// §14, in both halves. Without a base, force has no recorded statement
/// that anything *was* managed, so it replaces and creates and deletes
/// nothing. With one, a managed path the target no longer names may go —
/// and a destination-only file that was never in the transition survives
/// either way.
#[test]
fn force_deletes_only_managed_paths_and_only_with_a_base() {
    let bench = Bench::new();
    let base = tree_of(
        &bench.store,
        &[
            ("kept.txt", Laid::File(b"base\n")),
            ("retired.txt", Laid::File(b"retired\n")),
        ],
    );
    let target = tree_of(&bench.store, &[("kept.txt", Laid::File(b"target\n"))]);
    let laid = [
        ("kept.txt", Laid::File(b"local\n")),
        ("retired.txt", Laid::File(b"retired\n")),
        ("mine.txt", Laid::File(b"disjoint\n")),
        // An empty destination-only directory: no recorded state names it,
        // so no transition may reach it either.
        ("mine", Laid::Directory),
    ];

    let unbased = bench.destination("unbased", &laid);
    let applied = bench
        .force(&target, None, &unbased)
        .expect("the attempt completes");
    let outcome = applied.outcome();
    assert!(
        outcome.removed().is_empty(),
        "force without a base deletes nothing: {outcome:?}"
    );
    assert_eq!(fs::read(unbased.join("kept.txt")).unwrap(), b"target\n");
    assert!(
        unbased.join("retired.txt").exists(),
        "a managed path with no base survives"
    );
    assert!(
        unbased.join("mine.txt").exists(),
        "a disjoint file survives"
    );

    let based = bench.destination("based", &laid);
    let applied = bench
        .force(&target, Some(&base), &based)
        .expect("the attempt completes");
    assert_eq!(
        applied.outcome().removed(),
        [based.join("retired.txt")],
        "a managed path the target no longer names goes"
    );
    assert_eq!(applied.outcome().replaced(), [based.join("kept.txt")]);
    assert!(!based.join("retired.txt").exists());
    assert!(
        based.join("mine.txt").exists(),
        "a destination-only file outside the managed transition always survives (§14)"
    );
    assert!(
        based.join("mine").is_dir(),
        "directory or file, it is not managed"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// The identity a publication reads about itself, substituted.
///
/// Every node these tests create belongs to the process that created them,
/// so the case the ownership law exists for — a destination somebody else
/// owns — cannot be staged on a real filesystem here. The publisher is a
/// reading rather than a syscall, so it is the reading that is moved.
fn publishing_as(user: u32, group: u32, groups: Vec<u32>) {
    PUBLISHER.with(|slot| {
        *slot.borrow_mut() = Some(Publisher {
            user,
            group,
            groups,
        });
    });
}

/// Whatever the destination directory holds beside the paths a target
/// names, which is where anything left standing by a refusal shows up.
fn beside(destination: &Path) -> Vec<String> {
    fs::read_dir(destination)
        .expect("the destination lists")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.contains(".giwri-publish."))
        .collect()
}

/// A destination another user owns is refused, and nothing is moved.
///
/// Preservation-first replacement stages a new node and renames it over
/// the old one, so the node standing at the destination afterwards belongs
/// to whoever published it. §2.4 gives publication no authority to change
/// who a destination belongs to, and the only way to honour that is to
/// refuse before the displacement rather than to hand the path a new
/// owner and record it as an update.
#[test]
fn a_destination_another_user_owns_is_refused_before_it_is_displaced() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
    let stranger = geteuid().as_raw().wrapping_add(1);
    publishing_as(stranger, getegid().as_raw(), vec![getegid().as_raw()]);

    let outcome = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");

    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted", "{reported:?}");
    let refusal = reported.refusal().expect("a reverted outcome says why");
    assert!(
        refusal.message().contains("belongs to user"),
        "the refusal names the ownership it would have changed: {refusal:?}"
    );
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"before\n",
        "the destination is exactly as it was found"
    );
    let staged = beside(&destination);
    assert!(
        staged.is_empty(),
        "and nothing was staged beside it: {staged:?}"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A directory intended where another user's file stands is refused the
/// same way: the law is about the node at the destination, not the shape
/// of its replacement.
///
/// A directory is made in place rather than staged, but the displacement
/// of what stood there is the same displacement, and a directory created
/// by the publisher belongs to the publisher just as a staged file does.
#[test]
fn a_directory_over_another_users_file_is_refused_before_it_is_displaced() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one", Laid::Directory)]);
    let destination = bench.destination("out", &[("one", Laid::File(b"before\n"))]);
    let stranger = geteuid().as_raw().wrapping_add(1);
    publishing_as(stranger, getegid().as_raw(), vec![getegid().as_raw()]);

    let outcome = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");

    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted", "{reported:?}");
    let refusal = reported.refusal().expect("a reverted outcome says why");
    assert!(
        refusal.message().contains("belongs to user"),
        "the refusal names the ownership it would have changed: {refusal:?}"
    );
    assert_eq!(
        fs::read(destination.join("one")).unwrap(),
        b"before\n",
        "the file is exactly as it was found"
    );
    let staged = beside(&destination);
    assert!(staged.is_empty(), "and nothing was moved aside: {staged:?}");
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A directory replacing a file under a group the publisher belongs to is
/// given that group, exactly as a staged leaf would be.
#[test]
fn a_directory_over_a_file_carries_the_group_the_file_stood_under() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one", Laid::Directory)]);
    let destination = bench.destination("out", &[("one", Laid::File(b"before\n"))]);
    let held = fs::metadata(destination.join("one")).unwrap().gid();
    publishing_as(geteuid().as_raw(), held.wrapping_add(1), vec![held]);

    let outcome = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");

    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "applied", "{reported:?}");
    assert!(destination.join("one").is_dir(), "a directory stands there");
    assert_eq!(
        fs::metadata(destination.join("one")).unwrap().gid(),
        held,
        "under the group the file stood under before"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A group the host will not put on the new directory reverts the whole
/// attempt: the directory this attempt made is removed and the file it
/// displaced is put back.
#[test]
fn a_directory_group_restoration_the_host_refuses_reverts_the_whole_attempt() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one", Laid::Directory)]);
    let destination = bench.destination("out", &[("one", Laid::File(b"before\n"))]);
    let held = fs::metadata(destination.join("one")).unwrap().gid();
    publishing_as(geteuid().as_raw(), held.wrapping_add(1), vec![held]);
    REFUSED_GROUP.with(|refused| refused.set(true));

    let outcome = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    REFUSED_GROUP.with(|refused| refused.set(false));

    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted", "{reported:?}");
    assert_eq!(
        fs::read(destination.join("one")).unwrap(),
        b"before\n",
        "the file is back where it stood"
    );
    let staged = beside(&destination);
    assert!(staged.is_empty(), "and nothing is left aside: {staged:?}");
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A destination standing under a group the publisher belongs to keeps
/// that group.
///
/// The replacement is created under the publisher's own group, so a
/// destination whose group differs would silently change group on every
/// content update. An owner may hand a node it owns to any group it
/// belongs to, which preserves rather than exercises authority — and it
/// happens on the staged node, before the rename, so the destination name
/// never holds a node under the wrong group at all.
#[test]
fn a_destination_group_the_publisher_belongs_to_is_carried_onto_the_replacement() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
    let held = fs::metadata(destination.join("one.txt")).unwrap().gid();
    // A publisher whose own group is not the destination's, but which
    // belongs to the destination's.
    publishing_as(geteuid().as_raw(), held.wrapping_add(1), vec![held]);

    let outcome = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");

    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "applied", "{reported:?}");
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"target\n",
        "the content the caller asked for is what stands there"
    );
    assert_eq!(
        fs::metadata(destination.join("one.txt")).unwrap().gid(),
        held,
        "under the group the destination stood under before"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A destination standing under a group the publisher does not belong to
/// is refused, and nothing is moved.
#[test]
fn a_destination_group_the_publisher_cannot_set_is_refused_before_it_is_displaced() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
    let held = fs::metadata(destination.join("one.txt")).unwrap().gid();
    publishing_as(geteuid().as_raw(), held.wrapping_add(1), Vec::new());

    let outcome = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");

    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted", "{reported:?}");
    let refusal = reported.refusal().expect("a reverted outcome says why");
    assert!(
        refusal.message().contains("belongs to group"),
        "the refusal names the group it could not carry: {refusal:?}"
    );
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"before\n",
        "the destination is exactly as it was found"
    );
    let staged = beside(&destination);
    assert!(
        staged.is_empty(),
        "and nothing was staged beside it: {staged:?}"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A group restoration the host refuses stops the attempt, and the
/// rollback puts back both the staged node and the displaced one.
///
/// The membership answer is taken before anything moves, so this is the
/// host's refusal rather than the publisher's — a read-only filesystem, or
/// a group revoked between the answer and the call. It arrives before the
/// rename either way, so no destination ever holds a node under a group it
/// was not given.
#[test]
fn a_group_restoration_the_host_refuses_reverts_the_whole_attempt() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
    let held = fs::metadata(destination.join("one.txt")).unwrap().gid();
    publishing_as(geteuid().as_raw(), held.wrapping_add(1), vec![held]);
    REFUSED_GROUP.with(|refused| refused.set(true));

    let outcome = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    REFUSED_GROUP.with(|refused| refused.set(false));

    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted", "{reported:?}");
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"before\n",
        "the destination is exactly as it was found"
    );
    let staged = beside(&destination);
    assert!(
        staged.is_empty(),
        "and neither the staged node nor the displaced one was left: {staged:?}"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// §2.4's table, row by row, over nodes that already exist. GIWRI owns the
/// bits its flags speak to and the host owns everything else — so a
/// narrower host declaration survives, a contradicted flag is corrected on
/// the governed bits alone, an existing directory is left exactly as found,
/// and a symbolic link carries no access state to merge at all.
#[test]
fn replacement_adjusts_only_the_access_bits_the_flags_govern() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("narrow-x", Laid::Executable(b"x\n")),
            ("narrow-plain", Laid::File(b"plain\n")),
            ("widen-x", Laid::Executable(b"x\n")),
            ("dir/inside", Laid::File(b"inside\n")),
            ("link", Laid::Link("narrow-plain")),
        ],
    );
    let destination = bench.destination(
        "out",
        &[
            ("narrow-x", Laid::File(b"old\n")),
            ("narrow-plain", Laid::File(b"old\n")),
            ("widen-x", Laid::File(b"old\n")),
            ("dir/inside", Laid::File(b"old\n")),
            ("link", Laid::File(b"old\n")),
        ],
    );
    for (name, mode) in [
        ("narrow-x", 0o750),
        ("narrow-plain", 0o750),
        ("widen-x", 0o640),
    ] {
        fs::set_permissions(destination.join(name), fs::Permissions::from_mode(mode))
            .expect("the host's own declaration");
    }
    fs::set_permissions(destination.join("dir"), fs::Permissions::from_mode(0o701))
        .expect("the host's own directory mode");
    let owner = fs::metadata(destination.join("narrow-x")).unwrap().uid();

    bench
        .force(&target, None, &destination)
        .expect("the attempt completes");

    let mode_of = |name: &str| {
        fs::symlink_metadata(destination.join(name))
            .expect("the node")
            .permissions()
            .mode()
            & 0o7777
    };
    // Narrower than or equal to what the flag requires: preserved whole.
    assert_eq!(mode_of("narrow-x"), 0o750, "0750 + executable stays 0750");
    // Contradicted: corrected on the governed bits only.
    assert_eq!(
        mode_of("narrow-plain"),
        0o640,
        "0750 + non-executable becomes 0640"
    );
    assert_eq!(
        mode_of("widen-x"),
        0o740,
        "0640 + executable corrects owner-execute and nothing else"
    );
    // A directory records no flag at all, so it is left as found.
    assert_eq!(
        mode_of("dir"),
        0o701,
        "an existing directory is left as found"
    );
    // A symbolic link carries no access state.
    assert_eq!(
        fs::read_link(destination.join("link")).expect("the link"),
        Path::new("narrow-plain")
    );
    // Ownership is never touched.
    assert_eq!(
        fs::metadata(destination.join("narrow-x")).unwrap().uid(),
        owner,
        "the engine has no authority over ownership and never exercises one"
    );
}

/// A node this process may not chmod is a recorded refusal rather than a
/// `chown`, and rather than a silent success over a mode that did not land.
#[test]
fn a_node_whose_access_state_cannot_be_read_is_a_refusal_and_never_a_chown() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("sealed/one.txt", Laid::File(b"new\n"))]);
    let destination = bench.destination("out", &[("sealed/one.txt", Laid::File(b"old\n"))]);
    let sealed = destination.join("sealed");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o500)).expect("sealed");

    let outcome = bench.force(&target, None, &destination);
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
    let outcome = outcome.expect("a refusal inside the apply is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(
        reported.keyword(),
        "reverted",
        "an unwritable node stops the apply and the rollback puts everything back: \
             {reported:?}"
    );
    assert_eq!(
        fs::read(sealed.join("one.txt")).expect("the node is still there"),
        b"old\n",
        "the destination holds exactly what it held"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// The engine's own storage is never publishable destination state, and the
/// refusal is before preservation — a preservation walk over a destination
/// containing the project would read the content store into itself, and
/// force could then delete the engine out from under the attempt recording
/// the deletion.
#[test]
fn a_destination_that_is_holds_or_lies_in_the_engine_root_is_refused_before_preservation() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"new\n"))]);
    let engine = bench.project().join(".giwri");
    fs::create_dir_all(engine.join("objects")).expect("the fixture engine root");
    // Reached under a name that does not spell the reserved segment: the
    // shared approach refuses the literal `.giwri` spelling outright, so
    // the *containment* law is what a link like this one is left to, and
    // this is the destination that proves it still holds.
    let alias = bench.project().join("alias");
    std::os::unix::fs::symlink(&engine, &alias).expect("the fixture link");

    for (destination, expected) in [
        (
            engine.clone(),
            "destination spells an engine-reserved segment",
        ),
        (
            engine.join("objects"),
            "destination spells an engine-reserved segment",
        ),
        (alias.clone(), "is the project's engine-private root"),
        (
            alias.join("objects"),
            "lies beneath the project's engine-private root",
        ),
        (
            bench.project().to_path_buf(),
            "contains the project's engine-private root",
        ),
    ] {
        let refused = bench
            .force(&target, None, &destination)
            .expect_err("engine state is not a destination");
        assert_eq!(failure(&refused), "destination");
        assert!(refused.to_string().contains(expected), "{refused}");
    }
    assert!(bench.registry.is_empty(), "no attempt was made");
    assert!(
        engine.join("objects").exists(),
        "the engine root is exactly as it was"
    );
}

/// A project laid out as `entries` beside engine state, Git state, and files
/// no operand names, with a merge's base and target.
fn root_bench(
    base: &[(&str, Laid)],
    target: &[(&str, Laid)],
    entries: &[(&str, Laid)],
) -> (Bench, ContentDigest, ContentDigest) {
    let bench = Bench::new();
    let (base, target) = (tree_of(&bench.store, base), tree_of(&bench.store, target));
    lay_out(bench.project(), entries);
    lay_out(
        bench.project(),
        &[
            (".git/HEAD", Laid::File(b"ref: refs/heads/main\n")),
            (".giwri/store/x", Laid::File(b"engine private\n")),
            (".env", Laid::File(b"SECRET=1\n")),
            ("target/debug/app", Laid::File(b"build output\n")),
        ],
    );
    (bench, base, target)
}

/// What no merge may read, store, or change in a project root.
fn assert_private_state_untouched(bench: &Bench, preserved: ContentDigest) {
    for (path, bytes) in [
        (".git/HEAD", &b"ref: refs/heads/main\n"[..]),
        (".giwri/store/x", b"engine private\n"),
        (".env", b"SECRET=1\n"),
        ("target/debug/app", b"build output\n"),
    ] {
        assert_eq!(fs::read(bench.project().join(path)).unwrap(), bytes);
        let value = ContentDigest::compute(DigestDomain::FileContent, bytes);
        assert!(
            bench.store.load(&value).is_err(),
            "{path} never reaches the store"
        );
    }
    let before = projected(&bench.store, &preserved).expect("the pre-state reads back");
    for private in [".git", ".giwri", ".env", "target"] {
        assert!(before.keys().all(|path| !path.starts_with(private)));
    }
}

/// The project's own root is a merge destination (§13.2). Only the paths the
/// base and target name are read, preserved and changed: engine and Git state,
/// a secret and a build tree are neither stored nor touched, and an edit the
/// target did not make stands.
#[test]
fn a_merge_into_the_project_root_touches_only_the_paths_it_manages() {
    let (bench, base, target) = root_bench(
        &[
            ("src/lib.rs", Laid::File(b"old\n")),
            ("src/mine.rs", Laid::File(b"base\n")),
            ("src/gone.rs", Laid::File(b"gone\n")),
        ],
        &[
            ("src/lib.rs", Laid::File(b"new\n")),
            ("src/mine.rs", Laid::File(b"base\n")),
            ("src/added.rs", Laid::File(b"added\n")),
        ],
        &[
            ("src/lib.rs", Laid::File(b"old\n")),
            ("src/mine.rs", Laid::File(b"my edit\n")),
            ("src/gone.rs", Laid::File(b"gone\n")),
            ("src/note.txt", Laid::File(b"unmanaged\n")),
        ],
    );
    let project = bench.project().to_path_buf();
    let applied = bench
        .merge(&target, &base, &project)
        .expect("the project root is a merge destination");
    assert_eq!(applied.outcome().keyword(), "applied");
    let read = |path: &str| fs::read(project.join(path)).unwrap();
    assert_eq!(read("src/lib.rs"), b"new\n");
    assert_eq!(read("src/mine.rs"), b"my edit\n");
    assert_eq!(read("src/added.rs"), b"added\n");
    assert_eq!(read("src/note.txt"), b"unmanaged\n");
    assert!(!project.join("src/gone.rs").exists());
    assert_private_state_untouched(
        &bench,
        applied.record().preserved_pre_state().expect("preserved"),
    );
}

/// A conflict at the project root leaves every file as it was found.
#[test]
fn a_conflicted_merge_into_the_project_root_changes_nothing() {
    let (bench, base, target) = root_bench(
        &[("a.txt", Laid::File(b"base\n"))],
        &[
            ("a.txt", Laid::File(b"theirs\n")),
            ("b.txt", Laid::File(b"new\n")),
        ],
        &[("a.txt", Laid::File(b"mine\n"))],
    );
    let project = bench.project().to_path_buf();
    let refused = bench
        .merge(&target, &base, &project)
        .expect("a conflict is an outcome");
    assert_eq!(refused.outcome().keyword(), "merge_conflicted");
    assert_eq!(fs::read(project.join("a.txt")).unwrap(), b"mine\n");
    assert!(!project.join("b.txt").exists());
    assert_private_state_untouched(
        &bench,
        refused.record().preserved_pre_state().expect("preserved"),
    );
}

/// A directory the target deleted stays when it still holds something the
/// merge does not manage, and nothing in it moves. The rule is the same at the
/// project root, where such a node is known only by its name.
#[test]
fn a_deleted_directory_that_holds_an_unmanaged_file_stays() {
    let base = [
        ("old/a.txt", Laid::File(b"a\n")),
        ("old/deep/b.txt", Laid::File(b"b\n")),
        ("keep.txt", Laid::File(b"k\n")),
    ];
    let present = [
        ("old/a.txt", Laid::File(b"a\n")),
        ("old/deep/b.txt", Laid::File(b"b\n")),
        ("old/deep/mine.txt", Laid::File(b"mine\n")),
        ("keep.txt", Laid::File(b"k\n")),
    ];
    let (bench, base, target) = root_bench(&base, &[("keep.txt", Laid::File(b"k\n"))], &present);
    let elsewhere = bench.destination("elsewhere", &present);
    let forced = bench.destination("forced", &present);
    let project = bench.project().to_path_buf();
    for (at, outcome) in [
        (&elsewhere, bench.merge(&target, &base, &elsewhere)),
        (&project, bench.merge(&target, &base, &project)),
        (&forced, bench.force(&target, Some(&base), &forced)),
    ] {
        let outcome = outcome.expect("the attempt completes");
        assert_eq!(outcome.outcome().keyword(), "applied");
        assert_eq!(fs::read(at.join("old/deep/mine.txt")).unwrap(), b"mine\n");
        assert!(!at.join("old/a.txt").exists());
        assert!(!at.join("old/deep/b.txt").exists());
        assert_eq!(fs::read_dir(at.join("old")).unwrap().count(), 1);
    }
}

/// A target that makes a leaf of a directory conflicts when the directory
/// holds something the merge does not manage: applying it would move that away.
#[test]
fn a_directory_becoming_a_file_over_an_unmanaged_file_conflicts() {
    let (bench, base, target) = root_bench(
        &[("thing/a.txt", Laid::File(b"a\n"))],
        &[("thing", Laid::File(b"now a file\n"))],
        &[
            ("thing/a.txt", Laid::File(b"a\n")),
            ("thing/mine.txt", Laid::File(b"mine\n")),
        ],
    );
    let project = bench.project().to_path_buf();
    let refused = bench
        .merge(&target, &base, &project)
        .expect("a conflict is an outcome");
    let PublishAttemptOutcome::MergeConflicted { conflicts } = refused.outcome() else {
        panic!("{:?}", refused.outcome());
    };
    let [conflict] = conflicts.as_slice() else {
        panic!("{conflicts:?}");
    };
    assert_eq!(conflict.path(), Path::new("thing/mine.txt"));
    assert_eq!(conflict.target(), NodeState::File);
    assert_eq!(conflict.destination(), NodeState::File);
    assert_eq!(fs::read(project.join("thing/mine.txt")).unwrap(), b"mine\n");
}

/// A destination that contains a whole *other* project is ordinary content
/// — except for that project's engine-private storage, which the
/// operator-anchored walk refuses at every depth rather than reading as
/// somebody else's files.
#[test]
fn a_destination_holding_another_project_never_reads_its_engine_state() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("marker.txt", Laid::File(b"new\n"))]);
    let destination = bench.destination(
        "out",
        &[
            ("marker.txt", Laid::File(b"old\n")),
            ("nested/README.md", Laid::File(b"content\n")),
            ("nested/.giwri/objects/x", Laid::File(b"engine private\n")),
            ("nested/.git/HEAD", Laid::File(b"ref: refs/heads/main\n")),
        ],
    );

    let applied = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    let before = projected(
        &bench.store,
        &applied.record().preserved_pre_state().expect("preserved"),
    )
    .expect("the pre-state reads back");
    assert!(before.contains_key(Path::new("nested/README.md")));
    for reserved in ["nested/.giwri", "nested/.git"] {
        assert!(
            before.keys().all(|path| !path.starts_with(reserved)),
            "the operator-anchored walk never enters {reserved}: {before:?}"
        );
    }
    // And nothing beneath them was touched either.
    assert!(destination.join("nested/.giwri/objects/x").exists());
    assert!(destination.join("nested/.git/HEAD").exists());
}

/// Three-way resolution, one assertion per row of §1.3, plus the kind
/// conflict and the structural one. The destination is untouched whenever
/// anything conflicts, and every operand stays preserved.
#[test]
fn merge_resolves_each_row_and_a_conflict_mutates_nothing() {
    let bench = Bench::new();
    let (base, target, laid) = merge_operands(&bench);
    let conflicting = bench.destination("conflicting", &laid);
    let before = state(&conflicting);
    let outcome = bench
        .merge(&target, &base, &conflicting)
        .expect("a conflict is an outcome");
    assert_eq!(outcome.outcome().keyword(), "merge_conflicted");
    assert_eq!(
        outcome
            .outcome()
            .conflicts()
            .iter()
            .map(|conflict| conflict.path().to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        ["both-moved.txt"],
        "only the path both sides moved differently"
    );
    assert_eq!(state(&conflicting), before, "the destination is untouched");
    assert!(
        outcome.record().merged_result().is_none(),
        "a conflict produces no merged tree"
    );
    assert!(
        outcome.record().preserved_pre_state().is_some(),
        "every operand is preserved, the destination's included"
    );

    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// The same three operands with the one conflict resolved by hand, so every
/// resolvable row lands and the destination-only file still stands.
#[test]
fn merge_applies_every_resolvable_row_and_leaves_the_disjoint_file_alone() {
    let bench = Bench::new();
    let (base, target, laid) = merge_operands(&bench);
    let resolvable = bench.destination(
        "resolvable",
        &laid
            .iter()
            .copied()
            .map(|(path, laid)| {
                if path == "both-moved.txt" {
                    (path, Laid::File(b"base\n"))
                } else {
                    (path, laid)
                }
            })
            .collect::<Vec<_>>(),
    );
    let applied = bench
        .merge(&target, &base, &resolvable)
        .expect("the attempt completes");
    assert_eq!(applied.outcome().keyword(), "applied");
    let held = |name: &str| fs::read(resolvable.join(name)).ok();
    assert_eq!(held("agreed.txt").as_deref(), Some(&b"same\n"[..]));
    assert_eq!(
        held("target-moved.txt").as_deref(),
        Some(&b"target\n"[..]),
        "changed on the target side alone"
    );
    assert_eq!(
        held("destination-moved.txt").as_deref(),
        Some(&b"destination\n"[..]),
        "changed on the destination side alone"
    );
    assert_eq!(
        held("both-moved.txt").as_deref(),
        Some(&b"target\n"[..]),
        "the destination is back at base, so the target's move lands"
    );
    assert_eq!(
        held("new-from-target.txt").as_deref(),
        Some(&b"target\n"[..])
    );
    assert_eq!(
        held("target-removed.txt"),
        None,
        "removed on the target side alone"
    );
    assert_eq!(
        held("mine.txt").as_deref(),
        Some(&b"disjoint\n"[..]),
        "a destination-only file is absent from both base and target, so it stands"
    );
    assert!(
        applied.record().merged_result().is_some(),
        "a resolution produces R18"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// The merged tree `R18` is GIWRI state before the destination is mutated
/// toward it, and exists whatever becomes of that mutation (§13.2, §16).
#[test]
fn the_merged_result_is_immutable_before_the_destination_is_mutated() {
    let bench = Bench::new();
    let base = tree_of(&bench.store, &[("one.txt", Laid::File(b"base\n"))]);
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"base\n"))]);

    // Every rename refused: the apply cannot begin, so anything durable
    // after this was made durable strictly before the mutation.
    let outcome = bench
        .through(
            PublicationMode::Merge,
            &target,
            Some(&base),
            &destination,
            &Scripted::refusing_every_rename(),
        )
        .expect("a stopped apply is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted");
    let cross_device = reported
        .refusal()
        .is_some_and(|refusal| refusal.message().contains("Invalid cross-device link"));
    assert!(
        cross_device,
        "the seam's own refusal is what stopped it: {reported:?}"
    );
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"base\n",
        "the destination is exactly as it was found"
    );
    let merged = outcome
        .record()
        .merged_result()
        .expect("R18 was recorded before the mutation was attempted");
    let projection = projected(&bench.store, &merged).expect("R18 is durable");
    assert_eq!(
        projection.keys().collect::<Vec<_>>(),
        [Path::new("one.txt")],
        "R18 exists independently of whether the mutation resolved"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// `EXDEV`, as the seam states it.
const EXDEV: i32 = 18;
/// `ENOTEMPTY`, likewise.
const ENOTEMPTY: i32 = 39;

/// What a scripted seam does to a rename once it has performed it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    /// Rewrite what landed, as an outside writer would.
    Rewrite,
    /// Set the execute bit on what landed.
    MakeExecutable,
    /// Put a file back at the name the rename vacated.
    Refill,
    /// Remove what landed, so the very next proof finds nothing.
    Vanish,
}

/// A rename/unlink seam that can be told exactly where to fail, whether to
/// let a concurrent writer take a rollback path back, what to do to a node
/// once it has landed, and whether to refuse removals.
///
/// None of it is reachable through permissions: every rename a displacing
/// publication performs is inside one directory on one filesystem, which is
/// the whole point of staging beside the destination. So the arms that
/// describe what happens when one of them fails anyway are exercised by
/// substitution.
struct Scripted {
    seen: std::cell::Cell<usize>,
    stop_at: Option<usize>,
    after: Option<(usize, After)>,
    errno: i32,
    occupy_on_stop: bool,
    occupy_restores: std::cell::Cell<bool>,
    refuse_removals: std::cell::Cell<bool>,
    /// Refuses only the removal of directories, which is what an unwind of
    /// created destination ancestors is made of — while leaving a
    /// rollback's own removal of the leaves it placed alone.
    refuse_directory_removals: std::cell::Cell<bool>,
    /// Before performing rename `index`, replace whatever displaced
    /// staging node stands in the destination — the settlement window's
    /// concurrent writer.
    tamper_displaced_before: std::cell::Cell<Option<usize>>,
    swap_at: std::cell::Cell<Option<(PathBuf, PathBuf)>>,
    swap_before_displace: std::cell::Cell<Option<usize>>,
    /// Reports every atomic exchange as unavailable, so the fallback half
    /// of the acquire protocol can be driven on a filesystem that has the
    /// operation. A `RENAME_EXCHANGE` a test cannot take away is a fallback
    /// path nothing ever runs.
    without_exchange: bool,
    /// Replaces this attempt's own placeholder just before it is cleared —
    /// the one window the acquire protocol cannot make atomic.
    swap_before_vacating: std::cell::Cell<bool>,
    /// A scripted outside write held over until the destination name it
    /// acts on has actually been freed. A displacement frees that name at
    /// its end rather than at its move, so a writer scripted to put
    /// something back there has to arrive then.
    held_over: std::cell::Cell<Option<After>>,
    /// How many exchanges are left before the operation reports itself
    /// absent — a filesystem that loses its exchange between an acquire and
    /// the restore that relies on it, which is the one way that reliance
    /// can be put to the test.
    exchanges_left: std::cell::Cell<Option<usize>>,
    /// Replaces whatever stands at the *source* of the move numbered here,
    /// immediately before that move runs.
    ///
    /// Named by move number and by the name the move itself addresses, so
    /// there is nothing for it to pick wrongly. Its predecessor searched
    /// the directory for an entry whose spelling looked displaced, which
    /// stopped being a single entry the moment the acquire protocol staged
    /// an already-staged node — and a seam that can select either of two
    /// entries is a race written into the test rather than into the code.
    replaced_before: std::cell::Cell<Option<usize>>,
    /// A directory this attempt created, removed and remade by somebody
    /// else before the next move — a different object standing at the same
    /// name, empty and therefore removable, which is the whole of the
    /// danger a directory with no identity proof was in.
    recreated_at: std::cell::Cell<Option<PathBuf>>,
}

impl Scripted {
    fn new() -> Self {
        Self {
            seen: std::cell::Cell::new(0),
            stop_at: None,
            after: None,
            errno: ENOTEMPTY,
            occupy_on_stop: false,
            occupy_restores: std::cell::Cell::new(false),
            refuse_removals: std::cell::Cell::new(false),
            refuse_directory_removals: std::cell::Cell::new(false),
            tamper_displaced_before: std::cell::Cell::new(None),
            swap_at: std::cell::Cell::new(None),
            swap_before_displace: std::cell::Cell::new(None),
            without_exchange: false,
            swap_before_vacating: std::cell::Cell::new(false),
            held_over: std::cell::Cell::new(None),
            recreated_at: std::cell::Cell::new(None),
            replaced_before: std::cell::Cell::new(None),
            exchanges_left: std::cell::Cell::new(None),
        }
    }

    /// Whether the script stops the move numbered `index`, and the
    /// bookkeeping that goes with stopping it.
    fn stops(&self, index: usize) -> bool {
        if self.stop_at != Some(index) {
            return false;
        }
        if self.occupy_on_stop {
            self.occupy_restores.set(true);
        }
        true
    }

    /// Takes this move's turn in the script and runs whatever the script
    /// stages before a move of that number.
    ///
    /// Shared by both primitives that move a name, so a script written in
    /// move numbers means the same thing whichever one the protocol
    /// reaches for.
    fn claim(&self, directory: &Directory, source: &OsStr) -> usize {
        let index = self.seen.get();
        self.seen.set(index + 1);
        if self.replaced_before.get() == Some(index) {
            self.replaced_before.set(None);
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = directory.remove(source, false);
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = directory.create_file(source, b"a stranger's node\n", 0o644);
        }
        if self.tamper_displaced_before.get() == Some(index) {
            self.tamper_displaced_before.set(None);
            let displaced = directory.entry_names().ok().and_then(|names| {
                names
                    .into_iter()
                    .find(|name| name.to_string_lossy().contains(".displaced."))
            });
            if let Some(name) = displaced {
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.remove(&name, false);
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.create_file(&name, b"a stranger's node\n", 0o644);
            }
        }
        if let Some(path) = self.recreated_at.take() {
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = fs::remove_dir_all(&path);
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = fs::create_dir(&path);
        }
        if let Some((path, elsewhere)) = self.swap_at.take() {
            // A component the walk already descended, renamed away and
            // replaced by a link to somewhere else entirely. The directory
            // itself is still there under its new name — and still the one
            // the apply is holding open, which is what the assertions are
            // about.
            let moved = path.with_extension("moved");
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = fs::rename(&path, &moved);
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = std::os::unix::fs::symlink(&elsewhere, &path);
        }
        index
    }

    /// The same script on a filesystem with no atomic exchange.
    fn without_exchange(self) -> Self {
        Self {
            without_exchange: true,
            ..self
        }
    }

    fn stopping_at(index: usize) -> Self {
        Self {
            stop_at: Some(index),
            ..Self::new()
        }
    }

    /// A seam that refuses the very first rename, so the apply cannot
    /// begin at all — which is what makes "`R18` is durable before the
    /// destination is mutated" something a test can state rather than
    /// assert about an ordering it cannot see. `EXDEV` is the refusal,
    /// because a cross-device rename is exactly what staging beside the
    /// destination exists to make impossible.
    fn refusing_every_rename() -> Self {
        Self {
            stop_at: Some(0),
            errno: EXDEV,
            ..Self::new()
        }
    }

    fn after(index: usize, what: After) -> Self {
        Self {
            after: Some((index, what)),
            ..Self::new()
        }
    }

    /// Stops at `index` and, from then on, has a concurrent writer take
    /// every rollback path back just before the restore reaches it.
    fn stopping_with_occupied_rollback(index: usize) -> Self {
        Self {
            stop_at: Some(index),
            occupy_on_stop: true,
            ..Self::new()
        }
    }

    fn swapping_before_displace(index: usize) -> Self {
        Self {
            swap_before_displace: std::cell::Cell::new(Some(index)),
            ..Self::new()
        }
    }
}

impl Mutations for Scripted {
    fn exchange(
        &self,
        directory: &Directory,
        a: &OsStr,
        b: &OsStr,
    ) -> io::Result<giwri_threshold::anchored_walk::Exchanged> {
        let spent = match self.exchanges_left.get() {
            Some(0) => true,
            Some(left) => {
                self.exchanges_left.set(Some(left - 1));
                false
            }
            None => false,
        };
        if self.without_exchange || spent {
            // No bookkeeping: the fallback the caller takes from here does
            // its own move through `rename`, which counts it.
            return Ok(giwri_threshold::anchored_walk::Exchanged::Unsupported);
        }
        // An exchange *is* a move, and every script here is written in
        // moves — so it takes its turn in the same sequence renames do, or
        // a script that stops the third move would stop a different third
        // move depending on which primitive the protocol reached for.
        let index = self.claim(directory, a);
        if self.stops(index) {
            return Err(io::Error::from_raw_os_error(self.errno));
        }
        let done = directory.exchange_within(a, b)?;
        match self.after {
            // A writer that acts on the name being vacated waits until it
            // really is vacated: this attempt's placeholder stands there
            // until the displacement finishes.
            Some((at, After::Refill)) if at == index => {
                self.held_over.set(Some(After::Refill));
            }
            Some((at, what)) if at == index => outside_writer(directory, a, b, what),
            _ => {}
        }
        Ok(done)
    }

    fn after_displacing(&self, directory: &Directory, name: &OsStr) {
        if let Some(what) = self.held_over.take() {
            outside_writer(directory, name, name, what);
        }
    }

    fn before_vacating(&self, directory: &Directory, name: &OsStr) {
        if self.swap_before_vacating.take() {
            // A directory, so the replacement differs from this attempt's
            // placeholder by kind and not only by inode: an inode the
            // kernel hands straight back within one clock tick would
            // otherwise make the swap invisible now and then.
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = directory.remove(name, false);
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = directory.create_directory(name);
        }
    }

    fn before_displace(&self, directory: &Directory, name: &OsStr) {
        if self.swap_before_displace.get() == Some(self.seen.get()) {
            self.swap_before_displace.set(None);
            outside_writer(directory, name, name, After::Rewrite);
        }
    }

    fn rename(&self, directory: &Directory, from: &OsStr, to: &OsStr) -> io::Result<()> {
        let index = self.claim(directory, from);
        if self.stops(index) {
            return Err(io::Error::from_raw_os_error(self.errno));
        }
        if self.occupy_restores.get() {
            // The concurrent writer: the rollback path is taken back
            // between the failure and the restore, and the exclusive
            // rename below is what refuses to write over it.
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = directory.create_file(to, b"a racer's own file\n", 0o644);
        }
        directory.rename_within(from, to)?;
        match self.after {
            Some((at, what)) if at == index => outside_writer(directory, from, to, what),
            _ => {}
        }
        Ok(())
    }

    fn remove(&self, directory: &Directory, name: &OsStr, is_directory: bool) -> io::Result<()> {
        if self.refuse_removals.get() || (is_directory && self.refuse_directory_removals.get()) {
            return Err(io::Error::from_raw_os_error(ENOTEMPTY));
        }
        directory.remove(name, is_directory)
    }
}

/// What somebody who is not GIWRI does to a node the attempt just placed,
/// or to the name it just vacated.
#[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
fn outside_writer(directory: &Directory, from: &OsStr, to: &OsStr, what: After) {
    match what {
        After::Rewrite => {
            let _ = directory.remove(to, false);
            let _ = directory.create_file(to, b"tampered with\n", 0o644);
        }
        After::Vanish => {
            let _ = directory.remove(to, false);
        }
        After::MakeExecutable => {
            // This whole function is the outside writer, and an outside
            // writer's own failures are its own business: every assertion
            // that follows describes what the destination holds rather than
            // what this managed to do to it.
            #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
            let (bytes, _) = directory.read_file(to).unwrap_or_default();
            let _ = directory.remove(to, false);
            let _ = directory.create_file(to, &bytes, 0o755);
        }
        After::Refill => {
            let _ = directory.create_file(from, b"put back by somebody else\n", 0o644);
        }
    }
}

/// A rollback path a concurrent writer has taken back is never written
/// over. The attempt terminalizes ambiguous naming it, and the displaced
/// node stays intact beside it under its staging name.
#[test]
fn a_rollback_path_taken_back_by_a_racer_is_named_rather_than_overwritten() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("a.txt", Laid::File(b"target\n")),
            ("b.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination(
        "out",
        &[
            ("a.txt", Laid::File(b"before\n")),
            ("b.txt", Laid::File(b"before\n")),
        ],
    );

    // Renames 0 and 1 replace `a.txt`; rename 2 displaces `b.txt` and is
    // where the apply stops.
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &Scripted::stopping_with_occupied_rollback(2),
        )
        .expect("an unestablishable rollback is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous");
    assert_eq!(
        reported.displaced(),
        [destination.join("a.txt")],
        "the path whose prior node could not be put back is named"
    );
    let seams_own = reported
        .refusal()
        .is_some_and(|refusal| refusal.message().contains("Directory not empty"));
    assert!(
        seams_own,
        "the refusal that stopped it is the seam's own: {reported:?}"
    );
    assert!(
        reported.created().is_empty()
            && reported.replaced().is_empty()
            && reported.removed().is_empty(),
        "a rolled-back attempt claims no progress"
    );

    // The displaced node is intact beside its path, and nothing removed it.
    let held = contents(&destination);
    let displaced: Vec<_> = held
        .iter()
        .filter(|(path, _)| path.to_string_lossy().contains(".giwri-publish."))
        .collect();
    assert_eq!(
        displaced.len(),
        1,
        "exactly one node stayed aside: {held:?}"
    );
    assert_eq!(displaced[0].1.2, b"before\n", "and it holds what it held");
    assert_eq!(
        publish_disposition(outcome.outcome()),
        Disposition::PublishAmbiguous
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// The managed projection is re-observed after the apply, so a node
/// something else changed between the rename and the verification is caught
/// rather than reported as published (§15 property 5).
#[test]
fn a_node_changed_after_it_landed_is_caught_by_the_post_apply_verification() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"intended\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);

    // Rename 0 displaces, rename 1 places — and the tamper follows it.
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &Scripted::after(1, After::Rewrite),
        )
        .expect("a failed verification is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous");
    let named = reported.refusal().is_some_and(|refusal| {
        refusal.path() == destination.join("one.txt")
            && refusal.message().contains("is there and a file holding")
    });
    assert!(
        named,
        "the verification names the path and what disagreed: {reported:?}"
    );
    assert!(
        reported.displaced().is_empty(),
        "the apply established; it is the projection that does not hold"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A component swapped for a symbolic link after the apply descended it
/// cannot redirect anything: every write goes through the held descriptor,
/// so what the link names is untouched and the node that was descended is
/// the node that receives the transition.
#[test]
fn a_component_swapped_after_descent_cannot_redirect_a_replacement() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("dir/one.txt", Laid::File(b"target\n")),
            ("dir/two.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination(
        "out",
        &[
            ("dir/one.txt", Laid::File(b"before\n")),
            ("dir/two.txt", Laid::File(b"before\n")),
        ],
    );
    let outside = bench.workspace.path().join("elsewhere");
    fs::create_dir(&outside).expect("the outside directory");
    fs::write(outside.join("one.txt"), b"untouched\n").expect("the outside file");

    let scripted = Scripted::new();
    scripted
        .swap_at
        .set(Some((destination.join("dir"), outside.clone())));
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("the attempt completes");

    // Two statements, and both matter. The apply wrote through the
    // descriptor it was holding, so the link's target received nothing;
    // and the verification then re-observed the managed projection and
    // found that `dir` is no longer the directory that was published into,
    // which is exactly what §15's fifth property is for.
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous");
    let named = reported.refusal().is_some_and(|refusal| {
        refusal.path() == destination.join("dir")
            && refusal.message().contains("a symbolic link holding")
            && refusal.message().contains("a directory was intended")
    });
    assert!(named, "the verification names what it found: {reported:?}");
    assert!(
        fs::symlink_metadata(destination.join("dir"))
            .expect("the swapped node")
            .is_symlink(),
        "the swap really happened"
    );
    assert_eq!(
        fs::read(outside.join("one.txt")).unwrap(),
        b"untouched\n",
        "and the link's target received nothing at all"
    );
    assert!(
        !outside.join("two.txt").exists(),
        "nothing was written through the link"
    );
    assert_eq!(
        fs::read(destination.join("dir.moved/two.txt")).unwrap(),
        b"target\n",
        "the transition landed in the directory the apply was holding open"
    );
}

/// The destination is acquired from the parent the pre-flight is already
/// holding, so a concurrent swap of its own name for a symbolic link is
/// refused rather than followed.
///
/// This is the window the transition used to leave open: it inspected the
/// destination through the descent and then, after preserving and creating,
/// reopened the *pathname* to get the directory to mutate. A rename and a
/// link in between made those two different directories, and the second one
/// is the one that got the transition. Nothing here resolves the name a
/// second time, so the swap can only be refused.
#[test]
fn a_destination_swapped_for_a_link_after_the_preflight_is_refused_not_followed() {
    let workspace = TempDir::new().expect("a temporary workspace");
    let destination = workspace.path().join("out");
    fs::create_dir(&destination).expect("the fixture destination");
    let elsewhere = workspace.path().join("elsewhere");
    fs::create_dir(&elsewhere).expect("the fixture directory");
    fs::write(elsewhere.join("theirs.txt"), b"untouched\n").expect("the fixture file");

    let Approach {
        anchor,
        steps,
        chain,
    } = approach(&destination, &[]).expect("the chain resolves");
    let (mut descent, collisions) = preflight(&anchor, &steps).expect("the pre-flight completes");
    assert!(
        collisions.is_empty(),
        "an empty directory collides with nothing"
    );

    // The swap, exactly where the old reopening would have met it.
    fs::rename(&destination, workspace.path().join("moved")).expect("the swap moves it");
    std::os::unix::fs::symlink(&elsewhere, &destination).expect("the swap links it");

    let refused = acquire(
        &anchor,
        &steps,
        &mut descent.open,
        chain.checked_sub(1),
        &destination,
    )
    .expect_err("a link is not the directory the pre-flight inspected");
    assert_eq!(failure(&refused), "destination");
    assert_eq!(
        fs::read_dir(&elsewhere).expect("reads").count(),
        1,
        "nothing was resolved through the link"
    );
}

/// And the same law once the transition is running: the destination root
/// swapped for a link to somewhere else cannot redirect a single write,
/// because every one of them goes through the descriptor the descent
/// acquired rather than through the name.
#[test]
fn a_destination_root_swapped_mid_apply_cannot_redirect_the_transition() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("one.txt", Laid::File(b"target\n")),
            ("two.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination(
        "out",
        &[
            ("one.txt", Laid::File(b"before\n")),
            ("two.txt", Laid::File(b"before\n")),
        ],
    );
    let outside = bench.workspace.path().join("elsewhere");
    fs::create_dir(&outside).expect("the outside directory");

    let scripted = Scripted::new();
    scripted
        .swap_at
        .set(Some((destination.clone(), outside.clone())));
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("the attempt completes");

    assert!(
        fs::symlink_metadata(&destination)
            .expect("the swapped node")
            .is_symlink(),
        "the swap really happened"
    );
    assert_eq!(
        fs::read_dir(&outside).expect("reads").count(),
        0,
        "the link's target received nothing at all"
    );
    assert_eq!(outcome.outcome().keyword(), "applied");
    assert_eq!(
        fs::read(bench.workspace.path().join("out.moved/one.txt")).unwrap(),
        b"target\n",
        "the transition landed in the directory the descent was holding open"
    );
}

/// A directory the intended state turns into a leaf is emptied of what the
/// transition removes before the leaf replaces it.
///
/// Both displacing modes can ask for this, and both used to fail it: the
/// intended state is keyed by path, so the leaf was placed at `a` first and
/// the removal of `a/inner` then had to descend through a file. The kernel
/// answers that with ENOTDIR, and a perfectly valid transition rolled back.
#[test]
fn a_directory_that_becomes_a_leaf_is_emptied_before_it_is_replaced() {
    for leaf in [Laid::File(b"a leaf now\n"), Laid::Link("elsewhere")] {
        let bench = Bench::new();
        let base = tree_of(&bench.store, &[("a/inner.txt", Laid::File(b"before\n"))]);
        let target = tree_of(&bench.store, &[("a", leaf)]);

        for (mode, applied) in [
            (
                PublicationMode::Force,
                bench.destination("forced", &[("a/inner.txt", Laid::File(b"before\n"))]),
            ),
            (
                PublicationMode::Merge,
                bench.destination("merged", &[("a/inner.txt", Laid::File(b"before\n"))]),
            ),
        ] {
            let outcome = bench
                .through(mode, &target, Some(&base), &applied, &HostMutations)
                .expect("the attempt completes");
            let reported = outcome.outcome();
            assert_eq!(
                reported.keyword(),
                "applied",
                "{mode} of a directory into a leaf: {reported:?}"
            );
            let held: Vec<(String, NodeState)> = state(&applied)
                .into_iter()
                .map(|(path, (kind, _, _))| (path, kind))
                .collect();
            assert_eq!(
                held,
                [(
                    "a".to_owned(),
                    match leaf {
                        Laid::Link(_) => NodeState::Symlink,
                        _ => NodeState::File,
                    }
                )],
                "{mode} left the destination holding exactly the leaf and nothing beneath it"
            );
            assert!(verify(&bench.store, &bench.registry).is_clean());
        }
    }
}

/// Staging left under a *child* of the destination is reported at the path
/// it actually stands at.
///
/// Staging is always beside the node it replaces, so a settlement refused
/// deep in a tree strands its occupant deep in that tree. Listing only the
/// destination's immediate names made whether an operator was told about
/// stranded state a function of how far down it happened to be.
#[test]
fn nested_staging_residue_is_reported_at_the_path_it_stands_at() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("deep/one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination(
        "out",
        &[
            ("deep/one.txt", Laid::File(b"before\n")),
            (
                "deep/.giwri-publish.1.0.displaced.stranded",
                Laid::File(b"left behind\n"),
            ),
        ],
    );

    let outcome = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "applied", "{reported:?}");
    assert!(
        reported
            .residue()
            .contains(&destination.join("deep/.giwri-publish.1.0.displaced.stranded")),
        "the nested occupant is named where it stands"
    );
    assert!(
        destination
            .join("deep/.giwri-publish.1.0.displaced.stranded")
            .exists(),
        "and it is reported rather than removed"
    );
}

/// A settlement removal the host refuses leaves a node under a staging name,
/// and the outcome says so.
///
/// The intended state is established either way, which is why this is not a
/// failure of the transition. But it is not silence either: the staging node
/// is this attempt's own, and an applied outcome that named no residue would
/// leave the operator unable to find the one occupant GIWRI is answerable
/// for.
#[test]
fn a_settlement_removal_the_host_refuses_is_reported_as_this_attempts_residue() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);

    // Renames 0 and 1 displace and place `one.txt`; every removal after
    // that — which is settlement's whole work — is refused.
    let scripted = Scripted::new();
    scripted.refuse_removals.set(true);
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("the attempt completes");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "applied", "{reported:?}");
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"target\n",
        "everything the caller asked for is true at the destination"
    );
    let stranded = reported
        .residue()
        .iter()
        .filter(|path| path.to_string_lossy().contains(".displaced."))
        .count();
    assert_eq!(
        stranded, 1,
        "the staging this settlement could not clear is named"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A settlement that produces both answers at once reports both.
///
/// Settlement can refuse a displaced node for two unrelated reasons in one
/// pass: one node was replaced under it, which is unresolved, and another's
/// removal was refused by the host, which is residue standing under a
/// staging name. The unresolved answer is what stops the attempt, and an
/// ambiguous outcome that carried only that would drop the staging path
/// altogether — leaving the operator a refusal to read and no name for the
/// occupant GIWRI is answerable for.
#[test]
fn a_settlement_that_refuses_one_node_and_strands_another_reports_both() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("one.txt", Laid::File(b"target one\n")),
            ("two.txt", Laid::File(b"target two\n")),
        ],
    );
    let destination = bench.destination(
        "out",
        &[
            ("one.txt", Laid::File(b"before one\n")),
            ("two.txt", Laid::File(b"before two\n")),
        ],
    );

    // Moves 0-3 displace and place the two leaves. Settlement then takes
    // each displaced node aside in turn: move 4 is `two.txt`'s, whose
    // removal the script refuses, and move 6 is `one.txt`'s, whose staging
    // node a stranger replaces just before it is taken.
    let scripted = Scripted::new();
    scripted.refuse_removals.set(true);
    scripted.replaced_before.set(Some(6));

    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("the attempt completes");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    let refusal = reported.refusal().expect("an ambiguous outcome says why");
    assert!(
        refusal.message().contains("replaced after it was proved"),
        "the substituted node is what stopped it: {refusal:?}"
    );
    let stranded: Vec<_> = reported
        .displaced()
        .iter()
        .filter(|path| path.to_string_lossy().contains(".displaced."))
        .collect();
    let displaced = reported.displaced();
    assert_eq!(
        stranded.len(),
        1,
        "and the staging this settlement could not clear is named beside it: {displaced:?}"
    );
    assert!(
        stranded[0].exists(),
        "the named occupant really stands where it is reported"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A node this attempt placed, chmod-ed by somebody else before the
/// rollback reaches it, is that somebody's node now.
///
/// The ownership proof is the value *and* the access state §2.4 gives GIWRI
/// authority over. Proving by content alone would have this rollback delete
/// a file whose bytes happen to match and whose mode nobody here chose.
#[test]
fn a_placed_node_whose_mode_changed_is_left_rather_than_removed() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("a.txt", Laid::File(b"target\n")),
            ("b.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);

    // Rename 0 displaces `a.txt` and rename 1 places this attempt's own
    // node there — which a racer then makes executable. Rename 2, for
    // `b.txt`, is where the apply stops and the rollback begins.
    let scripted = Scripted {
        stop_at: Some(2),
        after: Some((1, After::MakeExecutable)),
        ..Scripted::new()
    };
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("an unestablishable rollback is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    assert!(
        reported
            .unresolved()
            .iter()
            .any(|refusal| { refusal.message().contains("replaced before rollback") }),
        "the rollback names the node it would not remove: {reported:?}"
    );
    assert_eq!(
        fs::metadata(destination.join("a.txt"))
            .expect("reads")
            .permissions()
            .mode()
            & 0o777,
        0o755,
        "and the racer's node is still standing exactly as they left it"
    );
}

/// Ancestors created to reach an absent destination are removed again when
/// the apply rolls back.
///
/// "Reverted" says the destination is exactly as the attempt found it, and
/// it was found not existing at all. Empty directories standing where there
/// were none is the same false claim of restoration this module refuses
/// everywhere else.
#[test]
fn ancestors_created_to_reach_an_absent_destination_are_unwound_on_a_rollback() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.workspace.path().join("absent/deep/out");

    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &Scripted::refusing_every_rename(),
        )
        .expect("a rolled-back attempt is still an outcome");
    assert_eq!(outcome.outcome().keyword(), "reverted");
    assert!(
        !bench.workspace.path().join("absent").exists(),
        "the chain this attempt created to reach a destination it never wrote to is gone"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// An ancestor this attempt created and cannot remove again makes the
/// "nothing happened" claim false, and the outcome says so instead.
///
/// Reverted means the destination is exactly as it was found. Where the
/// unwind is refused it is not, so the honest reading is the ambiguous one
/// — with the directories named, so an operator knows which are the
/// attempt's rather than theirs.
#[test]
fn an_ancestor_that_cannot_be_unwound_is_named_rather_than_claimed_restored() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.workspace.path().join("absent/deep/out");

    // The first rename is refused, so the apply rolls back — and every
    // removal, the unwind's included, is refused too.
    let scripted = Scripted::refusing_every_rename();
    scripted.refuse_directory_removals.set(true);
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("an unestablishable unwind is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    let named = reported
        .refusal()
        .is_some_and(|refusal| refusal.message().contains("could not remove it again"));
    assert!(
        named,
        "the unwind names what it could not clear: {reported:?}"
    );
    assert!(
        destination.exists(),
        "and the directories it could not remove are still there"
    );
}

/// Staging-shaped occupants are never ownership proof. They remain for an
/// operator to inspect, regardless of whether a name happens to contain a
/// dead process id.
#[test]
fn staging_shaped_residue_is_reported_and_never_removed() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let mut dead = std::process::Command::new("true")
        .spawn()
        .expect("the fixture process");
    let gone = dead.id();
    dead.wait().expect("it exits");
    let live = std::process::id();

    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
    let abandoned = format!(".giwri-publish.{gone}.0.displaced.one.txt");
    // What a crashed attempt leaves for a later process given the same id, as
    // containers readily do: its first names must not be the ones this process
    // mints first. Only a process that runs this test alone can tell.
    let running = format!(".giwri-publish.{live}.0.displaced.one.txt");
    let unowned = ".giwri-publish.not-a-process.displaced.one.txt";
    for name in [abandoned.as_str(), running.as_str(), unowned] {
        fs::write(destination.join(name), b"residue\n").expect("the fixture residue");
    }

    let applied = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    let swept: Vec<_> = applied
        .outcome()
        .collisions()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(swept.is_empty(), "a sweep is not a collision");
    let mut reported: Vec<_> = applied
        .outcome()
        .residue()
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    reported.sort_unstable();
    let mut expected = vec![abandoned.clone(), running.clone(), unowned.to_owned()];
    expected.sort_unstable();
    assert_eq!(
        reported, expected,
        "every staging-shaped occupant is reported, and none is removed"
    );
    for name in [&abandoned, &running, &unowned.to_owned()] {
        assert!(
            destination.join(name).exists(),
            "the unproven occupant remains: {name}"
        );
    }
}

/// Force with a base is convergent — applying it twice reaches the same
/// destination — and publishing the preserved pre-state back restores the
/// destination's content and executable bits. Trees record no more than
/// that, so the claim is scoped to exactly what a tree can say.
#[test]
fn force_converges_and_the_preserved_pre_state_restores_content_and_execute_bits() {
    let bench = Bench::new();
    let base = tree_of(
        &bench.store,
        &[
            ("kept.sh", Laid::Executable(b"#!/bin/sh\nold\n")),
            ("retired.txt", Laid::File(b"retired\n")),
        ],
    );
    let target = tree_of(
        &bench.store,
        &[("kept.sh", Laid::Executable(b"#!/bin/sh\nnew\n"))],
    );
    let destination = bench.destination(
        "out",
        &[
            ("kept.sh", Laid::Executable(b"#!/bin/sh\nold\n")),
            ("retired.txt", Laid::File(b"retired\n")),
        ],
    );

    let first = bench
        .force(&target, Some(&base), &destination)
        .expect("the attempt completes");
    let pre_state = first
        .record()
        .preserved_pre_state()
        .expect("the prior state is recorded");
    let after = state(&destination);

    let again = bench
        .force(&target, Some(&base), &destination)
        .expect("the attempt completes");
    let repeated = again.outcome();
    assert_eq!(repeated.keyword(), "applied");
    assert_eq!(
        state(&destination),
        after,
        "force with a base converges: applying it twice reaches one state"
    );
    assert!(
        repeated.replaced().is_empty() && repeated.removed().is_empty(),
        "and the second application has nothing left to do: {repeated:?}"
    );

    // The forced choice, undone.
    let restored = bench
        .force(&pre_state, Some(&target), &destination)
        .expect("the attempt completes");
    assert_eq!(restored.outcome().keyword(), "applied");
    assert_eq!(
        fs::read(destination.join("kept.sh")).unwrap(),
        b"#!/bin/sh\nold\n"
    );
    assert_eq!(
        fs::read(destination.join("retired.txt")).unwrap(),
        b"retired\n",
        "and the deleted managed path is back"
    );
    assert!(
        fs::metadata(destination.join("kept.sh")).unwrap().mode() & 0o100 != 0,
        "the executable bit a tree records is restored with the content"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// The two displacing modes' recorded bodies, pinned. The safe-mode pins
/// above are untouched: both new members are optional and a mode that has
/// nothing to say with them writes neither, so an existing body cannot move.
#[test]
fn a_displacing_attempt_body_is_pinned_to_exactly_these_bytes() {
    let bench = Bench::new();
    let base = tree_of(&bench.store, &[("only.txt", Laid::File(b"base\n"))]);
    let target = tree_of(&bench.store, &[("only.txt", Laid::File(b"target\n"))]);
    let envelope = concat!(
        r#""authority":{"invocation":{"cause":"direct","interface":"cli"},"#,
        r#""principal":{"assurance":"asserted","principal":{"kind":"unknown"},"#,
        r#""selection_source":"unknown"},"#,
        r#""project":"01920000-0000-7000-8000-000000000001","#,
        r#""timestamp":{"clock":"synchronized","utc_ms":1724700000000}}"#
    );

    let forced = bench.destination("forced", &[("only.txt", Laid::File(b"local\n"))]);
    let applied = bench
        .force(&target, None, &forced)
        .expect("the attempt completes");
    assert_eq!(
        encoded(applied.record()),
        format!(
            concat!(
                "{{{envelope},",
                r#""destination":{{"pre_state":"directory","root":"{forced}"}},"#,
                r#""id":"{id}","mode":"force","#,
                r#""outcome":{{"created":[],"kind":"applied","removed":[],"#,
                r#""replaced":["{forced}/only.txt"],"residue":[]}},"#,
                r#""preserved_pre_state":"{preserved}","schema":1,"source":"{target}"}}"#
            ),
            envelope = envelope,
            forced = forced.display(),
            id = applied.record().id(),
            preserved = applied.record().preserved_pre_state().expect("preserved"),
            target = target,
        )
    );

    let conflicting = bench.destination("conflicting", &[("only.txt", Laid::File(b"local\n"))]);
    let conflicted = bench
        .merge(&target, &base, &conflicting)
        .expect("a conflict is an outcome");
    assert_eq!(
        encoded(conflicted.record()),
        format!(
            concat!(
                "{{{envelope},",
                r#""destination":{{"pre_state":"directory","root":"{conflicting}"}},"#,
                r#""id":"{id}","mode":"merge","#,
                r#""outcome":{{"conflicts":[{{"base":"file","destination":"file","#,
                r#""path":"only.txt","target":"file"}}],"kind":"merge_conflicted"}},"#,
                r#""preserved_pre_state":"{preserved}","schema":1,"source":"{target}"}}"#
            ),
            envelope = envelope,
            conflicting = conflicting.display(),
            id = conflicted.record().id(),
            preserved = conflicted
                .record()
                .preserved_pre_state()
                .expect("preserved"),
            target = target,
        )
    );

    let resolvable = bench.destination("resolvable", &[("only.txt", Laid::File(b"base\n"))]);
    let merged = bench
        .merge(&target, &base, &resolvable)
        .expect("the attempt completes");
    assert_eq!(
        encoded(merged.record()),
        format!(
            concat!(
                "{{{envelope},",
                r#""destination":{{"pre_state":"directory","root":"{resolvable}"}},"#,
                r#""id":"{id}","merged_result":"{merged_tree}","mode":"merge","#,
                r#""outcome":{{"created":[],"kind":"applied","removed":[],"#,
                r#""replaced":["{resolvable}/only.txt"],"residue":[]}},"#,
                r#""preserved_pre_state":"{preserved}","schema":1,"source":"{target}"}}"#
            ),
            envelope = envelope,
            resolvable = resolvable.display(),
            id = merged.record().id(),
            merged_tree = merged.record().merged_result().expect("R18"),
            preserved = merged.record().preserved_pre_state().expect("preserved"),
            target = target,
        )
    );

    assert_eq!(applied.record().mode(), PublicationMode::Force);
    assert_eq!(merged.record().mode(), PublicationMode::Merge);
    assert_eq!(PublicationMode::Force.to_string(), "force");
    assert_eq!(PublicationMode::Merge.to_string(), "merge");
    assert!(PublicationMode::Force.displaces() && PublicationMode::Merge.displaces());
    assert!(!PublicationMode::Safe.displaces());
    assert_eq!(PublicationMode::of_keyword("reckless"), None);
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// Every path-bearing member of a recorded attempt gets its bytes back.
///
/// A destination is external mutable state and a Unix name in it is a byte
/// string, so the durable evidence of which paths a crossing touched has to
/// be reversible or it is not evidence. This exercises every member that
/// names one: the destination root, a collision, a refusal, a merge
/// conflict, and the four path lists an applied transition carries — with a
/// name no encoding can read as text, so a lossy spelling anywhere among
/// them fails here rather than in somebody's recovery.
#[test]
fn every_recorded_path_member_gets_its_bytes_back() {
    let raw = |suffix: &[u8]| {
        let mut bytes = b"out/\xff\xfe".to_vec();
        bytes.extend_from_slice(suffix);
        PathBuf::from(std::ffi::OsString::from_vec(bytes))
    };
    let refusal = || Refusal::at(raw(b"refused"), "refused".to_owned());
    for outcome in [
        PublishAttemptOutcome::RefusedCollision {
            collisions: vec![Collision::new(
                raw(b"collided"),
                NodeState::File,
                NodeState::Directory,
            )],
        },
        PublishAttemptOutcome::Partial {
            created: vec![raw(b"created")],
            refusal: refusal(),
        },
        PublishAttemptOutcome::MergeConflicted {
            conflicts: vec![MergeConflict::restored(
                raw(b"conflicted"),
                NodeState::File,
                NodeState::Directory,
                NodeState::Symlink,
            )],
        },
        PublishAttemptOutcome::Applied {
            created: vec![raw(b"created")],
            replaced: vec![raw(b"replaced")],
            removed: vec![raw(b"removed")],
            residue: vec![raw(b"residue")],
        },
        PublishAttemptOutcome::Ambiguous {
            refusal: refusal(),
            unresolved: vec![refusal()],
            displaced: vec![raw(b"displaced")],
        },
    ] {
        let shape = outcome.keyword();
        let record = PublishAttempt::new(
            PublishAttemptId::generate(),
            ContentDigest::compute(DigestDomain::Tree, b"source"),
            DestinationEvidence::new(raw(b""), NodeState::Directory),
            PublicationMode::Force,
            outcome,
            authority(),
        );
        let bytes = record.to_canonical_bytes().expect("encodes");
        assert_eq!(
            PublishAttempt::decode(&bytes).expect("decodes"),
            record,
            "the round trip is byte-exact for {shape}"
        );
    }
}

/// Every displacing outcome shape survives the round trip, and every one of
/// them maps to exactly one disposition. The mapping is exhaustive over the
/// whole vocabulary, which is what makes a future variant fail to compile
/// rather than inherit a meaning written for something else.
#[test]
fn every_displacing_outcome_round_trips_and_maps_to_one_disposition() {
    let refusal = || Refusal::at(PathBuf::from("out/one"), "refused".to_owned());
    let rows = [
        (
            PublishAttemptOutcome::Applied {
                created: vec![PathBuf::from("out/new")],
                replaced: vec![PathBuf::from("out/old")],
                removed: vec![PathBuf::from("out/gone")],
                residue: vec![PathBuf::from("out/.giwri-publish.1.0.displaced.x")],
            },
            Disposition::Resolved,
            true,
        ),
        (
            PublishAttemptOutcome::Applied {
                created: Vec::new(),
                replaced: Vec::new(),
                removed: Vec::new(),
                residue: Vec::new(),
            },
            Disposition::Resolved,
            false,
        ),
        // Residue alone is somebody else's leftover, reported and untouched:
        // an apply carrying nothing else mutated nothing.
        (
            PublishAttemptOutcome::Applied {
                created: Vec::new(),
                replaced: Vec::new(),
                removed: Vec::new(),
                residue: vec![PathBuf::from("out/.giwri-publish.1.0.displaced.x")],
            },
            Disposition::Resolved,
            false,
        ),
        (
            PublishAttemptOutcome::MergeConflicted {
                conflicts: vec![MergeConflict::restored(
                    PathBuf::from("one.txt"),
                    NodeState::File,
                    NodeState::Directory,
                    NodeState::Symlink,
                )],
            },
            Disposition::PublishConflict,
            false,
        ),
        (
            PublishAttemptOutcome::Reverted { refusal: refusal() },
            Disposition::ExecutionFailed,
            false,
        ),
        (
            PublishAttemptOutcome::Ambiguous {
                refusal: refusal(),
                unresolved: vec![refusal()],
                displaced: vec![PathBuf::from("out/held")],
            },
            Disposition::PublishAmbiguous,
            true,
        ),
    ];

    let mut seen: Vec<&'static str> = Vec::new();
    for (outcome, expected, mutated) in rows {
        let shape = outcome.keyword();
        assert_eq!(publish_disposition(&outcome), expected, "for {shape}");
        assert_eq!(outcome.mutated(), mutated, "for {shape}");
        let record = PublishAttempt::new(
            PublishAttemptId::generate(),
            ContentDigest::compute(DigestDomain::Tree, b"source"),
            DestinationEvidence::new(PathBuf::from("out"), NodeState::Directory),
            PublicationMode::Force,
            outcome,
            authority(),
        )
        .with_displacing_state(
            Some(ContentDigest::compute(DigestDomain::Tree, b"before")),
            Some(ContentDigest::compute(DigestDomain::Tree, b"merged")),
        );
        let bytes = record.to_canonical_bytes().expect("encodes");
        assert_eq!(
            PublishAttempt::decode(&bytes).expect("decodes"),
            record,
            "the round trip is lossless for {shape}"
        );
        assert_ne!(record.outcome().to_string(), "");
        seen.push(shape);
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen,
        ["ambiguous", "applied", "merge_conflicted", "reverted"],
        "every displacing outcome the vocabulary admits has a row"
    );
}

/// A malformed nested member aborts each outcome's fallible list collection.
#[test]
fn malformed_outcome_list_members_are_refused() {
    let record = |outcome| {
        PublishAttempt::new(
            PublishAttemptId::generate(),
            ContentDigest::compute(DigestDomain::Tree, b"source"),
            DestinationEvidence::new(PathBuf::from("out"), NodeState::Directory),
            PublicationMode::Force,
            outcome,
            authority(),
        )
    };
    let cases = [
        (
            record(PublishAttemptOutcome::RefusedCollision {
                collisions: vec![Collision::new(
                    PathBuf::from("out/occupied"),
                    NodeState::File,
                    NodeState::Directory,
                )],
            }),
            r#""found":"file""#,
            r#""found":"unknown""#,
        ),
        (
            record(PublishAttemptOutcome::MergeConflicted {
                conflicts: vec![MergeConflict::restored(
                    PathBuf::from("out/conflict"),
                    NodeState::File,
                    NodeState::Directory,
                    NodeState::Symlink,
                )],
            }),
            r#""base":"file""#,
            r#""base":"unknown""#,
        ),
        (
            record(PublishAttemptOutcome::Ambiguous {
                refusal: Refusal::at(PathBuf::from("out/primary"), "primary".to_owned()),
                unresolved: vec![Refusal::at(
                    PathBuf::from("out/nested"),
                    "nested".to_owned(),
                )],
                displaced: Vec::new(),
            }),
            r#""message":"nested""#,
            r#""message":7"#,
        ),
    ];

    for (record, valid_member, malformed_member) in cases {
        let bytes = record
            .to_canonical_bytes()
            .expect("the valid record encodes");
        let text = String::from_utf8(bytes).expect("canonical JSON is UTF-8");
        let malformed = text.replace(valid_member, malformed_member);
        assert_ne!(malformed, text, "the selected nested member is present");
        assert!(
            PublishAttempt::decode(malformed.as_bytes()).is_err(),
            "the nested list member must be validated"
        );
    }
}

/// A recorded member that names something no build admits is refused
/// rather than read generously — the two optional digests included.
#[test]
fn a_displacing_body_naming_something_unadmitted_is_refused() {
    let refusal = || Refusal::at(PathBuf::from("out/one"), "refused".to_owned());

    let record = PublishAttempt::new(
        PublishAttemptId::generate(),
        ContentDigest::compute(DigestDomain::Tree, b"source"),
        DestinationEvidence::new(PathBuf::from("out"), NodeState::Directory),
        PublicationMode::Merge,
        PublishAttemptOutcome::Reverted { refusal: refusal() },
        authority(),
    )
    .with_displacing_state(
        Some(ContentDigest::compute(DigestDomain::Tree, b"before")),
        None,
    );
    let text = String::from_utf8(record.to_canonical_bytes().expect("encodes")).expect("UTF-8");
    for (from, to) in [
        (r#""kind":"reverted""#, r#""kind":"undone""#),
        (r#""mode":"merge""#, r#""mode":"reckless""#),
    ] {
        let corrupted = text.replace(from, to);
        assert_ne!(corrupted, text, "the case rewrites something: {from}");
        assert!(
            PublishAttempt::decode(corrupted.as_bytes()).is_err(),
            "{to}"
        );
    }
    let unreadable = text.replace(
        &format!(
            r#""preserved_pre_state":"{}""#,
            record.preserved_pre_state().unwrap()
        ),
        r#""preserved_pre_state":"not-a-digest""#,
    );
    assert!(PublishAttempt::decode(unreadable.as_bytes()).is_err());
}

/// A displacing publication builds the directories the target needs,
/// replaces a node of the wrong kind with one, and gives a file the tree
/// records as executable the executable mode.
#[test]
fn a_displacing_publication_makes_the_directories_the_target_needs() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("fresh/inner/run.sh", Laid::Executable(b"#!/bin/sh\n")),
            ("fresh/inner/plain.txt", Laid::File(b"plain\n")),
            ("was-a-file/inside.txt", Laid::File(b"inside\n")),
            ("link", Laid::Link("fresh/inner/plain.txt")),
        ],
    );
    let destination =
        bench.destination("out", &[("was-a-file", Laid::File(b"a file stood here\n"))]);

    let applied = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    let outcome = applied.outcome();
    assert_eq!(outcome.keyword(), "applied", "{outcome:?}");
    assert_eq!(
        outcome.replaced(),
        [destination.join("was-a-file")],
        "the node of the wrong kind was replaced, not coexisted with"
    );

    let mode_of = |name: &str| {
        fs::symlink_metadata(destination.join(name))
            .expect("the node")
            .permissions()
            .mode()
            & 0o7777
    };
    assert!(destination.join("fresh/inner").is_dir());
    assert_eq!(
        mode_of("fresh/inner/run.sh"),
        0o755,
        "a fresh node the tree records as executable is created executable"
    );
    assert_eq!(mode_of("fresh/inner/plain.txt"), 0o644);
    assert!(destination.join("was-a-file").is_dir());
    assert_eq!(
        fs::read(destination.join("was-a-file/inside.txt")).unwrap(),
        b"inside\n"
    );
    assert_eq!(
        fs::read_link(destination.join("link")).unwrap(),
        Path::new("fresh/inner/plain.txt")
    );
    // And the file that used to stand there is recoverable.
    let preserved = applied.record().preserved_pre_state().expect("preserved");
    let before = projected(&bench.store, &preserved).expect("the pre-state reads back");
    assert!(before.contains_key(Path::new("was-a-file")));
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A managed directory the target no longer names goes, and everything
/// beneath it goes with it — after the whole apply established, and never
/// before the pre-state was preserved.
#[test]
fn a_managed_directory_the_target_no_longer_names_is_removed_whole() {
    let bench = Bench::new();
    let base = tree_of(
        &bench.store,
        &[
            ("kept.txt", Laid::File(b"base\n")),
            ("gone/one.txt", Laid::File(b"base\n")),
            ("gone/deeper/two.txt", Laid::File(b"base\n")),
        ],
    );
    let target = tree_of(&bench.store, &[("kept.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination(
        "out",
        &[
            ("kept.txt", Laid::File(b"base\n")),
            ("gone/one.txt", Laid::File(b"base\n")),
            ("gone/deeper/two.txt", Laid::File(b"base\n")),
        ],
    );

    let applied = bench
        .force(&target, Some(&base), &destination)
        .expect("the attempt completes");
    let outcome = applied.outcome();
    assert_eq!(outcome.keyword(), "applied", "{outcome:?}");
    let removed: Vec<_> = outcome
        .removed()
        .iter()
        .map(|path| {
            path.strip_prefix(&destination)
                .unwrap_or(path)
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        removed,
        ["gone/one.txt", "gone/deeper/two.txt", "gone/deeper", "gone"],
        "children before parents, so nothing is removed out from under something"
    );
    assert!(!destination.join("gone").exists());
    // And it is all still there, immutable, under the recorded pre-state.
    let preserved = applied.record().preserved_pre_state().expect("preserved");
    let before = projected(&bench.store, &preserved).expect("the pre-state reads back");
    assert!(before.contains_key(Path::new("gone/deeper/two.txt")));
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A merged result holds every entry kind the tree vocabulary admits, so
/// `R18` is built from the whole shape rather than a flat list of files.
#[test]
fn a_merged_result_carries_directories_links_and_executable_files() {
    let bench = Bench::new();
    let shape = |run: &'static [u8]| {
        vec![
            ("dir/run.sh", Laid::Executable(run)),
            ("dir/plain.txt", Laid::File(b"plain\n")),
            ("link", Laid::Link("dir/plain.txt")),
        ]
    };
    let base = tree_of(&bench.store, &shape(b"#!/bin/sh\nbase\n"));
    let target = tree_of(&bench.store, &shape(b"#!/bin/sh\ntarget\n"));
    let destination = bench.destination("out", &shape(b"#!/bin/sh\nbase\n"));

    let merged = bench
        .merge(&target, &base, &destination)
        .expect("the attempt completes");
    let outcome = merged.outcome();
    assert_eq!(outcome.keyword(), "applied", "{outcome:?}");
    let result = merged.record().merged_result().expect("R18");
    let projection = projected(&bench.store, &result).expect("R18 is durable");
    let mut kinds: Vec<_> = projection
        .iter()
        .map(|(path, node)| (path.to_string_lossy().into_owned(), node.needed().keyword()))
        .collect();
    kinds.sort_unstable();
    assert_eq!(
        kinds,
        [
            ("dir".to_owned(), "directory"),
            ("dir/plain.txt".to_owned(), "file"),
            ("dir/run.sh".to_owned(), "file"),
            ("link".to_owned(), "symlink"),
        ]
    );
    assert_eq!(
        fs::read(destination.join("dir/run.sh")).unwrap(),
        b"#!/bin/sh\ntarget\n"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// The post-apply verification asks about removals too, and about the one
/// mode bit a tree records — so a path somebody put back after it was
/// removed, and a node somebody made executable after it landed, are both
/// caught rather than reported as published.
#[test]
fn the_verification_asks_about_removals_and_about_the_recorded_mode_bit() {
    let bench = Bench::new();
    let base = tree_of(
        &bench.store,
        &[
            ("kept.txt", Laid::File(b"base\n")),
            ("gone.txt", Laid::File(b"base\n")),
        ],
    );
    let target = tree_of(&bench.store, &[("kept.txt", Laid::File(b"target\n"))]);
    let laid = [
        ("kept.txt", Laid::File(&b"base\n"[..])),
        ("gone.txt", Laid::File(b"base\n")),
    ];

    // Renames 0 and 1 replace `kept.txt`; rename 2 renames `gone.txt`
    // aside, and somebody puts a file back at the name it vacated.
    let refilled = bench.destination("refilled", &laid);
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            Some(&base),
            &refilled,
            &Scripted::after(2, After::Refill),
        )
        .expect("a failed verification is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    let refusal = reported.refusal().expect("the verification named one");
    assert_eq!(refusal.path(), refilled.join("gone.txt"));
    assert!(
        refusal
            .message()
            .contains("it was to be removed and a file is there"),
        "{refusal}"
    );

    // And the same for the executable bit, made after the node landed.
    let flipped = bench.destination("flipped", &laid);
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            Some(&base),
            &flipped,
            &Scripted::after(1, After::MakeExecutable),
        )
        .expect("a failed verification is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    let refusal = reported.refusal().expect("the verification named one");
    assert!(
        refusal.message().contains("an executable file holding")
            && refusal.message().contains("and a file holding"),
        "the disagreement names the one mode bit a tree records: {refusal}"
    );
    assert!(verify(&bench.store, &bench.registry).is_clean());
}

/// A rollback that cannot remove what the attempt placed is as
/// unestablishable as one that cannot put back what it displaced, and says
/// so at the path it could not clear.
#[test]
fn a_rollback_that_cannot_remove_what_it_placed_is_unestablishable() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("a.txt", Laid::File(b"target\n")),
            ("made/b.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);

    // `a.txt` is replaced (renames 0 and 1); `made/b.txt`'s own rename is where
    // the apply stops — and every removal the rollback then attempts is
    // refused, so what the attempt already placed cannot be taken back.
    let scripted = Scripted::stopping_at(2);
    scripted.refuse_removals.set(true);
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("an unestablishable rollback is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    let named = reported.unresolved().iter().any(|refusal| {
        refusal
            .message()
            .contains("placed it and could not remove it")
    });
    assert!(
        named,
        "the rollback names what it could not clear: {reported:?}"
    );
}

/// A displaced symbolic link is proved at settlement by its own target
/// bytes, exactly as a displaced file is proved by its content.
#[test]
fn a_displaced_symlink_settles_through_its_target_bytes() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("swap", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("swap", Laid::Link("old-target"))]);
    let applied = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    assert_eq!(applied.outcome().keyword(), "applied");
    assert_eq!(fs::read(destination.join("swap")).unwrap(), b"target\n");
    assert!(
        contents(&destination)
            .keys()
            .all(|path| !path.to_string_lossy().contains(".giwri-publish.")),
        "the displaced link was proved and settled away"
    );
}

/// Force to a destination that does not exist preserves absence itself:
/// there is no pre-state tree to record, the evidence says `absent`, and
/// the transition simply creates the root it was aimed at.
#[test]
fn force_to_an_absent_destination_preserves_absence_itself() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.workspace.path().join("fresh");
    let applied = bench
        .force(&target, None, &destination)
        .expect("the attempt completes");
    assert_eq!(applied.outcome().keyword(), "applied");
    assert_eq!(applied.record().preserved_pre_state(), None);
    assert_eq!(fs::read(destination.join("one.txt")).unwrap(), b"target\n");
}

/// A displaced node that vanishes between its move and its proof is a
/// refusal naming the disappearance — and an *ambiguous* one, because the
/// move happened.
///
/// The move is written into the ledger the instant it completes, before
/// anything is read back, and that is the whole of the difference. A
/// verification failure used to leave the completed move unrecorded, so the
/// rollback had nothing to restore, found nothing wrong, and the attempt
/// reported `reverted` — whose contract is that the destination is exactly
/// as it was found. It was not: the node the attempt moved aside is gone
/// from its path. Recording first means the rollback tries the restore,
/// cannot make it, and says so.
#[test]
fn a_displaced_node_that_vanishes_before_proof_is_a_named_refusal() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &Scripted::after(0, After::Vanish),
        )
        .expect("a reverted attempt is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    assert!(
        reported
            .refusal()
            .is_some_and(|refusal| refusal.message().contains("No such file or directory")),
        "{reported:?}"
    );
    assert_eq!(
        reported.displaced(),
        [destination.join("a.txt")],
        "the path whose displacement could not be undone is named: {reported:?}"
    );
    assert!(
        destination.join("a.txt").symlink_metadata().is_err(),
        "what the vanisher removed stays removed by the vanisher"
    );
    assert!(
        contents(&destination).is_empty(),
        "and nothing of this attempt's own is left standing beside it"
    );
}

/// A displaced node's staging occupant is proved before settlement removes
/// it: one replaced there after the displacement is left in place and
/// named, while the destination itself still reaches the intended state.
#[test]
fn a_displaced_node_replaced_before_settlement_is_left_in_place() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
    let scripted = Scripted::new();
    scripted.tamper_displaced_before.set(Some(1));
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("an unsettleable attempt is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    assert!(
        reported.refusal().is_some_and(|refusal| refusal
            .message()
            .contains("replaced before settlement; it was left in place")),
        "{reported:?}"
    );
    assert_eq!(
        fs::read(destination.join("a.txt")).unwrap(),
        b"target\n",
        "the destination reached the intended state regardless"
    );
    let held = contents(&destination);
    assert!(
        held.iter().any(
            |(path, entry)| path.to_string_lossy().contains(".displaced.")
                && entry.2 == b"a stranger's node\n"
        ),
        "the stranger's node stands where it was written: {held:?}"
    );
}

/// A rolled-back placed symbolic link is proved by its own target bytes:
/// the link the attempt placed is removed, and what was displaced comes
/// back exactly.
#[test]
fn a_placed_symlink_rolls_back_through_its_target_bytes() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("a-link", Laid::Link("elsewhere")),
            ("z.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination("out", &[("z.txt", Laid::File(b"before\n"))]);
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &Scripted::stopping_at(2),
        )
        .expect("a reverted attempt is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted", "{reported:?}");
    assert!(
        destination.join("a-link").symlink_metadata().is_err(),
        "the placed link was proved and removed"
    );
    assert_eq!(fs::read(destination.join("z.txt")).unwrap(), b"before\n");
}

/// A directory this attempt created and somebody else replaced is left
/// standing, and the rollback says it could not establish the prior state.
///
/// A directory carries no content witness, so its rollback used to prove
/// nothing at all: the non-recursive remove was taken as its own proof, on
/// the reasoning that anything a stranger put inside would refuse it. An
/// *empty* replacement refuses nothing, so the rollback deleted a directory
/// this attempt never made — permissions, ownership and all — and reported
/// an exact restoration. The identity read at creation is what a directory
/// can be held to instead.
#[test]
fn a_placed_directory_replaced_before_rollback_is_left_standing() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("made/b.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("keep.txt", Laid::File(b"before\n"))]);
    let scripted = Scripted::stopping_at(0);
    scripted.recreated_at.set(Some(destination.join("made")));

    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("an unestablished attempt is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
    assert!(
        reported.unresolved().iter().any(|refusal| refusal
            .message()
            .contains("placed was replaced before rollback; it was left in place")),
        "{reported:?}"
    );
    assert!(
        destination.join("made").is_dir(),
        "the stranger's directory is still there"
    );
}

/// The projection preserved before mutation is the only occupant GIWRI may
/// displace. A replacement at the seam remains untouched and makes the
/// attempt ambiguous rather than reclassifying another writer's node.
#[test]
fn a_preserved_occupant_replaced_before_displacement_is_left_in_place() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &Scripted::swapping_before_displace(0),
        )
        .expect("an ambiguous attempt is recorded");
    assert_eq!(outcome.outcome().keyword(), "ambiguous");
    assert_eq!(
        fs::read(destination.join("a.txt")).unwrap(),
        b"tampered with\n"
    );
    assert!(
        outcome
            .outcome()
            .refusal()
            .unwrap()
            .message()
            .contains("preserved occupant")
    );
}

/// The occupant proved is the occupant moved, because the proof happens
/// after the move and under a name nothing else is racing for.
///
/// A replacement swapped in at the seam is taken aside, found not to be
/// what the transition planned against, and put back exactly where it was —
/// so the racer's file is at its own path, under its own name, with the
/// staging names the attempt minted all cleared away. The old shape read
/// the name and then renamed the name, which moved the replacement aside
/// and recorded it as this attempt's displaced node.
#[test]
fn a_replacement_taken_by_the_acquire_is_put_back_under_its_own_name() {
    for (shape, ops) in [
        ("exchanged", Scripted::swapping_before_displace(0)),
        (
            "no exchange available",
            Scripted::swapping_before_displace(0).without_exchange(),
        ),
    ] {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
        let outcome = bench
            .through(PublicationMode::Force, &target, None, &destination, &ops)
            .expect("an ambiguous attempt is recorded");
        assert_eq!(outcome.outcome().keyword(), "ambiguous", "{shape}");
        assert_eq!(
            fs::read(destination.join("a.txt")).unwrap(),
            b"tampered with\n",
            "{shape}: the racer's own file is back at the racer's own name"
        );
        let held = contents(&destination);
        assert!(
            !held
                .iter()
                .any(|(path, _)| path.to_string_lossy().contains(".giwri-publish.")),
            "{shape}: no staging name of this attempt's is left standing: {held:?}"
        );
    }
}

/// A restore that cannot be made says so, and the entry it could not put
/// back is named rather than quietly abandoned.
///
/// Three refusals stacked on one attempt, because they stack in reality:
/// the occupant is replaced before the displacement, the atomic exchange
/// the restore relies on is gone by the time the restore needs it, and the
/// placeholder the protocol would otherwise clear has been replaced too. A
/// degraded protocol may report less certainty than a whole one; what it
/// may never do is report more, so every one of the three ends up in the
/// refusal an operator reads.
#[test]
fn a_restore_the_filesystem_can_no_longer_make_is_named_in_the_refusal() {
    for swaps_the_placeholder in [false, true] {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
        let scripted = Scripted::swapping_before_displace(0);
        // The acquire gets its exchange; the restore that follows does not.
        scripted.exchanges_left.set(Some(1));
        scripted.swap_before_vacating.set(swaps_the_placeholder);

        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("an ambiguous attempt is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        let refusal = reported.refusal().expect("the displacement named one");
        assert!(
            refusal
                .message()
                .contains("preserved occupant was replaced"),
            "{refusal}"
        );
        assert!(
            refusal.message().contains("could not be put back"),
            "the restore that could not be made is named: {refusal}"
        );
        assert_eq!(
            refusal
                .message()
                .contains("still holds this attempt's placeholder"),
            swaps_the_placeholder,
            "the name is reported as holding the placeholder exactly when it does: {refusal}"
        );
    }
}

/// A staged node that disappears from under the settlement's own hands is
/// not proved, and nothing is removed on its behalf.
#[test]
fn a_staged_node_that_vanishes_during_settlement_is_not_proved() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
    // Move 0 displaces, move 1 places, move 2 is settlement acquiring the
    // staged node — and the vanisher takes it out of the private name the
    // acquire put it under.
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &Scripted::after(2, After::Vanish),
        )
        .expect("an unsettleable attempt is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "applied", "{reported:?}");
    assert_eq!(
        fs::read(destination.join("a.txt")).unwrap(),
        b"target\n",
        "the destination still reached the intended state"
    );
}

/// The fallback protocol establishes the same transition as the exchange
/// one, and leaves nothing of its own behind.
///
/// Where a host has no atomic exchange, every acquire is a plain no-replace
/// move aside and every restore is the move back. That is a weaker
/// protocol — a restore can be refused by a name a racer has retaken, which
/// the exchange path cannot be — but it is not a *different* transition,
/// and a destination published to on such a filesystem holds exactly what
/// one published to on any other holds.
#[test]
fn a_host_without_an_atomic_exchange_reaches_the_same_destination() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("a.txt", Laid::File(b"target\n")),
            ("made/b.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination(
        "out",
        &[
            ("a.txt", Laid::File(&b"before\n"[..])),
            ("kept.txt", Laid::File(b"kept\n")),
        ],
    );
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &Scripted::new().without_exchange(),
        )
        .expect("the fallback publishes");
    assert_eq!(outcome.outcome().keyword(), "applied");
    assert_eq!(fs::read(destination.join("a.txt")).unwrap(), b"target\n");
    assert_eq!(
        fs::read(destination.join("made/b.txt")).unwrap(),
        b"target\n"
    );
    assert_eq!(
        fs::read(destination.join("kept.txt")).unwrap(),
        b"kept\n",
        "an unmanaged path is untouched by either protocol"
    );
    let residue: Vec<_> = contents(&destination)
        .into_keys()
        .filter(|path| path.to_string_lossy().contains(".giwri-publish."))
        .collect();
    assert!(
        residue.is_empty(),
        "the fallback cleared its own staging: {residue:?}"
    );
}

/// Settlement's proof and its removal address different names, so a
/// replacement made between them is not the thing that gets unlinked.
///
/// The proof clears the staged node, the racer swaps its own in, and the
/// removal — which now addresses the private name the settlement acquired
/// the entry under — finds the racer's node there instead. It is put back
/// and reported, and the racer's bytes are still on disk.
#[test]
fn a_replacement_made_after_settlements_proof_is_not_the_node_it_removes() {
    for without_exchange in [false, true] {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
        let mut scripted = Scripted::new();
        if without_exchange {
            scripted = scripted.without_exchange();
        }
        // Three moves, and the same three whichever protocol is running:
        // move 0 displaces `a.txt`, move 1 places the incoming file, and
        // move 2 is settlement taking the staged node aside so it can be
        // proved somewhere nothing is racing for it. The racer arrives
        // immediately before that third move — which is after settlement's
        // proof has already cleared the staged node and before anything is
        // removed, the exact window the protocol exists to close.
        scripted.replaced_before.set(Some(2));

        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("an unsettleable attempt is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(
            reported.keyword(),
            "ambiguous",
            "{without_exchange}: {reported:?}"
        );
        assert!(
            reported.refusal().is_some_and(|refusal| refusal
                .message()
                .contains("replaced after it was proved and before it could be removed")),
            "the refusal is the post-proof one, not the proof's own: \
                 {without_exchange}: {reported:?}"
        );
        assert_eq!(
            fs::read(destination.join("a.txt")).unwrap(),
            b"target\n",
            "{without_exchange}: the destination still reached the intended state"
        );
        let held = contents(&destination);
        let stranger: Vec<_> = held
            .iter()
            .filter(|(_, entry)| entry.2 == b"a stranger's node\n")
            .map(|(path, _)| path.clone())
            .collect();
        assert_eq!(
            stranger.len(),
            1,
            "{without_exchange}: the stranger's node stands, and exactly once: {held:?}"
        );
        assert!(
            stranger[0].to_string_lossy().contains(".displaced."),
            "{without_exchange}: back under the name it was swapped into: {stranger:?}"
        );
    }
}

/// Rollback removes only the inode it placed. A concurrent replacement is
/// left exactly where it landed and makes the incomplete attempt ambiguous.
#[test]
fn a_placed_node_replaced_before_rollback_is_left_in_place() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("a.txt", Laid::File(b"target\n")),
            ("made/b.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
    let scripted = Scripted {
        after: Some((1, After::Rewrite)),
        stop_at: Some(2),
        ..Scripted::new()
    };
    let outcome = bench
        .through(
            PublicationMode::Force,
            &target,
            None,
            &destination,
            &scripted,
        )
        .expect("an ambiguous attempt is recorded");
    assert_eq!(outcome.outcome().keyword(), "ambiguous");
    assert_eq!(
        fs::read(destination.join("a.txt")).unwrap(),
        b"tampered with\n"
    );
    assert!(
        outcome
            .outcome()
            .unresolved()
            .iter()
            .any(|refusal| refusal.message().contains("replaced before rollback"))
    );
}

/// A destination path something else already occupies is a refusal before
/// anything is preserved: a displacing Publish reaches a directory, and a
/// file is not one.
#[test]
fn a_destination_that_is_not_a_directory_is_refused_before_preservation() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let occupied = bench.workspace.path().join("occupied");
    fs::write(&occupied, b"a file stands here\n").expect("the fixture file");

    let refused = bench
        .force(&target, None, &occupied)
        .expect_err("a file is not a destination directory");
    assert_eq!(failure(&refused), "destination");
    assert!(
        refused
            .to_string()
            .contains("a file is here and a displacing Publish needs a directory"),
        "{refused}"
    );
    assert_eq!(
        fs::read(&occupied).unwrap(),
        b"a file stands here\n",
        "and it is untouched"
    );
    assert!(bench.registry.is_empty(), "no attempt was made");
}

/// A merge with no common base is refused before anything is resolved: the
/// ancestor is never inferred, because a merge run against a guessed one is
/// a merge nobody authorized.
#[test]
fn a_merge_with_no_base_is_refused_before_anything_is_resolved() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);

    let refused = publish_merge(
        bench.displacement(&target, None, &destination),
        authority(),
        &bench.store,
        &bench.cache(),
        &bench.registry,
    )
    .expect_err("the common state is never inferred");
    assert_eq!(failure(&refused), "missing_base");
    assert!(refused.to_string().contains("never inferred"), "{refused}");
    assert!(std::error::Error::source(&refused).is_none());
    assert!(
        refused.unrecorded().is_none(),
        "a refusal before the destination was touched reports no external effect: {refused}"
    );
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"before\n",
        "and the destination is untouched"
    );
    assert!(bench.registry.is_empty(), "no attempt was made");
}

/// A relative destination is resolved from the process working directory,
/// exactly as the operating system resolves one — for the containment
/// question as much as for the walk.
#[test]
fn a_relative_destination_is_resolved_from_the_working_directory() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let named = bench.destination("relative-out", &[("one.txt", Laid::File(b"before\n"))]);
    let relative = named
        .strip_prefix(std::env::current_dir().expect("a working directory"))
        .map(Path::to_path_buf);

    // The test process's working directory is the crate root, which is not
    // an ancestor of a temporary workspace — so the relative spelling is
    // exercised through the containment question, which is where a
    // destination spelling first has to mean something.
    assert!(
        relative.is_err(),
        "a temporary root is not beneath the crate"
    );
    refuse_engine_root(
        Path::new("relative-out"),
        &bench.project().join(ENGINE_STATE_DIRECTORY),
    )
    .expect("an ordinary relative destination is not engine state");

    let applied = bench
        .force(&target, None, &named)
        .expect("the attempt completes");
    assert_eq!(applied.outcome().keyword(), "applied");
}

/// A value the expansion tier cannot produce stops the apply where it is
/// and the rollback puts the destination back. Nothing partial is claimed
/// and nothing is left behind.
#[test]
fn a_value_the_expansion_cannot_produce_stops_the_apply_and_rolls_it_back() {
    let bench = Bench::new();
    let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
    let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
    let sealed = bench.workspace.path().join("sealed");
    fs::create_dir(&sealed).expect("the fixture directory");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");

    let outcome = publish_force(
        bench.displacement(&target, None, &destination),
        authority(),
        &bench.store,
        &MaterializationCache::under(&sealed),
        &bench.registry,
    );
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
    let outcome = outcome.expect("a stopped apply is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted", "{reported:?}");
    let named = reported
        .refusal()
        .is_some_and(|refusal| refusal.path() == destination.join("one.txt"));
    assert!(
        named,
        "the refusal names the path it was bound for: {reported:?}"
    );
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"before\n",
        "the destination holds exactly what it held"
    );
    let residue: Vec<_> = contents(&destination)
        .into_keys()
        .filter(|path| path.to_string_lossy().contains(".giwri-publish."))
        .collect();
    assert!(
        residue.is_empty(),
        "and nothing was left beside it: {residue:?}"
    );
}

/// A node the attempt cannot even create beside its destination stops the
/// apply where it is. Nothing is displaced, because the staged node is
/// built before anything moves aside, and the rollback removes what the
/// attempt had already brought into being.
#[test]
fn a_staged_node_the_host_refuses_to_create_stops_the_apply() {
    let bench = Bench::new();
    let target = tree_of(
        &bench.store,
        &[
            ("one.txt", Laid::File(b"target\n")),
            ("sealed/new.txt", Laid::File(b"target\n")),
        ],
    );
    let destination = bench.destination(
        "out",
        &[
            ("one.txt", Laid::File(b"before\n")),
            ("sealed", Laid::Directory),
        ],
    );
    let sealed = destination.join("sealed");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");

    let outcome = bench.force(&target, None, &destination);
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
    let outcome = outcome.expect("a refused creation is still an outcome");
    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "reverted", "{reported:?}");
    let named = reported
        .refusal()
        .is_some_and(|refusal| refusal.path() == sealed.join("new.txt"));
    assert!(
        named,
        "the refusal names the node it could not build: {reported:?}"
    );
    assert_eq!(
        fs::read(destination.join("one.txt")).unwrap(),
        b"before\n",
        "the replacement that had already landed was put back"
    );
    let residue: Vec<_> = contents(&destination)
        .into_keys()
        .filter(|path| path.to_string_lossy().contains(".giwri-publish."))
        .collect();
    assert!(
        residue.is_empty(),
        "and nothing was left beside it: {residue:?}"
    );
}

/// Every accessor answers for every outcome the vocabulary admits, and
/// answers emptily for the ones that have nothing to say — so a caller
/// reading a `created` list off a refusal reads an absence rather than
/// somebody else's paths.
#[test]
fn every_outcome_answers_every_question_and_invents_nothing() {
    let refusal = || Refusal::at(PathBuf::from("out/one"), "refused".to_owned());
    let one = |name: &str| vec![PathBuf::from(name)];
    let shapes = [
        PublishAttemptOutcome::Created {
            created: one("out/a"),
        },
        PublishAttemptOutcome::RefusedCollision {
            collisions: vec![Collision::new(
                PathBuf::from("out/a"),
                NodeState::File,
                NodeState::Directory,
            )],
        },
        PublishAttemptOutcome::Partial {
            created: one("out/a"),
            refusal: refusal(),
        },
        PublishAttemptOutcome::Applied {
            created: one("out/a"),
            replaced: one("out/b"),
            removed: one("out/c"),
            residue: one("out/d"),
        },
        PublishAttemptOutcome::MergeConflicted {
            conflicts: vec![MergeConflict::restored(
                PathBuf::from("a"),
                NodeState::File,
                NodeState::File,
                NodeState::File,
            )],
        },
        PublishAttemptOutcome::Reverted { refusal: refusal() },
        PublishAttemptOutcome::Ambiguous {
            refusal: refusal(),
            unresolved: vec![refusal()],
            displaced: one("out/e"),
        },
    ];
    // One answer per outcome per question: how many paths (or conflicts,
    // or refusals) it names. Everything else is empty, which is the claim.
    let expected = [
        [1, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 1, 0, 0],
        [1, 0, 0, 0, 0, 0, 0],
        [1, 1, 1, 1, 0, 0, 0],
        [0, 0, 0, 0, 0, 1, 0],
        [0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 1],
    ];
    for (outcome, expected) in shapes.iter().zip(expected) {
        let shape = outcome.keyword();
        let asked = [
            outcome.created().len(),
            outcome.replaced().len(),
            outcome.removed().len(),
            outcome.residue().len(),
            outcome.collisions().len(),
            outcome.conflicts().len(),
            outcome.displaced().len(),
        ];
        assert_eq!(asked, expected, "for {shape}");
        assert_eq!(
            outcome.unresolved().len(),
            usize::from(shape == "ambiguous"),
            "for {shape}"
        );
    }
}

/// A directory this attempt brought into existence is progress it keeps
/// accounting for after something else stops the attempt.
///
/// `place_all` pushes a directory into `created` the moment
/// `create_directory` reports it fresh, before anything beneath it is
/// placed, so any honest refusal at the next step produces the shape this
/// asserts. Reporting it as a plain failure with no established path would
/// tell a recovery the destination was untouched, and the recovery would
/// then collide with the very directory this attempt made.
///
/// The refusal is real filesystem state rather than an injected one. The
/// walk's own tamper seams are `#[cfg(test)]` and reach only inside the
/// crate that holds them, so a test that raced through one would stop
/// racing the moment the walk moved — silently, and still passing. What
/// stops this attempt instead is the materialization cache: the directory
/// the bytes of `src/lib.rs` have to expand into is a directory that refuses
/// new entries, so that one value cannot be produced while every other entry
/// of the tree places normally. A bad node at the entry's name is replaced, so
/// an ordinary file there would be repaired rather than refused.
///
/// **This couples to the cache's `expanded/<physical identity>` layout**,
/// which the hook version did not. A change to that layout is a change to
/// this test, and the coupling is stated here rather than discovered from
/// a failure.
///
/// One thing the hook did cover is not covered here, deliberately: the
/// `NodeCreation::Incomplete` accounting arm. `DEFERRED.md` records why,
/// and what the honest route to it would cost.
#[test]
fn a_directory_that_could_not_be_finished_is_still_a_path_this_attempt_established() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let destination = workspace.path().join("out");
    let cache = cache(workspace.path());

    let value = store
        .preserve(DigestDomain::FileContent, b"pub fn main() {}\n")
        .expect("the fixture value preserves")
        .digest();
    let blocked = cache
        .root()
        .join("expanded")
        .join(giwri_store::physical_identity(&value).as_str());
    fs::create_dir_all(&blocked).expect("the entry's directory");
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o555)).expect("the blockade");

    let outcome = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
        .expect("a partial attempt is still a recorded outcome");
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o755)).expect("the blockade lifts");

    let reported = outcome.outcome();
    assert_eq!(reported.keyword(), "partial", "{reported:?}");
    assert!(
        reported.created().contains(&destination.join("src")),
        "the directory this attempt brought about is established: {reported:?}"
    );
    assert!(
        destination.join("src").is_dir(),
        "and it really is there, which is why saying so matters"
    );
    let refusal = reported.refusal().expect("a partial names its refusal");
    assert_eq!(refusal.path(), destination.join("src").join("lib.rs"));
    assert!(
        !destination.join("src").join("lib.rs").exists(),
        "nothing was placed in it, which is what a partial says"
    );
}

/// An attempt that reached a definite outcome without touching anything and
/// then could not be recorded is an ordinary failure, not an unrecorded
/// external effect: there is no effect to be uncertain about.
#[test]
fn a_refusal_that_wrote_nothing_and_cannot_be_recorded_is_an_ordinary_failure() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let root = project();
    let workspace = TempDir::new().expect("a temporary workspace");
    let tree = source(&store, root.path());
    let destination = workspace.path().join("out");
    fs::write(&destination, b"a file stands here\n").expect("the fixture file");
    let impossible = AuthorityContext::new(
        ObservationTimestamp::new(i64::MAX, ClockQuality::Unknown),
        PrincipalCandidates::none().select(),
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
        fixture_project(),
    );

    let refused = publish_safe(
        &tree,
        &destination,
        impossible,
        &store,
        &cache(workspace.path()),
        &registry,
    )
    .expect_err("2^63-1 has no exact JCS number");
    assert_eq!(
        failure(&refused),
        "encoding",
        "the collision was established before anything was written, so nothing is ambiguous"
    );
    assert!(std::error::Error::source(&refused).is_some());
    assert_eq!(
        fs::read(&destination).unwrap(),
        b"a file stands here\n",
        "and the destination is exactly as it was"
    );
    assert!(registry.is_empty(), "nothing was recorded");
}

/// The three operands of the three-way table: one path per resolution row,
/// plus a destination-only file that is in neither recorded state.
fn merge_operands(bench: &Bench) -> (ContentDigest, ContentDigest, Vec<(&'static str, Laid)>) {
    let base = tree_of(
        &bench.store,
        &[
            ("agreed.txt", Laid::File(b"same\n")),
            ("target-moved.txt", Laid::File(b"base\n")),
            ("destination-moved.txt", Laid::File(b"base\n")),
            ("both-moved.txt", Laid::File(b"base\n")),
            ("target-removed.txt", Laid::File(b"base\n")),
        ],
    );
    let target = tree_of(
        &bench.store,
        &[
            ("agreed.txt", Laid::File(b"same\n")),
            ("target-moved.txt", Laid::File(b"target\n")),
            ("destination-moved.txt", Laid::File(b"base\n")),
            ("both-moved.txt", Laid::File(b"target\n")),
            ("new-from-target.txt", Laid::File(b"target\n")),
        ],
    );
    let laid = vec![
        ("agreed.txt", Laid::File(&b"same\n"[..])),
        ("target-moved.txt", Laid::File(b"base\n")),
        ("destination-moved.txt", Laid::File(b"destination\n")),
        ("both-moved.txt", Laid::File(b"destination\n")),
        ("target-removed.txt", Laid::File(b"base\n")),
        ("mine.txt", Laid::File(b"disjoint\n")),
    ];
    (base, target, laid)
}

/// A temporary directory holding exactly `entries`, each a relative path
/// and the bytes (or link target) it holds — the readable way to say what
/// one operand of a three-way resolution is.
fn laid_out(entries: &[(&str, Laid)]) -> TempDir {
    let root = TempDir::new().expect("a temporary root");
    lay_out(root.path(), entries);
    root
}

/// What one fixture path holds.
#[derive(Clone, Copy)]
enum Laid {
    File(&'static [u8]),
    Executable(&'static [u8]),
    Link(&'static str),
    Directory,
}

fn lay_out(root: &Path, entries: &[(&str, Laid)]) {
    for (path, laid) in entries {
        let at = root.join(path);
        if let Some(parent) = at.parent() {
            fs::create_dir_all(parent).expect("the fixture parents");
        }
        match laid {
            Laid::Directory => fs::create_dir_all(&at).expect("the fixture directory"),
            Laid::Link(target) => {
                std::os::unix::fs::symlink(target, &at).expect("the fixture link");
            }
            Laid::File(bytes) => fs::write(&at, bytes).expect("the fixture file"),
            Laid::Executable(bytes) => {
                fs::write(&at, bytes).expect("the fixture file");
                fs::set_permissions(&at, fs::Permissions::from_mode(0o755))
                    .expect("the fixture is executable");
            }
        }
    }
}

/// The immutable tree one laid-out fixture preserves as.
fn tree_of(store: &Store, entries: &[(&str, Laid)]) -> ContentDigest {
    let root = laid_out(entries);
    source(store, root.path())
}

/// Every path beneath `root`, relative, with what it holds and its access
/// bits — the comparable form of "the destination holds exactly this".
fn state(root: &Path) -> BTreeMap<String, (NodeState, u32, Vec<u8>)> {
    contents(root)
        .into_iter()
        .map(|(path, held)| (path.to_string_lossy().into_owned(), held))
        .collect()
}

/// A destination and the project whose engine root the containment refusal
/// is asked about, ready for a displacing publication.
struct Bench {
    store: Store,
    registry: MemoryRecordRegistry,
    workspace: TempDir,
}

impl Bench {
    fn new() -> Self {
        Self {
            store: store(),
            registry: MemoryRecordRegistry::new(),
            workspace: TempDir::new().expect("a temporary workspace"),
        }
    }

    fn project(&self) -> &Path {
        self.workspace.path()
    }

    fn cache(&self) -> MaterializationCache {
        cache(self.workspace.path())
    }

    /// A destination directory laid out exactly as `entries` says.
    fn destination(&self, name: &str, entries: &[(&str, Laid)]) -> PathBuf {
        let at = self.workspace.path().join(name);
        fs::create_dir_all(&at).expect("the destination directory");
        lay_out(&at, entries);
        at
    }

    /// The four operands a displacing publication reads as one statement.
    fn displacement<'a>(
        &'a self,
        target: &'a ContentDigest,
        base: Option<&'a ContentDigest>,
        destination: &'a Path,
    ) -> Displacement<'a> {
        Displacement {
            source_tree: target,
            base,
            destination,
            project_root: self.project(),
        }
    }

    fn force(
        &self,
        target: &ContentDigest,
        base: Option<&ContentDigest>,
        destination: &Path,
    ) -> Result<PublishOutcome, PublishFailure> {
        publish_force(
            self.displacement(target, base, destination),
            authority(),
            &self.store,
            &self.cache(),
            &self.registry,
        )
    }

    fn merge(
        &self,
        target: &ContentDigest,
        base: &ContentDigest,
        destination: &Path,
    ) -> Result<PublishOutcome, PublishFailure> {
        publish_merge(
            self.displacement(target, Some(base), destination),
            authority(),
            &self.store,
            &self.cache(),
            &self.registry,
        )
    }

    /// A displacing publication through a substituted rename/unlink seam.
    fn through(
        &self,
        mode: PublicationMode,
        target: &ContentDigest,
        base: Option<&ContentDigest>,
        destination: &Path,
        ops: &dyn Mutations,
    ) -> Result<PublishOutcome, PublishFailure> {
        displacing(
            Displacing {
                mode,
                displacement: self.displacement(target, base, destination),
            },
            authority(),
            &self.store,
            &self.cache(),
            &self.registry,
            ops,
        )
    }
}

/// Every admitted identity of one record family.
fn identities(registry: &MemoryRecordRegistry, kind: RecordKind) -> Vec<RecordId> {
    registry
        .enumerate(Some(kind))
        .expect("reads")
        .iter()
        .map(giwri_store::RegisteredRecord::id)
        .collect()
}

fn encoded(record: &PublishAttempt) -> String {
    String::from_utf8(record.to_canonical_bytes().expect("encodes")).expect("UTF-8")
}

#[test]
fn a_storage_failure_carries_the_stores_own_error() {
    let error = StoreError::new("somewhere", StoreErrorKind::MissingContent);
    let wrapped = PublishFailure::from(error.clone());
    assert_eq!(wrapped.to_string(), error.to_string());
    assert!(std::error::Error::source(&wrapped).is_some());
    assert!(format!("{wrapped:?}").contains("Storage"));
}

/// The engine-reserved names are invalid destinations whatever stands at
/// them: §5 of the boundary semantics states that outright, and §5.1 fixes
/// the depth the refusal applies at. A standalone destination is the
/// operator-anchored reading — its anchor is the filesystem root or the
/// working directory, never a project root — so a reserved name anywhere
/// along it is somebody's engine-private or repository state, and the
/// refusal is a spelling question answered before the destination is
/// inspected at all.
#[test]
fn an_engine_reserved_destination_segment_is_refused_unobserved() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let project = project();
    let source = source(&store, project.path());
    let file_source = store
        .preserve(DigestDomain::FileContent, b"bytes\n")
        .expect("the fixture value preserves")
        .digest();
    let workspace = TempDir::new().expect("a temporary workspace");
    // One reserved root really is there and one is not: neither the
    // traversable one nor the absent one is authority to publish beneath.
    fs::create_dir_all(workspace.path().join(".git/hooks")).expect("the fixture reserved root");

    for spelled in [
        ".git/hooks/out",
        ".giwri/cache/out",
        "dist/.giwri/out",
        "dist/.git",
    ] {
        let destination = workspace.path().join(spelled);
        let refused = publish_safe(
            &source,
            &destination,
            authority(),
            &store,
            &cache(project.path()),
            &registry,
        )
        .unwrap_err();
        assert!(
            matches!(&refused, PublishFailure::Destination(refusal)
                    if refusal.path() == destination.as_path()
                        && refusal.message().contains("engine-reserved")),
            "{spelled} is a reserved-destination refusal: {refused}"
        );
        let refused = publish_safe_file(file_source, &destination, authority(), &store, &registry)
            .unwrap_err();
        assert!(
            matches!(&refused, PublishFailure::Destination(refusal)
                    if refusal.path() == destination.as_path()
                        && refusal.message().contains("engine-reserved")),
            "{spelled} is refused for a bare file too: {refused}"
        );
    }

    assert!(
        !workspace.path().join(".git/hooks/out").exists(),
        "nothing was created beneath the reserved root that was there"
    );
    assert!(
        !workspace.path().join(".giwri").exists(),
        "and the absent reserved root was never brought into existence"
    );
    assert!(
        !workspace.path().join("dist").exists(),
        "nor any ancestor of a reserved destination"
    );
    assert!(registry.is_empty(), "a spelling refusal records no attempt");

    // A name that merely spells a reserved one inside it is ordinary
    // content: the vocabulary is whole segments, not substrings.
    fs::create_dir_all(workspace.path().join("gitlike/.github")).expect("the fixture parent");
    for spelled in [".gitignore", ".giwri-notes", "gitlike/.github/out"] {
        let destination = workspace.path().join(spelled);
        let published =
            publish_safe_file(file_source, &destination, authority(), &store, &registry)
                .expect("an ordinary destination publishes");
        assert_eq!(published.outcome().keyword(), "created", "{spelled}");
        assert_eq!(fs::read(&destination).expect("the file reads"), b"bytes\n");
    }
}

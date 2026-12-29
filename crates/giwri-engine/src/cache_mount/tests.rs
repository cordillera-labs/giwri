//! The cache store against a real filesystem: resolution and claims,
//! generation building and the replay of an overlay's upper layer, the
//! durable swap, and the trash-then-delete retention commands — with the
//! interleavings the plan names driven deterministically through
//! [`CACHE_HOOK`].

use super::*;
use giwri_domain::WakingId;
use giwri_grammar::CacheName;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn name(value: &str) -> CacheName {
    CacheName::new(value).expect("a cache name")
}

struct Project {
    root: tempfile::TempDir,
}

impl Project {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().expect("a temporary engine root"),
        }
    }

    /// A project on a filesystem that can hold a device whiteout. Overlayfs
    /// refuses to have one made through it, and a container's temporary
    /// directory is commonly on overlayfs; its `/dev/shm` is not.
    fn holding_device_erasures() -> Self {
        [std::env::temp_dir(), PathBuf::from("/dev/shm")]
            .into_iter()
            .filter_map(|parent| tempfile::tempdir_in(parent).ok())
            .find(|root| make_device_erasure(&root.path().join("probe")).is_ok())
            .map(|root| Self { root })
            .expect("the temporary directory or /dev/shm holds a device whiteout")
    }

    fn store(&self) -> CacheStore {
        CacheStore::beneath(self.root.path())
    }

    fn cache(&self, cache: &str) -> PathBuf {
        self.root.path().join(CACHE_DIRECTORY).join(cache)
    }

    /// What `current` names, entry by entry, or `None` when there is no
    /// current generation.
    fn current(&self, cache: &str) -> Option<BTreeMap<String, String>> {
        let current = self.cache(cache).join(CURRENT);
        fs::symlink_metadata(&current).ok()?;
        Some(tree(&fs::canonicalize(current).expect("current resolves")))
    }

    fn generations(&self, cache: &str) -> Vec<String> {
        names_starting(&self.cache(cache), GENERATION_PREFIX)
    }

    fn wakings(&self, cache: &str) -> Vec<String> {
        names_starting(&self.cache(cache), WAKING_PREFIX)
    }

    fn trash(&self, cache: &str) -> Vec<String> {
        names_starting(&self.cache(cache).join(TRASH), "")
    }
}

fn names_starting(directory: &Path, prefix: &str) -> Vec<String> {
    if !directory.exists() {
        return Vec::new();
    }
    let mut names: Vec<String> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with(prefix))
        .collect();
    names.sort();
    names
}

/// A directory, entry by entry: `file:<content>`, `exec:<content>`, `dir`,
/// or `link:<target>`.
fn tree(root: &Path) -> BTreeMap<String, String> {
    let mut entries = BTreeMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        for entry in fs::read_dir(root.join(&relative)).unwrap() {
            let entry = entry.unwrap();
            let path = relative.join(entry.file_name());
            let metadata = fs::symlink_metadata(entry.path()).unwrap();
            let shown = if metadata.file_type().is_symlink() {
                format!("link:{}", fs::read_link(entry.path()).unwrap().display())
            } else if metadata.is_dir() {
                pending.push(path.clone());
                "dir".to_owned()
            } else {
                let content = fs::read_to_string(entry.path()).unwrap();
                if metadata.permissions().mode() & 0o100 == 0 {
                    format!("file:{content}")
                } else {
                    format!("exec:{content}")
                }
            };
            entries.insert(path.display().to_string(), shown);
        }
    }
    entries
}

fn expected(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(path, shown)| ((*path).to_owned(), (*shown).to_owned()))
        .collect()
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// The 0/0 character device overlayfs writes as a whiteout, which an
/// unprivileged process may create since Linux 5.8.
fn make_device_erasure(path: &Path) -> posix::Result<()> {
    posix::sys::stat::mknod(
        path,
        posix::sys::stat::SFlag::S_IFCHR,
        posix::sys::stat::Mode::from_bits_truncate(0o600),
        posix::sys::stat::makedev(0, 0),
    )
}

fn device_erasure(root: &Path, relative: &str) {
    make_device_erasure(&root.join(relative)).expect("an unprivileged whiteout");
}

fn set_xattr(path: &Path, attribute: &str, value: &[u8]) {
    xattr::set(path, attribute, value).expect("the test filesystem carries user xattrs");
}

/// Seeds `cache` with one published generation holding `entries`.
fn seeded(project: &Project, cache: &str, entries: &[(&str, &str)]) {
    let claim = project
        .store()
        .claim(&name(cache), WakingId::generate())
        .unwrap();
    for (path, content) in entries {
        write(claim.upper(), path, content);
    }
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));
}

/// Runs `work` with `hook` installed for every point this thread reaches.
fn hooked<T>(hook: impl FnMut(CachePoint) + 'static, work: impl FnOnce() -> T) -> T {
    CACHE_HOOK.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
    let result = work();
    CACHE_HOOK.with(|slot| *slot.borrow_mut() = None);
    result
}

// ---- resolution ----

#[test]
fn a_new_cache_resolves_to_an_empty_first_generation_named_by_current() {
    let project = Project::new();
    let waking = WakingId::generate();
    let claim = project.store().claim(&name("cargo"), waking).unwrap();

    assert_eq!(claim.name(), &name("cargo"));
    assert_eq!(project.current("cargo"), Some(BTreeMap::new()));
    assert_eq!(
        project.generations("cargo"),
        [format!("{GENERATION_PREFIX}{}", claim.generation())]
    );
    assert_eq!(
        fs::canonicalize(claim.lower()).unwrap(),
        fs::canonicalize(project.cache("cargo").join(CURRENT)).unwrap()
    );
    let waking_dir = project
        .cache("cargo")
        .join(format!("{WAKING_PREFIX}{waking}"));
    assert_eq!(claim.upper(), waking_dir.join(UPPER));
    assert_eq!(claim.work(), waking_dir.join(WORK));
    assert!(fs::read_dir(claim.upper()).unwrap().next().is_none());
    assert!(project.cache("cargo").join(TRASH).is_dir());
    let generation = claim.generation();
    assert!(matches!(
        claim.publish(),
        CacheOutcome::Published { generation: published } if published != generation
    ));
    assert!(
        project.wakings("cargo").is_empty(),
        "the Waking directory is trashed"
    );
}

#[test]
fn a_current_that_names_a_missing_generation_resolves_as_an_empty_cache() {
    let project = Project::new();
    seeded(&project, "c", &[("a", "1")]);
    let current = project.cache("c").join(CURRENT);
    fs::remove_file(&current).unwrap();
    symlink("gen-01890a5d-ac96-774b-bcce-b302099a8057", &current).unwrap();

    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    assert_eq!(tree(claim.lower()), BTreeMap::new());
    assert_eq!(project.current("c"), Some(BTreeMap::new()));
    drop(claim);
}

// ---- publish replay ----

#[test]
fn new_changed_and_deleted_files_replay_onto_a_copy_of_current() {
    let project = Project::holding_device_erasures();
    seeded(
        &project,
        "c",
        &[
            ("keep", "k"),
            ("change", "old"),
            ("drop", "d"),
            ("dir/inner", "i"),
        ],
    );
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let upper = claim.upper().to_path_buf();
    write(&upper, "change", "new");
    write(&upper, "added", "a");
    device_erasure(&upper, "drop");
    fs::create_dir(upper.join("dir")).unwrap();
    write(&upper, "dir/more", "m");
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));

    assert_eq!(
        project.current("c"),
        Some(expected(&[
            ("keep", "file:k"),
            ("change", "file:new"),
            ("added", "file:a"),
            ("dir", "dir"),
            ("dir/inner", "file:i"),
            ("dir/more", "file:m"),
        ]))
    );
}

#[test]
fn both_erasure_forms_delete_and_an_x_opaque_marker_merges() {
    let project = Project::holding_device_erasures();
    seeded(
        &project,
        "c",
        &[
            ("device", "1"),
            ("xattr", "2"),
            ("opaque/old", "o"),
            ("merged/old", "m"),
        ],
    );
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let upper = claim.upper().to_path_buf();
    device_erasure(&upper, "device");
    fs::write(upper.join("xattr"), b"").unwrap();
    set_xattr(&upper.join("xattr"), "user.overlay.whiteout", b"y");
    fs::create_dir(upper.join("opaque")).unwrap();
    set_xattr(&upper.join("opaque"), "user.overlay.opaque", b"y");
    write(&upper, "opaque/new", "n");
    fs::create_dir(upper.join("merged")).unwrap();
    set_xattr(&upper.join("merged"), "user.overlay.opaque", b"x");
    write(&upper, "merged/new", "n");
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));

    assert_eq!(
        project.current("c"),
        Some(expected(&[
            ("opaque", "dir"),
            ("opaque/new", "file:n"),
            ("merged", "dir"),
            ("merged/old", "file:m"),
            ("merged/new", "file:n"),
        ]))
    );
}

#[test]
fn an_entry_that_changed_type_replaces_the_old_one_whole() {
    let project = Project::new();
    seeded(
        &project,
        "c",
        &[
            ("became-dir", "f"),
            ("became-file/x", "x"),
            ("became-link/y", "y"),
        ],
    );
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let upper = claim.upper().to_path_buf();
    fs::create_dir(upper.join("became-dir")).unwrap();
    set_xattr(&upper.join("became-dir"), "user.overlay.opaque", b"y");
    write(&upper, "became-dir/z", "z");
    write(&upper, "became-file", "now a file");
    symlink("/outside/the/generation", upper.join("became-link")).unwrap();
    let outcome = claim.publish();
    assert!(
        matches!(outcome, CacheOutcome::Published { .. }),
        "{outcome:?}"
    );

    assert_eq!(
        project.current("c"),
        Some(expected(&[
            ("became-dir", "dir"),
            ("became-dir/z", "file:z"),
            ("became-file", "file:now a file"),
            ("became-link", "link:/outside/the/generation"),
        ])),
        "a link pointing outside the generation is copied as the link, never followed"
    );
}

#[test]
fn overlay_control_xattrs_are_stripped_and_other_xattrs_kept() {
    let project = Project::new();
    seeded(&project, "c", &[("f", "1")]);
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let upper = claim.upper().to_path_buf();
    write(&upper, "f", "2");
    set_xattr(&upper.join("f"), "user.overlay.origin", b"");
    set_xattr(&upper.join("f"), "user.keep", b"me");
    fs::create_dir(upper.join("d")).unwrap();
    set_xattr(&upper.join("d"), "user.overlay.impure", b"y");
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));

    let current = fs::canonicalize(project.cache("c").join(CURRENT)).unwrap();
    let attributes = |path: &Path| -> Vec<String> {
        xattr::list(path)
            .unwrap()
            .map(|name| name.into_string().unwrap())
            .collect()
    };
    assert_eq!(attributes(&current.join("f")), ["user.keep"]);
    assert_eq!(
        attributes(&current.join("d")),
        [] as [std::string::String; 0]
    );
    assert!(
        attributes(&current)
            .iter()
            .all(|name| !name.starts_with("user.overlay.")),
        "the generation root carries no control xattr either"
    );
}

#[test]
fn an_unsupported_entry_or_a_redirect_or_metacopy_discards_the_publish_as_a_miss() {
    for poison in ["fifo", "redirect", "metacopy", "device"] {
        let project = Project::new();
        seeded(&project, "c", &[("f", "1")]);
        let before = project.current("c");
        let generations = project.generations("c");
        let claim = project
            .store()
            .claim(&name("c"), WakingId::generate())
            .unwrap();
        let upper = claim.upper().to_path_buf();
        write(&upper, "g", "2");
        match poison {
            "fifo" => posix::unistd::mkfifo(
                &upper.join("pipe"),
                posix::sys::stat::Mode::from_bits_truncate(0o600),
            )
            .unwrap(),
            "redirect" => {
                fs::create_dir(upper.join("moved")).unwrap();
                set_xattr(&upper.join("moved"), "user.overlay.redirect", b"/f");
            }
            "metacopy" => {
                fs::write(upper.join("meta"), b"").unwrap();
                set_xattr(&upper.join("meta"), "user.overlay.metacopy", b"");
            }
            _ => posix::sys::stat::mknod(
                &upper.join("null"),
                posix::sys::stat::SFlag::S_IFCHR,
                posix::sys::stat::Mode::from_bits_truncate(0o600),
                posix::sys::stat::makedev(1, 3),
            )
            .map_or((), drop),
        }
        let outcome = claim.publish();
        if poison == "device" && !matches!(outcome, CacheOutcome::Miss(_)) {
            // An unprivileged process cannot make a real device node; nothing
            // was planted, so the publish went ahead and says so.
            assert!(matches!(outcome, CacheOutcome::Published { .. }));
            continue;
        }
        let CacheOutcome::Miss(reason) = outcome else {
            panic!("{poison}: {outcome:?}");
        };
        assert_ne!(reason, "");
        assert_eq!(project.current("c"), before, "{poison}");
        assert_eq!(project.generations("c"), generations, "{poison}");
        assert!(project.wakings("c").is_empty(), "{poison}");
    }
}

// ---- generation immutability ----

#[test]
fn a_publish_never_writes_through_a_shared_inode_of_an_earlier_generation() {
    let project = Project::new();
    seeded(
        &project,
        "c",
        &[("truncate", "long content"), ("chmod", "c"), ("same", "s")],
    );
    let old = fs::canonicalize(project.cache("c").join(CURRENT)).unwrap();
    let before = tree(&old);
    let old_mode = fs::metadata(old.join("chmod"))
        .unwrap()
        .permissions()
        .mode();
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let upper = claim.upper().to_path_buf();
    write(&upper, "truncate", "");
    write(&upper, "chmod", "c");
    fs::set_permissions(upper.join("chmod"), fs::Permissions::from_mode(0o755)).unwrap();
    write(&upper, "xattr", "x");
    set_xattr(&upper.join("xattr"), "user.tag", b"t");
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));

    assert_eq!(tree(&old), before, "the earlier generation is unchanged");
    assert_eq!(
        fs::metadata(old.join("chmod"))
            .unwrap()
            .permissions()
            .mode(),
        old_mode
    );
    let new = fs::canonicalize(project.cache("c").join(CURRENT)).unwrap();
    assert_ne!(new, old);
    assert_eq!(
        fs::metadata(new.join("same")).unwrap().ino(),
        fs::metadata(old.join("same")).unwrap().ino(),
        "an unchanged file is shared by hardlink, not copied"
    );
    assert_eq!(fs::read_to_string(new.join("truncate")).unwrap(), "");
    assert_eq!(
        fs::metadata(new.join("chmod"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
}

#[test]
fn a_publish_builds_from_the_newest_current_not_the_mounted_generation() {
    let project = Project::new();
    seeded(&project, "c", &[("base", "b")]);
    let first = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let second = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    assert_eq!(first.generation(), second.generation());
    write(second.upper(), "from-second", "2");
    assert!(matches!(second.publish(), CacheOutcome::Published { .. }));
    write(first.upper(), "from-first", "1");
    assert!(matches!(first.publish(), CacheOutcome::Published { .. }));

    assert_eq!(
        project.current("c"),
        Some(expected(&[
            ("base", "file:b"),
            ("from-second", "file:2"),
            ("from-first", "file:1"),
        ]))
    );
}

// ---- claims and interleavings ----

#[test]
fn prune_never_deletes_a_generation_between_the_read_of_current_and_the_claim() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let rival = project.store();
    let mut raced = false;
    let claim = hooked(
        move |point| {
            if point == CachePoint::CurrentRead && !raced {
                raced = true;
                // Between the read and the claim: a publisher replaces current
                // and a prune removes the generation that was just read.
                let other = rival.claim(&name("c"), WakingId::generate()).unwrap();
                write(other.upper(), "v", "2");
                assert!(matches!(other.publish(), CacheOutcome::Published { .. }));
                rival.prune(Some(&name("c"))).unwrap();
            }
        },
        || {
            project
                .store()
                .claim(&name("c"), WakingId::generate())
                .unwrap()
        },
    );
    assert_eq!(
        tree(claim.lower()),
        expected(&[("v", "file:2")]),
        "the claim retried onto the generation that is current, never a deleted one"
    );
    assert_eq!(project.generations("c").len(), 1);
}

#[test]
fn prune_during_a_publish_build_leaves_both_the_base_and_the_new_generation() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    write(claim.upper(), "w", "2");
    let racer = project.store();
    let outcome = hooked(
        move |point| {
            if point == CachePoint::GenerationBuilt {
                racer.prune(None).unwrap();
            }
        },
        || claim.publish(),
    );
    assert!(matches!(outcome, CacheOutcome::Published { .. }));
    assert_eq!(
        project.current("c"),
        Some(expected(&[("v", "file:1"), ("w", "file:2")]))
    );
}

#[test]
fn clear_leaves_a_mounted_reader_and_an_in_progress_publisher_their_lower_trees() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let reader = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let publisher = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    write(publisher.upper(), "w", "2");
    let racer = project.store();
    let outcome = hooked(
        move |point| {
            if point == CachePoint::GenerationBuilt {
                assert_eq!(racer.clear(&name("c")).unwrap(), ClearOutcome::Cleared);
            }
        },
        || publisher.publish(),
    );
    assert!(matches!(outcome, CacheOutcome::Published { .. }));
    assert_eq!(
        project.current("c"),
        Some(expected(&[("v", "file:1"), ("w", "file:2")])),
        "a publish that swaps after a clear installs a live generation: a newer write"
    );
    let held = reader
        .held_lower()
        .expect("the claimed generation is still reachable");
    assert_eq!(held, reader.lower(), "a held generation is left for prune");
    assert_eq!(
        tree(&held),
        expected(&[("v", "file:1")]),
        "the reader's generation survives while it is claimed"
    );
    project.store().prune(None).unwrap();
    assert_eq!(tree(&held), expected(&[("v", "file:1")]));
    drop(reader);
    project.store().prune(None).unwrap();
    assert!(!held.exists(), "released, it is deleted");
}

#[test]
fn two_wakings_creating_the_first_generation_both_get_one_and_current_names_one() {
    let project = Project::new();
    let rival = project.store();
    let other = Rc::new(RefCell::new(None));
    let claimed = Rc::clone(&other);
    let first = hooked(
        move |point| {
            if point == CachePoint::GenerationBuilt && claimed.borrow().is_none() {
                *claimed.borrow_mut() =
                    Some(rival.claim(&name("c"), WakingId::generate()).unwrap());
            }
        },
        || {
            project
                .store()
                .claim(&name("c"), WakingId::generate())
                .unwrap()
        },
    );
    let second = other.borrow_mut().take().expect("the race ran");
    assert_ne!(first.generation(), second.generation());
    assert!(first.lower().is_dir() && second.lower().is_dir());
    let current = fs::read_link(project.cache("c").join(CURRENT)).unwrap();
    assert!(
        [first.generation(), second.generation()]
            .iter()
            .any(|generation| current == Path::new(&format!("{GENERATION_PREFIX}{generation}")))
    );
}

#[test]
fn two_concurrent_publishers_both_build_complete_generations_and_one_is_current() {
    let project = Project::new();
    seeded(&project, "c", &[("base", "b")]);
    let first = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let second = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    write(first.upper(), "one", "1");
    write(second.upper(), "two", "2");
    let mut second = Some(second);
    let inner = Rc::new(RefCell::new(None));
    let published = Rc::clone(&inner);
    let outcome = hooked(
        move |point| {
            if point == CachePoint::GenerationBuilt
                && let Some(second) = second.take()
            {
                *published.borrow_mut() = Some(second.publish());
            }
        },
        || first.publish(),
    );
    assert!(matches!(outcome, CacheOutcome::Published { .. }));
    assert!(matches!(
        *inner.borrow(),
        Some(CacheOutcome::Published { .. })
    ));
    let current = project.current("c").unwrap();
    assert!(
        current == expected(&[("base", "file:b"), ("one", "file:1")])
            || current == expected(&[("base", "file:b"), ("one", "file:1"), ("two", "file:2")])
            || current == expected(&[("base", "file:b"), ("two", "file:2")]),
        "{current:?}"
    );
    // The empty first generation seeding left, the base, and both new ones.
    assert_eq!(
        project.generations("c").len(),
        4,
        "both built, the base remains"
    );
}

// ---- crash and power-loss ordering ----

#[test]
fn the_swap_is_preceded_by_syncfs_and_followed_by_a_directory_fsync() {
    let project = Project::new();
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    write(claim.upper(), "f", "1");
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let recording = std::rc::Rc::clone(&seen);
    hooked(
        move |point| recording.borrow_mut().push(point),
        || claim.publish(),
    );
    assert_eq!(
        *seen.borrow(),
        [
            CachePoint::CurrentRead,
            CachePoint::GenerationOpened,
            CachePoint::GenerationBuilt,
            CachePoint::FilesystemSynced,
            CachePoint::Swapped,
            CachePoint::DirectorySynced,
        ]
    );

    // The first generation is installed with the same ordering.
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let recording = std::rc::Rc::clone(&seen);
    let first = hooked(
        move |point| recording.borrow_mut().push(point),
        || {
            project
                .store()
                .claim(&name("fresh"), WakingId::generate())
                .unwrap()
        },
    );
    drop(first);
    assert_eq!(
        *seen.borrow(),
        [
            CachePoint::WakingDirectoryMade,
            CachePoint::CurrentRead,
            CachePoint::GenerationBuilt,
            CachePoint::FilesystemSynced,
            CachePoint::CurrentAbsent,
            CachePoint::Swapped,
            CachePoint::DirectorySynced,
        ]
    );
}

#[test]
fn a_publisher_that_dies_before_the_swap_leaves_current_and_prune_removes_the_orphan() {
    for dying_at in [CachePoint::GenerationBuilt, CachePoint::FilesystemSynced] {
        let project = Project::new();
        seeded(&project, "c", &[("v", "1")]);
        let before = project.current("c");
        let claim = project
            .store()
            .claim(&name("c"), WakingId::generate())
            .unwrap();
        write(claim.upper(), "w", "2");
        let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            hooked(
                move |point| assert_ne!(point, dying_at, "the publisher dies here"),
                || claim.publish(),
            )
        }));
        CACHE_HOOK.with(|slot| *slot.borrow_mut() = None);
        assert!(died.is_err());
        assert_eq!(project.current("c"), before, "current is unchanged");
        // The empty first generation and the seeded one, and now the orphan.
        assert_eq!(
            project.generations("c").len(),
            3,
            "an orphan generation is left"
        );
        assert_eq!(
            project.wakings("c").len(),
            1,
            "and an abandoned Waking directory"
        );

        let report = project.store().prune(None).unwrap();
        assert_eq!(report.removed(), 3, "{report:?}");
        assert_eq!(project.generations("c").len(), 1);
        assert_eq!(project.wakings("c"), [] as [std::string::String; 0]);
        assert_eq!(project.trash("c"), [] as [std::string::String; 0]);
        assert_eq!(project.current("c"), before);
    }
}

#[test]
fn a_waking_directory_is_pruned_only_once_its_lock_is_free() {
    let project = Project::new();
    let live = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    // The overlay's own work directory is left at mode 000.
    let stuck = live.work().join("work");
    fs::create_dir(&stuck).unwrap();
    fs::set_permissions(&stuck, fs::Permissions::from_mode(0o000)).unwrap();

    project.store().prune(None).unwrap();
    assert_eq!(
        project.wakings("c").len(),
        1,
        "a live Waking keeps its directory"
    );
    drop(live);
    project.store().prune(None).unwrap();
    assert!(
        project.wakings("c").is_empty(),
        "an abandoned one is removed"
    );
    assert!(
        project.trash("c").is_empty(),
        "work/work at 000 does not stop the delete"
    );
}

#[test]
fn an_abnormal_exit_discards_the_wakings_writes_and_publishes_nothing() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let before = project.current("c");
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    write(claim.upper(), "w", "2");
    let outcome = claim.discard("the Waking timed out");
    assert_eq!(
        outcome,
        CacheOutcome::Discarded("the Waking timed out".to_owned())
    );
    assert_eq!(project.current("c"), before);
    assert_eq!(project.wakings("c"), [] as [std::string::String; 0]);
}

// ---- retention ----

#[test]
fn list_reports_each_cache_its_size_generations_and_use_and_names_malformed_entries() {
    let project = Project::new();
    seeded(&project, "a", &[("f", "0123456789")]);
    seeded(&project, "a", &[("g", "x")]);
    let live = project
        .store()
        .claim(&name("b"), WakingId::generate())
        .unwrap();
    // Content to measure: an empty directory takes no blocks on tmpfs.
    write(live.upper(), "w", "2");
    // A mounted overlay makes this one, and the kernel closes it.
    let closed = live.work().join("work");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    let caches = project.root.path().join(CACHE_DIRECTORY);
    fs::write(caches.join("stray-file"), b"").unwrap();
    fs::create_dir(caches.join("odd")).unwrap();
    fs::write(caches.join("odd").join("unexpected"), b"").unwrap();
    fs::create_dir(caches.join("bad.name")).unwrap();

    let listed = project.store().list().unwrap();
    let summary = |cache: &str| {
        listed
            .iter()
            .find_map(|entry| match entry {
                CacheEntry::Cache(summary) if summary.name().as_str() == cache => Some(summary),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{cache} in {listed:?}"))
    };
    assert_eq!(summary("a").generations(), 3);
    assert!(summary("a").bytes() > 0);
    assert!(!summary("a").in_use());
    assert!(summary("b").in_use());
    assert!(
        summary("b").bytes() > 0,
        "a mounted cache is still measured"
    );
    let malformed: Vec<&str> = listed
        .iter()
        .filter_map(|entry| match entry {
            CacheEntry::Malformed { name, reason } => {
                assert_ne!(reason, "");
                Some(name.as_str())
            }
            CacheEntry::Cache(_) => None,
        })
        .collect();
    assert_eq!(malformed, ["bad.name", "odd", "stray-file"]);
    drop(live);
}

#[test]
fn prune_keeps_current_and_claimed_generations_and_skips_malformed_caches() {
    let project = Project::new();
    seeded(&project, "a", &[("f", "1")]);
    seeded(&project, "a", &[("g", "2")]);
    seeded(&project, "b", &[("h", "3")]);
    seeded(&project, "b", &[("i", "4")]);
    let caches = project.root.path().join(CACHE_DIRECTORY);
    fs::create_dir(caches.join("odd")).unwrap();
    fs::write(caches.join("odd").join("unexpected"), b"keep").unwrap();

    let report = project.store().prune(Some(&name("a"))).unwrap();
    assert_eq!(report.removed(), 2, "{report:?}");
    assert_eq!(project.generations("a").len(), 1);
    assert_eq!(project.generations("b").len(), 3, "only the named cache");
    let report = project.store().prune(None).unwrap();
    assert_eq!(report.removed(), 2);
    assert_eq!(report.malformed(), ["odd"]);
    assert!(caches.join("odd").join("unexpected").exists());
    assert_eq!(
        project
            .store()
            .prune(Some(&name("absent")))
            .unwrap()
            .removed(),
        0
    );
}

#[test]
fn clear_moves_a_whole_cache_away_and_the_next_claim_starts_empty() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    assert_eq!(
        project.store().clear(&name("c")).unwrap(),
        ClearOutcome::Cleared
    );
    assert_eq!(project.current("c"), None);
    assert_eq!(project.generations("c"), [] as [std::string::String; 0]);
    assert_eq!(
        project.store().clear(&name("absent")).unwrap(),
        ClearOutcome::Absent
    );
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    assert_eq!(tree(claim.lower()), BTreeMap::new());
    drop(claim);
    let caches = project.root.path().join(CACHE_DIRECTORY);
    fs::write(caches.join("odd"), b"").unwrap();
    assert!(matches!(
        project.store().clear(&name("odd")),
        Ok(ClearOutcome::Malformed(_))
    ));
}

// ---- edges ----

#[test]
fn every_outcome_and_report_says_what_became_of_the_writes() {
    let generation = giwri_domain::CacheGenerationId::generate();
    for (outcome, said) in [
        (
            CacheOutcome::Published { generation },
            format!("published generation {generation}"),
        ),
        (
            CacheOutcome::Discarded("timed out".to_owned()),
            "discarded: timed out".to_owned(),
        ),
        (
            CacheOutcome::Miss("a fifo".to_owned()),
            "not published: a fifo".to_owned(),
        ),
        (
            CacheOutcome::Fallback("no overlay".to_owned()),
            "ran empty and unpublished: no overlay".to_owned(),
        ),
    ] {
        assert_eq!(outcome.to_string(), said);
        let report = CacheReport::new(name("c"), None, outcome);
        assert_eq!(report.to_string(), format!("cache 'c': {said}"));
        // What the attempt records says the same, and a published cache is
        // the ordinary case with nothing to record.
        assert_eq!(
            report.unpublished().map(|cache| cache.to_string()),
            (!said.starts_with("published")).then(|| report.to_string())
        );
    }
}

#[test]
fn a_current_that_is_not_a_link_resolves_empty_and_is_replaced() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let current = project.cache("c").join(CURRENT);
    fs::remove_file(&current).unwrap();
    fs::write(&current, b"not a link").unwrap();

    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    assert_eq!(tree(claim.lower()), BTreeMap::new());
    assert!(
        fs::symlink_metadata(&current)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn a_first_swap_that_loses_the_name_exchanges_with_the_winner_instead() {
    let project = Project::new();
    let rival = project.store();
    let mut raced = false;
    let first = hooked(
        move |point| {
            if point == CachePoint::CurrentAbsent && !raced {
                raced = true;
                drop(rival.claim(&name("c"), WakingId::generate()).unwrap());
            }
        },
        || {
            project
                .store()
                .claim(&name("c"), WakingId::generate())
                .unwrap()
        },
    );
    assert_eq!(
        fs::read_link(project.cache("c").join(CURRENT)).unwrap(),
        Path::new(&format!("{GENERATION_PREFIX}{}", first.generation())),
        "the last writer wins"
    );
}

#[test]
fn a_held_generation_removed_behind_the_cache_s_back_is_reported_missing() {
    let project = Project::new();
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    assert_eq!(
        project.store().clear(&name("c")).unwrap(),
        ClearOutcome::Cleared
    );
    remove_tree(&claim.held_lower().unwrap()).unwrap();
    assert_eq!(
        claim.held_lower().unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
}

#[test]
fn an_upper_directory_that_cannot_be_read_is_a_miss_naming_the_refusal() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let before = project.current("c");
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    let sealed = claim.upper().join("sealed");
    fs::create_dir(&sealed).unwrap();
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o000)).unwrap();
    let outcome = claim.publish();
    assert!(
        matches!(&outcome, CacheOutcome::Miss(reason) if reason.contains("could not be built")),
        "{outcome:?}"
    );
    assert_eq!(project.current("c"), before);
}

#[test]
fn a_cache_root_that_is_not_a_directory_is_an_error_everywhere() {
    let project = Project::new();
    fs::write(project.root.path().join(CACHE_DIRECTORY), b"").unwrap();
    assert!(project.store().list().is_err());
    assert!(project.store().prune(None).is_err());
    assert!(project.store().clear(&name("c")).is_err());
}

#[test]
fn a_generation_removed_between_its_open_and_its_lock_is_read_again() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let rival = project.store();
    let mut raced = false;
    let claim = hooked(
        move |point| {
            if point == CachePoint::GenerationOpened && !raced {
                raced = true;
                // Opened but not yet locked: a publisher replaces current and
                // a prune removes the generation behind the open handle.
                let other = rival.claim(&name("c"), WakingId::generate()).unwrap();
                write(other.upper(), "v", "2");
                assert!(matches!(other.publish(), CacheOutcome::Published { .. }));
                rival.prune(Some(&name("c"))).unwrap();
            }
        },
        || {
            project
                .store()
                .claim(&name("c"), WakingId::generate())
                .unwrap()
        },
    );
    assert_eq!(
        tree(claim.lower()),
        expected(&[("v", "file:2")]),
        "a lock on a removed directory holds nothing: the claim read current again"
    );
}

#[test]
fn a_waking_directory_pruned_before_its_lock_is_made_again() {
    let project = Project::new();
    let rival = project.store();
    let mut raced = false;
    let claim = hooked(
        move |point| {
            if point == CachePoint::WakingDirectoryMade && !raced {
                raced = true;
                rival.prune(None).unwrap();
            }
        },
        || {
            project
                .store()
                .claim(&name("c"), WakingId::generate())
                .unwrap()
        },
    );
    assert!(
        claim.upper().is_dir(),
        "the Waking made its directory again"
    );
    assert_eq!(project.wakings("c").len(), 1);
}

#[test]
fn a_publish_begun_after_a_clear_builds_from_the_wakings_writes_alone() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    write(claim.upper(), "w", "2");
    assert_eq!(
        project.store().clear(&name("c")).unwrap(),
        ClearOutcome::Cleared
    );
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));
    assert_eq!(
        project.current("c"),
        Some(expected(&[("w", "file:2")])),
        "a cleared cache is no base: only the newer write is installed"
    );
}

#[test]
fn a_held_trash_entry_is_left_for_a_later_prune() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let entry = project.cache("c").join(TRASH).join("held");
    fs::create_dir(&entry).unwrap();
    let held = lock_waiting(open_directory(&entry).unwrap(), FlockArg::LockShared).unwrap();
    project.store().prune(None).unwrap();
    assert_eq!(project.trash("c"), vec!["held".to_owned()]);
    drop(held);
    project.store().prune(None).unwrap();
    assert_eq!(project.trash("c"), Vec::<String>::new());
}

#[test]
fn a_publish_that_lands_while_a_clear_runs_stays_current() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let publisher = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    write(publisher.upper(), "w", "2");
    let mut publisher = Some(publisher);
    let outcome = Rc::new(RefCell::new(None));
    let landed = Rc::clone(&outcome);
    let cleared = hooked(
        move |point| {
            // After clear removed `current` and before it lists the
            // generations: the publisher swaps in its own and lets it go.
            if point == CachePoint::CurrentRemoved
                && let Some(publisher) = publisher.take()
            {
                *landed.borrow_mut() = Some(publisher.publish());
            }
        },
        || project.store().clear(&name("c")).unwrap(),
    );
    assert_eq!(cleared, ClearOutcome::Cleared);
    assert!(matches!(
        outcome.borrow().as_ref(),
        Some(CacheOutcome::Published { .. })
    ));
    assert_eq!(
        project.current("c"),
        Some(expected(&[("w", "file:2")])),
        "the newer write survives the clear and `current` names a live generation"
    );
    assert_eq!(project.generations("c").len(), 1);
}

#[test]
fn a_generation_a_concurrent_prune_removed_is_no_obstacle_to_a_clear() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let rival = project.store();
    let cleared = hooked(
        move |point| {
            if point == CachePoint::GenerationsListed {
                rival.prune(Some(&name("c"))).unwrap();
            }
        },
        || project.store().clear(&name("c")).unwrap(),
    );
    assert_eq!(cleared, ClearOutcome::Cleared);
    assert_eq!(project.current("c"), None);
    assert_eq!(project.generations("c"), Vec::<String>::new());
}

#[test]
fn a_generation_clear_cannot_open_is_an_error_and_never_a_success() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    let generation = project.cache("c").join(&project.generations("c")[0]);
    fs::set_permissions(&generation, fs::Permissions::from_mode(0o000)).unwrap();
    let refused = project.store().clear(&name("c")).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    fs::set_permissions(&generation, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn prune_empties_the_trash_of_whatever_nobody_holds() {
    let project = Project::new();
    seeded(&project, "c", &[("v", "1")]);
    fs::write(project.cache("c").join(TRASH).join("stray"), b"").unwrap();
    project.store().prune(None).unwrap();
    assert_eq!(project.trash("c"), Vec::<String>::new());
}

#[test]
fn a_link_and_a_directory_s_own_attributes_carry_into_the_next_generation() {
    let project = Project::new();
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    symlink("target", claim.upper().join("link")).unwrap();
    fs::create_dir(claim.upper().join("d")).unwrap();
    set_xattr(&claim.upper().join("d"), "user.old", b"o");
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));

    // The merged directory's copy-up dropped `user.old` and set `user.new`.
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    fs::create_dir(claim.upper().join("d")).unwrap();
    set_xattr(&claim.upper().join("d"), "user.new", b"n");
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));

    let current = fs::canonicalize(project.cache("c").join(CURRENT)).unwrap();
    assert_eq!(
        fs::read_link(current.join("link")).unwrap(),
        Path::new("target")
    );
    let attributes: Vec<String> = xattr::list(current.join("d"))
        .unwrap()
        .map(|name| name.into_string().unwrap())
        .collect();
    assert_eq!(attributes, ["user.new"]);
}

#[test]
fn the_cache_root_s_own_mode_and_attributes_survive_a_publish() {
    let project = Project::new();
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    fs::set_permissions(claim.upper(), fs::Permissions::from_mode(0o750)).unwrap();
    set_xattr(claim.upper(), "user.root", b"r");
    set_xattr(claim.upper(), "user.overlay.origin", b"");
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));

    let root_of = |project: &Project| fs::canonicalize(project.cache("c").join(CURRENT)).unwrap();
    let attributes = |path: &Path| -> Vec<String> {
        xattr::list(path)
            .unwrap()
            .map(|name| name.into_string().unwrap())
            .collect()
    };
    let root = root_of(&project);
    assert_eq!(
        fs::metadata(&root).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(attributes(&root), ["user.root"]);

    // The next Waking's merged root shows them, so an untouched upper root
    // carries them into the next generation rather than resetting them.
    let claim = project
        .store()
        .claim(&name("c"), WakingId::generate())
        .unwrap();
    assert_eq!(
        fs::metadata(claim.upper()).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(attributes(claim.upper()), ["user.root"]);
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));
    let root = root_of(&project);
    assert_eq!(
        fs::metadata(&root).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert_eq!(attributes(&root), ["user.root"]);
}

/// The layers are named for the separately executed helper, which cannot
/// resolve a name that runs through this process's descriptor table.
#[test]
fn a_claims_layers_are_named_for_another_program() {
    let project = tempfile::tempdir().unwrap();
    let held = Directory::open(project.path()).unwrap();
    let store = CacheStore::beneath(&held.descriptor_path());
    let claim = store
        .claim(&CacheName::new("c").unwrap(), WakingId::generate())
        .unwrap();
    let root = fs::canonicalize(project.path()).unwrap();
    for directory in [claim.lower(), claim.upper(), claim.work()] {
        assert!(directory.starts_with(&root), "{}", directory.display());
        assert!(directory.is_dir(), "{}", directory.display());
    }
}

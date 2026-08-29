//! Working out what a Runtime realization's userspace actually becomes inside
//! the private root.
//!
//! `agent-plans/2026-08-27-m2.2-oci-runtime-provider-plan.md` §9 states the law
//! this module serves:
//!
//! > **A sandboxed Waking sees its resolved Runtime realization, its declared
//! > execution view, GIWRI-created minimal facilities, and explicitly selected
//! > injections/effects — not arbitrary host state.**
//!
//! The realization supplies the base userspace and nothing else supplies any.
//! There is no ambient `/usr`, no ambient `/lib`, and no ambient `/etc`: a
//! sandbox binds what its specification names, so a payload's dynamic loader
//! and its libraries either came from the realization or the payload does not
//! run.
//!
//! # Why the whole-tree form is expanded rather than mounted
//!
//! A rootfs-shaped provider states one projection whose target is `/`, which is
//! the honest thing for it to say: the tree *is* the process root. It cannot be
//! mounted there. The sandbox root is the engine-owned tmpfs the pivot is
//! performed from, and a mount over it would hide the mount point the pivot
//! needs and every facility GIWRI is about to create. So the whole-tree form is
//! projected as the tree's own top-level entries — `/bin`, `/etc`, `/lib`,
//! `/usr` — each bound read-only into the tmpfs beside the facilities rather
//! than over them.
//!
//! # Why a symlink is reproduced rather than bound
//!
//! `mount(2)` resolves symlinks, so binding a top-level `lib64 -> lib` would
//! attach the *directory* at `/lib64` and lose the indirection. Inside the
//! sandbox `/lib64/ld-linux-x86-64.so.2` would then be a real path into a
//! second copy of `/lib`, which happens to work, while a link into a directory
//! the projection excluded would silently become a dangling nothing. The O0
//! spike measured a relative `lib64 -> lib` surviving extraction and resolving
//! correctly inside the mount namespace; reproducing the link keeps that true
//! rather than accidentally true.
//!
//! # Precedence
//!
//! Projection happens first, and everything applied afterwards wins where the
//! two collide:
//!
//! ```text
//! realization userspace   (read-only, first)
//!         then GIWRI's own /proc, /dev, /tmp and the secret facility
//!         then the workflow's declared scopes
//! ```
//!
//! The facilities are excluded from the whole-tree expansion outright rather
//! than mounted over, because GIWRI writes *into* `/dev` and into the secret
//! facility while building the root, and it cannot write into a read-only bind
//! of somebody else's `./dev`. A declared scope is not excluded: it is bound
//! over its projected path, which is an ordinary overmount, and
//! [`SandboxSpec::validate`] refuses the one arrangement that cannot work — a
//! scope *beneath* a projected path, whose mount point would have to be created
//! inside read-only userspace.

use crate::spec::SandboxSpec;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Where the old root is parked between `pivot_root` and its detachment.
///
/// It is a name inside the private root for the length of one syscall pair, so
/// no projection may occupy it.
pub const PIVOT_PARKING: &str = "oldroot";

/// One thing that must appear in the private root, already decided.
///
/// The helper does not classify anything: it applies these in order. That is
/// what keeps the decision — which entry is a directory, which is a file, which
/// is a link, and which is excluded because GIWRI supplies it — in library code
/// a test can reach without a kernel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectedEntry {
    /// A directory bound read-only at `target`, its mount point created first.
    Directory {
        /// The realization-local directory.
        source: PathBuf,
        /// Where the payload sees it.
        target: PathBuf,
    },
    /// A single file bound read-only at `target`, its mount point created as an
    /// empty file first.
    File {
        /// The realization-local file.
        source: PathBuf,
        /// Where the payload sees it.
        target: PathBuf,
    },
    /// A symlink reproduced at `target`, pointing exactly where the
    /// realization's own link points.
    Link {
        /// Where the payload sees the link.
        target: PathBuf,
        /// What it points at, verbatim — relative links stay relative.
        link: PathBuf,
    },
}

impl ProjectedEntry {
    /// Where the payload sees this entry.
    #[must_use]
    pub fn target(&self) -> &Path {
        match self {
            Self::Directory { target, .. }
            | Self::File { target, .. }
            | Self::Link { target, .. } => target,
        }
    }
}

/// A realization's userspace could not be read, and so could not be projected.
///
/// This is a setup failure rather than a refusal: the specification was
/// realizable and the tree it named turned out not to be readable or not to be
/// representable across the current UTF-8 sandbox request boundary, which is a
/// fact about this executor's local realization at this moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionFailure {
    path: PathBuf,
    detail: String,
}

impl ProjectionFailure {
    /// The realization-local path that could not be read.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the operating system said.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

impl fmt::Display for ProjectionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the Runtime realization at {} could not be read: {}",
            self.path.display(),
            self.detail
        )
    }
}

impl std::error::Error for ProjectionFailure {}

fn failure(path: &Path, error: &std::io::Error) -> ProjectionFailure {
    ProjectionFailure {
        path: path.to_path_buf(),
        detail: error.to_string(),
    }
}

/// Everything `spec`'s Runtime projections become inside the private root, in
/// the order the helper must apply them.
///
/// Empty for a realization that projects nothing, which is what the bootstrap
/// realization does and what every sandbox did before Runtime userspace
/// existed.
///
/// # Errors
///
/// Returns [`ProjectionFailure`] naming the realization-local path when a
/// projected tree cannot be listed, one of its entries cannot be inspected, or
/// an entry name cannot be represented by the current request protocol.
pub fn projected_entries(spec: &SandboxSpec) -> Result<Vec<ProjectedEntry>, ProjectionFailure> {
    let reserved = reserved_names(spec);
    let mut entries = Vec::new();
    for projection in spec.runtime() {
        if projection.is_whole_tree() {
            expand(projection.source(), &reserved, &mut entries)?;
        } else {
            entries.push(classify(projection.source(), projection.target())?);
        }
    }
    Ok(entries)
}

/// The top-level names inside the private root that a realization may not
/// supply, because GIWRI supplies them and writes into them.
fn reserved_names(spec: &SandboxSpec) -> Vec<String> {
    let mut reserved = vec![PIVOT_PARKING.to_owned()];
    for facility in spec.facilities() {
        if let Some(first) =
            Path::new(facility)
                .components()
                .find_map(|component| match component {
                    std::path::Component::Normal(name) => name.to_str(),
                    _ => None,
                })
        {
            reserved.push(first.to_owned());
        }
    }
    reserved
}

/// Projects a whole tree as its own top-level entries, in name order so that
/// one realization always produces one sequence.
fn expand(
    source: &Path,
    reserved: &[String],
    entries: &mut Vec<ProjectedEntry>,
) -> Result<(), ProjectionFailure> {
    // Collected through one `Result` rather than iterated lazily: a directory
    // that stops being readable partway through listing is the same fact as one
    // that could not be listed at all, and a partial base userspace is not a
    // thing this may hand back.
    let listing: Vec<fs::DirEntry> = fs::read_dir(source)
        .and_then(Iterator::collect)
        .map_err(|error| failure(source, &error))?;
    let mut names = Vec::new();
    for entry in listing {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str().map(str::to_owned) else {
            return Err(ProjectionFailure {
                path: entry.path(),
                detail:
                    "entry name is not valid UTF-8 and cannot cross the sandbox request boundary"
                        .to_owned(),
            });
        };
        if reserved.contains(&name) {
            continue;
        }
        names.push(name);
    }
    names.sort();
    for name in names {
        entries.push(classify(
            &source.join(&name),
            &PathBuf::from("/").join(&name),
        )?);
    }
    Ok(())
}

/// What one realization-local path has to become at `target`.
fn classify(source: &Path, target: &Path) -> Result<ProjectedEntry, ProjectionFailure> {
    // Asking for the link is how this asks whether there is one: `read_link`
    // answers for a symlink and refuses for everything else, so a link is
    // recognized and read in one step that cannot disagree with itself. The
    // refusal is deliberately not inspected — whatever the reason, the answer
    // is the same, and `symlink_metadata` below reports it properly if the path
    // is genuinely unreachable rather than merely not a link. Nothing here uses
    // `metadata`, which follows the link and gives the one answer a projection
    // must never take.
    if let Ok(link) = fs::read_link(source) {
        return Ok(ProjectedEntry::Link {
            target: target.to_path_buf(),
            link,
        });
    }
    let metadata = fs::symlink_metadata(source).map_err(|error| failure(source, &error))?;
    let source = source.to_path_buf();
    let target = target.to_path_buf();
    Ok(if metadata.is_dir() {
        ProjectedEntry::Directory { source, target }
    } else {
        ProjectedEntry::File { source, target }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{RuntimeProjection, ScopeGrant, SecretDelivery, Writability};
    use giwri_definition::ViewPath;
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    /// A materialized realization with the shape the O0 spike measured: a
    /// dynamically linked userspace, a relative `lib64 -> lib` symlink, a
    /// top-level file, and the empty `./dev`, `./proc`, `./tmp` and `./run` an
    /// image ships and GIWRI supplies itself.
    fn rootfs() -> tempfile::TempDir {
        let held = tempfile::tempdir().unwrap();
        let root = held.path();
        for directory in ["bin", "lib", "usr", "etc", "dev", "proc", "tmp", "run"] {
            fs::create_dir(root.join(directory)).unwrap();
        }
        fs::write(root.join("bin").join("sh"), b"#!/bin/sh\n").unwrap();
        fs::write(root.join("lib").join("libc.so.6"), b"elf").unwrap();
        fs::write(root.join(".dockerenv"), b"").unwrap();
        symlink("lib", root.join("lib64")).unwrap();
        held
    }

    fn spec(root: &Path) -> SandboxSpec {
        SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["/bin/sh".to_owned()],
            Duration::from_secs(1),
        )
        .projecting(vec![RuntimeProjection::new(
            root.to_path_buf(),
            PathBuf::from("/"),
        )])
    }

    fn targets(entries: &[ProjectedEntry]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| entry.target().display().to_string())
            .collect()
    }

    /// The whole shape of the projection, in one assertion: every top-level
    /// entry appears, in name order, classified as what it is; the facilities
    /// GIWRI creates itself do not; and the pivot's parking name could not.
    #[test]
    fn a_whole_tree_projects_as_its_top_level_entries_and_never_over_a_facility() {
        let held = rootfs();
        let root = held.path();
        let entries = projected_entries(&spec(root)).unwrap();

        assert_eq!(
            targets(&entries),
            [
                "/.dockerenv",
                "/bin",
                "/etc",
                "/lib",
                "/lib64",
                "/run",
                "/usr"
            ],
            "sorted, and without the /dev, /proc, /tmp GIWRI supplies"
        );
        assert_eq!(
            entries[0],
            ProjectedEntry::File {
                source: root.join(".dockerenv"),
                target: PathBuf::from("/.dockerenv"),
            }
        );
        assert_eq!(
            entries[1],
            ProjectedEntry::Directory {
                source: root.join("bin"),
                target: PathBuf::from("/bin"),
            }
        );
        assert_eq!(
            entries[4],
            ProjectedEntry::Link {
                target: PathBuf::from("/lib64"),
                link: PathBuf::from("lib"),
            },
            "a relative link is reproduced verbatim, never followed into a directory"
        );
        assert!(format!("{:?}", entries[4]).contains("Link"));
        assert_eq!(entries[4].clone(), entries[4]);
    }

    /// `/run` is not a GIWRI facility on its own — it is one only because this
    /// Waking's secret facility lives inside it, and a realization's `./run`
    /// bound read-only there is a credential with nowhere to be written.
    #[test]
    fn the_secret_facilitys_own_top_level_name_is_reserved_only_when_one_is_delivered() {
        let held = rootfs();
        let without = projected_entries(&spec(held.path())).unwrap();
        assert!(
            targets(&without).contains(&"/run".to_owned()),
            "with no secret delivered, /run is ordinary userspace"
        );

        let delivering = spec(held.path()).delivering(
            SecretDelivery::none().at_facility(ViewPath::new("/run/giwri-secrets").unwrap()),
        );
        let with = projected_entries(&delivering).unwrap();
        assert!(
            !targets(&with).contains(&"/run".to_owned()),
            "the facility's own path must remain writable while the root is built"
        );
    }

    /// The non-rootfs form: a provider that names where its userspace goes gets
    /// exactly that, with no expansion and no reserved-name filtering.
    #[test]
    fn a_projection_that_names_its_own_target_is_projected_there_unexpanded() {
        let held = rootfs();
        let placed = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        )
        .projecting(vec![
            RuntimeProjection::new(held.path().join("lib"), PathBuf::from("/nix/store")),
            RuntimeProjection::new(held.path().join("lib64"), PathBuf::from("/nix/alias")),
        ]);
        assert_eq!(
            projected_entries(&placed).unwrap(),
            [
                ProjectedEntry::Directory {
                    source: held.path().join("lib"),
                    target: PathBuf::from("/nix/store"),
                },
                ProjectedEntry::Link {
                    target: PathBuf::from("/nix/alias"),
                    link: PathBuf::from("lib"),
                },
            ]
        );
    }

    /// The regression the bootstrap realization must keep proving: no
    /// projection, nothing projected, and a sandbox built exactly as it was.
    #[test]
    fn a_realization_that_projects_nothing_produces_nothing() {
        let bare = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        );
        assert!(bare.runtime().is_empty());
        assert!(projected_entries(&bare).unwrap().is_empty());
    }

    /// A declared scope over a projected path is an ordinary overmount and is
    /// not excluded here; the ordering is what gives it precedence.
    #[test]
    fn a_declared_scope_does_not_remove_the_userspace_it_will_be_bound_over() {
        let held = rootfs();
        let shadowed = spec(held.path()).granting(vec![ScopeGrant::new(
            ViewPath::new("/etc").unwrap(),
            PathBuf::from("/views/w0/etc"),
            Writability::ReadOnly,
        )]);
        shadowed.validate().unwrap();
        assert!(
            targets(&projected_entries(&shadowed).unwrap()).contains(&"/etc".to_owned()),
            "the scope is bound over the projection, in that order, by the helper"
        );
    }

    #[test]
    fn a_realization_that_cannot_be_read_names_the_path_and_the_reason() {
        let absent = PathBuf::from("/nonexistent-realization-tree");
        let failure = projected_entries(&spec(&absent)).expect_err("there is no tree to project");
        assert_eq!(failure.path(), absent);
        assert!(failure.detail().contains("No such file"), "{failure}");
        assert!(
            failure
                .to_string()
                .contains("could not be read: No such file"),
            "{failure}"
        );
        assert_eq!(failure.clone(), failure);
        assert!(format!("{failure:?}").contains("ProjectionFailure"));
        let as_error: &dyn std::error::Error = &failure;
        assert!(as_error.source().is_none());

        let entry = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        )
        .projecting(vec![RuntimeProjection::new(
            absent.clone(),
            PathBuf::from("/opt"),
        )]);
        assert_eq!(
            projected_entries(&entry)
                .expect_err("there is nothing at that path")
                .path(),
            absent
        );
    }

    /// A tree that can be listed and then cannot be inspected is still a tree
    /// that cannot be projected, and the failure names the entry rather than
    /// the root: a readable directory whose entries cannot be reached is a
    /// different thing to diagnose than a missing realization.
    #[test]
    fn an_entry_that_cannot_be_inspected_fails_the_whole_projection() {
        use std::os::unix::fs::PermissionsExt as _;

        let held = rootfs();
        let root = held.path();
        // Readable but not searchable: `readdir` still lists the names and
        // every `stat` beneath it is refused.
        let mut permissions = fs::metadata(root).unwrap().permissions();
        permissions.set_mode(0o400);
        fs::set_permissions(root, permissions.clone()).unwrap();

        let failure = projected_entries(&spec(root)).expect_err("nothing beneath it can be read");

        permissions.set_mode(0o755);
        fs::set_permissions(root, permissions).unwrap();

        assert_eq!(
            failure.path(),
            root.join(".dockerenv"),
            "the first entry in name order is where it stopped"
        );
        assert!(failure.detail().contains("denied"), "{failure}");
    }

    /// A base userspace is all-or-nothing. If the current request protocol
    /// cannot represent one top-level entry, silently dropping it would launch
    /// a filesystem different from the realization the Waking records.
    #[test]
    fn an_unrepresentable_entry_fails_the_whole_projection() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt as _;

        let held = tempfile::tempdir().unwrap();
        fs::create_dir(held.path().join("bin")).unwrap();
        let unrepresentable = held.path().join(OsString::from_vec(b"\xffbad".to_vec()));
        fs::create_dir(&unrepresentable).unwrap();

        let failure = projected_entries(&spec(held.path()))
            .expect_err("a partial userspace must never be launched");
        assert_eq!(failure.path(), unrepresentable);
        assert!(failure.detail().contains("not valid UTF-8"), "{failure}");
    }
}

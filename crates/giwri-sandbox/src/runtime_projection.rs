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
//! # Why a special file is refused rather than projected
//!
//! Only three kinds of thing can be projected: a directory, a regular file, and
//! a symlink. A device node, a FIFO, or a socket is refused where it is found,
//! and a projected directory is walked in full before it is accepted, because a
//! directory is bound recursively and read-only binds do not neutralize a
//! device node — `crw-rw-rw-` bound read-only is still a character device.
//! Classifying only a tree's top-level names, which is all the expansion needs
//! for the *mount plan*, would authorize by inspection of a name while binding
//! a subtree nothing looked at. [`accept_tree`] states what that costs and what
//! it still does not observe.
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
//! inside read-only userspace. Under the whole-tree form the specification
//! cannot see that arrangement, because the covering path is a name the
//! realization happens to supply rather than a target anybody stated, so
//! [`accept_placements`] settles that half here, where the tree has been read.

use crate::spec::{ETC_FACILITY, SandboxSpec};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Where the old root is parked between `pivot_root` and its detachment.
///
/// It is a name inside the private root for the length of one syscall pair, so
/// no projection may occupy it.
pub const PIVOT_PARKING: &str = "oldroot";

/// Where the helper stages the engine-provided scratch surface before binding
/// its `tmp/` and `home/` subdirectories into place and detaching it.
///
/// A name inside the private root for the length of root construction, so no
/// projection may occupy it either. The surface is staged once and exposed
/// twice so that `/tmp` and the home facility share one recorded bound; how it
/// is staged — a bounded tmpfs today — is the one thing a different backing
/// would change.
pub const SCRATCH_STAGING: &str = "giwri-scratch";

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
            "the Runtime realization at {} could not be projected: {}",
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
/// projected tree cannot be listed, one of its entries cannot be inspected, an
/// entry name cannot be represented by the current request protocol, or an
/// entry anywhere beneath a projected directory is neither a regular file, a
/// directory, nor a symlink.
pub fn projected_entries(spec: &SandboxSpec) -> Result<Vec<ProjectedEntry>, ProjectionFailure> {
    let reserved = reserved_names(spec);
    let mut entries = Vec::new();
    for projection in spec.runtime() {
        if projection.is_whole_tree() {
            expand(projection.source(), &reserved, &mut entries)?;
            compose_etc(spec, projection.source(), &mut entries)?;
        } else {
            entries.push(classify(projection.source(), projection.target())?);
        }
    }
    accept_placements(spec, &entries)?;
    Ok(entries)
}

/// The node one entry occupies, with the inert trailing slash of an authored
/// target removed.
fn node(target: &Path) -> String {
    target.to_string_lossy().trim_end_matches('/').to_owned()
}

/// Refuses anything that would have to have a mount point created *inside* a
/// projected directory, which is a read-only bind of the engine-private
/// realization tree.
///
/// [`SandboxSpec::validate`] already refuses this arrangement for a projection
/// that names its own target, where the two paths settle it between them. The
/// whole-tree form is the case validation cannot settle: whether `/app/out`
/// sits inside projected userspace depends on whether the realization ships a
/// top-level `app`, which is a fact about the tree rather than about the
/// specification. So it is settled here, once, where the tree has actually been
/// read — before the helper binds anything, and with the same reason validation
/// gives, rather than as an `EROFS` from a `create_dir_all` several steps
/// later.
///
/// Only a projected directory is checked. Nothing can be placed beneath a
/// projected regular file at all, read-only or not, and a projected symlink is
/// reproduced rather than bound, so a path beneath one resolves wherever the
/// link points and is refused there if that is read-only userspace.
fn accept_placements(
    spec: &SandboxSpec,
    entries: &[ProjectedEntry],
) -> Result<(), ProjectionFailure> {
    for entry in entries {
        let ProjectedEntry::Directory { source, target } = entry else {
            continue;
        };
        let covering = node(target);
        let beneath = format!("{covering}/");
        for scope in spec.scopes() {
            if scope.view_path().as_node().starts_with(&beneath) {
                return Err(ProjectionFailure {
                    path: source.clone(),
                    detail: format!(
                        "{} is declared beneath the projected {covering}, where its mount point \
                         cannot be created because the projected userspace is read-only",
                        scope.view_path().as_node()
                    ),
                });
            }
        }
        for other in entries {
            let covered = node(other.target());
            if covered.starts_with(&beneath) {
                return Err(ProjectionFailure {
                    path: source.clone(),
                    detail: format!(
                        "the runtime projection at {covered} lies beneath the projected \
                         {covering}, where its mount point cannot be created because the \
                         projected userspace is read-only"
                    ),
                });
            }
        }
    }
    Ok(())
}

/// Projects an image's own `/etc` one level down, entry by entry, so GIWRI can
/// write its generated files beside them.
///
/// The image's `etc` is reserved from the top-level expansion, because GIWRI
/// writes into its own `/etc` and could not write into a read-only bind of the
/// image's. Each of its entries is then projected exactly as a top-level entry
/// is — a directory or file bound read-only, a link reproduced — except the
/// names GIWRI's template takes the place of ([`SandboxSpec::etc_replaced`]).
/// An image with no `etc` contributes nothing, and `/etc` holds only GIWRI's
/// files.
fn compose_etc(
    spec: &SandboxSpec,
    tree: &Path,
    entries: &mut Vec<ProjectedEntry>,
) -> Result<(), ProjectionFailure> {
    let source = tree.join(ETC_FACILITY.trim_start_matches('/'));
    match fs::symlink_metadata(&source) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(failure(&source, &error)),
        Ok(metadata) if !metadata.is_dir() => {
            return Err(ProjectionFailure {
                path: source,
                detail: "the image's etc is not a directory, so its entries cannot be composed \
                         with the files GIWRI generates there"
                    .to_owned(),
            });
        }
        Ok(_) => {}
    }
    let replaced: Vec<String> = spec.etc_replaced().into_iter().map(str::to_owned).collect();
    let mut composed = Vec::new();
    expand(&source, &replaced, &mut composed)?;
    for entry in composed {
        // `expand` targets an entry at `/<name>`; here it is `/etc/<name>`.
        let target = Path::new(ETC_FACILITY)
            .join(entry.target().strip_prefix("/").unwrap_or(entry.target()));
        entries.push(match entry {
            ProjectedEntry::Directory { source, .. } => {
                ProjectedEntry::Directory { source, target }
            }
            ProjectedEntry::File { source, .. } => ProjectedEntry::File { source, target },
            ProjectedEntry::Link { link, .. } => ProjectedEntry::Link { target, link },
        });
    }
    Ok(())
}

/// The top-level names inside the private root that a realization may not
/// supply, because GIWRI supplies them and writes into them.
fn reserved_names(spec: &SandboxSpec) -> Vec<String> {
    let mut reserved = vec![PIVOT_PARKING.to_owned(), SCRATCH_STAGING.to_owned()];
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

/// A realization-local path that is none of the three things a projection can
/// carry, named where it was found.
///
/// The mode is reported rather than a friendly kind name because it is the
/// whole of the fact and needs no branch to produce: a reader who has to know
/// whether it was a FIFO or a character device can read it off the octal.
fn unprojectable(path: &Path, metadata: &fs::Metadata) -> ProjectionFailure {
    use std::os::unix::fs::MetadataExt as _;

    ProjectionFailure {
        path: path.to_path_buf(),
        detail: format!(
            "mode {:#o} is neither a regular file, a directory, nor a symlink; a device node, \
             FIFO, or socket carried into a private root is authority GIWRI never granted, and \
             a read-only bind does not take it back",
            metadata.mode()
        ),
    }
}

/// Refuses a projected directory whose contents include anything a projection
/// may not carry, walking the whole tree beneath it.
///
/// # Why the whole tree, and what it costs
///
/// A directory is bound recursively (`MS_BIND | MS_REC`), so every special file
/// anywhere beneath it arrives inside the private root, and a read-only bind
/// does not neutralize one: a `/dev/kmem` or a socket bound read-only is still
/// a device node or a socket. Classifying only the entry itself would therefore
/// authorize by inspection of a name while binding a subtree nothing looked at.
/// So the tree is walked in full, one `symlink_metadata` per entry, before the
/// directory is accepted. For a rootfs-shaped realization that is tens of
/// thousands of `stat` calls on every launch — the honest price of the claim,
/// paid on the engine side rather than discovered by a payload. A realization
/// whose tree is stable could be checked once and remembered; nothing here
/// caches, because nothing here knows a realization's identity.
///
/// # What it does not observe
///
/// Two limits are stated rather than papered over. The walk is a snapshot: a
/// special file created between this check and the helper's bind is not seen,
/// which is why a realization tree is engine-private and not writable by any
/// payload. And a nested submount is traversed as an ordinary directory rather
/// than recognized as a mount — `symlink_metadata` alone cannot distinguish
/// one, and the portable answer would mean reading `/proc/self/mountinfo`,
/// which is host state this library deliberately does not consult. Its
/// *contents* are still walked and still refused if they are special files,
/// which is the property least authority actually needs; what is not detected
/// is the mount as such.
fn accept_tree(root: &Path) -> Result<(), ProjectionFailure> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        // Collected through one `Result` for the same reason [`expand`] does:
        // a listing that stops partway is the same fact as one that never
        // started, and a partially inspected subtree is not a subtree this may
        // accept.
        // The entry inspection joins the listing in one `Result` too: an entry
        // that vanishes between being listed and being inspected is a race
        // this walk cannot lose gracefully, and the directory it was listed in
        // is the honest locus for that fact.
        let listing: Vec<(PathBuf, fs::Metadata)> = fs::read_dir(&directory)
            .and_then(|entries| {
                entries
                    .map(|entry| {
                        let entry = entry?;
                        let path = entry.path();
                        let metadata = fs::symlink_metadata(&path)?;
                        Ok((path, metadata))
                    })
                    .collect()
            })
            .map_err(|error| failure(&directory, &error))?;
        for (path, metadata) in listing {
            let kind = metadata.file_type();
            if kind.is_dir() {
                pending.push(path);
            } else if !kind.is_file() && !kind.is_symlink() {
                return Err(unprojectable(&path, &metadata));
            }
        }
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
    // Three kinds are projectable and every other one is refused. Anything
    // else — a device node, a FIFO, a socket — would be carried into the
    // private root as itself, because a bind mount reproduces the object and a
    // read-only remount only forbids writing *through* it.
    if metadata.is_dir() {
        accept_tree(source)?;
        return Ok(ProjectedEntry::Directory {
            source: source.to_path_buf(),
            target: target.to_path_buf(),
        });
    }
    if metadata.is_file() {
        return Ok(ProjectedEntry::File {
            source: source.to_path_buf(),
            target: target.to_path_buf(),
        });
    }
    Err(unprojectable(source, &metadata))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{RuntimeProjection, ScopeGrant, SecretDelivery, Writability};
    use giwri_grammar::ViewPath;
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    /// A materialized realization of the whole-tree shape the O0 spike
    /// measured: a dynamically linked userspace, a relative `lib64 -> lib`
    /// symlink, a top-level file, and the empty `./dev`, `./proc`, `./tmp` and
    /// `./run` an image ships and GIWRI supplies itself.
    fn whole_tree() -> tempfile::TempDir {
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
        let held = whole_tree();
        let root = held.path();
        let entries = projected_entries(&spec(root)).unwrap();

        assert_eq!(
            targets(&entries),
            ["/.dockerenv", "/bin", "/lib", "/lib64", "/run", "/usr"],
            "sorted, and without the /dev, /proc, /tmp and /etc GIWRI supplies (this image's \
             etc is empty, so nothing of it is composed)"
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
            entries[3],
            ProjectedEntry::Link {
                target: PathBuf::from("/lib64"),
                link: PathBuf::from("lib"),
            },
            "a relative link is reproduced verbatim, never followed into a directory"
        );
        assert!(format!("{:?}", entries[3]).contains("Link"));
        assert_eq!(entries[3].clone(), entries[3]);
    }

    /// `/run` is not a GIWRI facility on its own — it is one only because this
    /// Waking's secret facility lives inside it, and a realization's `./run`
    /// bound read-only there is a credential with nowhere to be written.
    #[test]
    fn the_secret_facilitys_own_top_level_name_is_reserved_only_when_one_is_delivered() {
        let held = whole_tree();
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
        let held = whole_tree();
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

    /// The store-shaped form M2.3 brings: many sibling projections under one
    /// ancestor directory no projection supplies.
    ///
    /// Nothing here is a special case, and that is the measurement. The
    /// members are siblings, so no pair stands in the ancestor/descendant
    /// relation validation refuses; each is classified as what it is and
    /// targeted where it already lives; and `/nix/store` itself is never a
    /// projection, so nothing unrelated sitting beside them on this executor
    /// is carried in. The helper creates that ancestor as an ordinary
    /// directory in the private root's own tmpfs while making the mount
    /// points, which is what makes a member's native absolute path resolve,
    /// and Landlock grants write authority over nothing but the facilities and
    /// the declared writable scopes — so the skeleton is unwritable by the
    /// same rule that makes the rest of the private root unwritable, rather
    /// than by a rule invented for it.
    #[test]
    fn a_closure_of_sibling_store_paths_projects_member_by_member_at_its_own_paths() {
        let held = tempfile::tempdir().unwrap();
        let store = held.path();
        for member in ["aaa-env", "bbb-glibc", "ccc-unrelated"] {
            fs::create_dir(store.join(member)).unwrap();
        }
        fs::write(store.join("aaa-env").join("marker"), b"realized").unwrap();

        // The closure, and not the store: the unrelated member is on this
        // executor's store and is not projected, because nothing said it was
        // part of what was realized.
        let closure = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["/nix/store/aaa-env/bin/sh".to_owned()],
            Duration::from_secs(1),
        )
        .projecting(
            ["bbb-glibc", "aaa-env"]
                .iter()
                .map(|member| {
                    RuntimeProjection::new(
                        store.join(member),
                        PathBuf::from("/nix/store").join(member),
                    )
                })
                .collect(),
        )
        .granting(vec![ScopeGrant::new(
            ViewPath::new("/out").unwrap(),
            PathBuf::from("/views/w0/out"),
            Writability::Writable,
        )]);
        closure.validate().unwrap();

        assert_eq!(
            projected_entries(&closure).unwrap(),
            [
                ProjectedEntry::Directory {
                    source: store.join("bbb-glibc"),
                    target: PathBuf::from("/nix/store/bbb-glibc"),
                },
                ProjectedEntry::Directory {
                    source: store.join("aaa-env"),
                    target: PathBuf::from("/nix/store/aaa-env"),
                },
            ],
            "each member, in the order it was stated, at the path it already has"
        );
    }

    /// A real closure is not all directories, and each kind is carried as
    /// itself: a nixpkgs toolchain closure holds `*-wrapper-*-man` members
    /// that are links to sibling members, and a `*-strip.sh` member that is a
    /// regular file. The link is reproduced pointing exactly where it pointed —
    /// never bound, which would follow it — so it resolves inside the private
    /// root to the sibling projected beside it.
    #[test]
    fn a_closure_member_projects_as_the_kind_of_thing_it_is() {
        let held = tempfile::tempdir().unwrap();
        let store = held.path();
        fs::create_dir(store.join("aaa-rustc-man")).unwrap();
        symlink(
            "/nix/store/aaa-rustc-man",
            store.join("bbb-rustc-wrapper-man"),
        )
        .unwrap();
        fs::write(store.join("ccc-strip.sh"), b"#!/bin/sh\n").unwrap();

        let members = ["aaa-rustc-man", "bbb-rustc-wrapper-man", "ccc-strip.sh"];
        let closure = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            vec!["/nix/store/aaa-rustc-man/bin/sh".to_owned()],
            Duration::from_secs(1),
        )
        .projecting(
            members
                .iter()
                .map(|member| {
                    RuntimeProjection::new(
                        store.join(member),
                        PathBuf::from("/nix/store").join(member),
                    )
                })
                .collect(),
        );
        closure.validate().unwrap();

        assert_eq!(
            projected_entries(&closure).unwrap(),
            [
                ProjectedEntry::Directory {
                    source: store.join("aaa-rustc-man"),
                    target: PathBuf::from("/nix/store/aaa-rustc-man"),
                },
                ProjectedEntry::Link {
                    target: PathBuf::from("/nix/store/bbb-rustc-wrapper-man"),
                    link: PathBuf::from("/nix/store/aaa-rustc-man"),
                },
                ProjectedEntry::File {
                    source: store.join("ccc-strip.sh"),
                    target: PathBuf::from("/nix/store/ccc-strip.sh"),
                },
            ]
        );
    }

    /// The one arrangement the store shape could still get wrong: a member
    /// projected over the ancestor its siblings sit under.
    ///
    /// A provider that stated the store itself alongside a member would be
    /// asking for both a whole-store bind and a path inside it, and only one
    /// could survive the mount ordering. It is refused where every other
    /// overlapping pair is, by target rather than by anything knowing what a
    /// store is.
    #[test]
    fn a_member_and_the_directory_it_sits_in_cannot_both_be_projected() {
        let refused = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        )
        .projecting(vec![
            RuntimeProjection::new(PathBuf::from("/held/store"), PathBuf::from("/nix/store")),
            RuntimeProjection::new(
                PathBuf::from("/held/store/aaa-env"),
                PathBuf::from("/nix/store/aaa-env"),
            ),
        ])
        .validate()
        .expect_err("the store and a path inside it cannot both be bound");
        assert!(
            refused.to_string().contains("overlaps the one at"),
            "{refused}"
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
        assert_eq!(bare.runtime(), []);
        assert_eq!(
            projected_entries(&bare).unwrap(),
            [] as [crate::runtime_projection::ProjectedEntry; 0]
        );
    }

    /// A declared scope over a projected path is an ordinary overmount and is
    /// not excluded here; the ordering is what gives it precedence.
    #[test]
    fn a_declared_scope_does_not_remove_the_userspace_it_will_be_bound_over() {
        let held = whole_tree();
        let shadowed = spec(held.path()).granting(vec![ScopeGrant::new(
            ViewPath::new("/usr").unwrap(),
            PathBuf::from("/views/w0/usr"),
            Writability::ReadOnly,
        )]);
        shadowed.validate().unwrap();
        assert!(
            targets(&projected_entries(&shadowed).unwrap()).contains(&"/usr".to_owned()),
            "the scope is bound over the projection, in that order, by the helper"
        );
    }

    /// An image's own top-level `home` is excluded rather than mounted over:
    /// the name is GIWRI's, for the home facility.
    #[test]
    fn a_whole_trees_own_home_is_excluded_for_the_home_facility() {
        let held = whole_tree();
        fs::create_dir(held.path().join("home")).unwrap();
        let entries = projected_entries(&spec(held.path())).unwrap();
        assert!(!targets(&entries).contains(&"/home".to_owned()));
    }

    /// An image's `/etc` is composed with GIWRI's: its own entries projected
    /// one level down, except the account files and — under the generated
    /// template — every name-service file, whether or not this Waking is given
    /// that file. Under the realization's own name service, the image's three
    /// name-service files stand.
    #[test]
    fn an_images_etc_keeps_its_own_entries_beside_the_generated_files() {
        let held = whole_tree();
        let etc = held.path().join("etc");
        for name in [
            "passwd",
            "resolv.conf",
            "hosts",
            "nsswitch.conf",
            "os-release",
        ] {
            fs::write(etc.join(name), b"the image's\n").unwrap();
        }
        fs::create_dir(etc.join("ssl")).unwrap();

        let generated = targets(&projected_entries(&spec(held.path())).unwrap());
        assert!(!generated.contains(&"/etc".to_owned()), "{generated:?}");
        for kept in ["/etc/ssl", "/etc/os-release"] {
            assert!(
                generated.contains(&kept.to_owned()),
                "{kept}: {generated:?}"
            );
        }
        for replaced in [
            "/etc/passwd",
            "/etc/resolv.conf",
            "/etc/hosts",
            "/etc/nsswitch.conf",
        ] {
            assert!(
                !generated.contains(&replaced.to_owned()),
                "{replaced}: {generated:?}"
            );
        }

        let own = targets(
            &projected_entries(
                &spec(held.path()).resolving_names_through(giwri_grammar::NameService::Realization),
            )
            .unwrap(),
        );
        for kept in ["/etc/resolv.conf", "/etc/hosts", "/etc/nsswitch.conf"] {
            assert!(own.contains(&kept.to_owned()), "{kept}: {own:?}");
        }
        assert!(
            !own.contains(&"/etc/passwd".to_owned()),
            "the account is always GIWRI's"
        );
    }

    /// The composed `/etc`'s edges: an image with no `etc` contributes
    /// nothing and GIWRI's files stand alone; a link inside it is
    /// reproduced at its `/etc` path; an `etc` that is not a directory, or
    /// that cannot be inspected, refuses the projection naming it.
    #[test]
    fn a_composed_etc_reproduces_links_and_refuses_an_etc_it_cannot_list() {
        use std::os::unix::fs::PermissionsExt as _;

        let held = whole_tree();
        let etc = held.path().join("etc");
        symlink("../usr/share/zoneinfo/UTC", etc.join("localtime")).unwrap();
        let entries = projected_entries(&spec(held.path())).unwrap();
        assert!(entries.contains(&ProjectedEntry::Link {
            target: PathBuf::from("/etc/localtime"),
            link: PathBuf::from("../usr/share/zoneinfo/UTC"),
        }));

        fs::remove_dir_all(&etc).unwrap();
        let entries = projected_entries(&spec(held.path())).unwrap();
        assert!(
            entries
                .iter()
                .all(|entry| !entry.target().starts_with(crate::spec::ETC_FACILITY)),
            "an image without an etc composes none of its own"
        );

        symlink("usr/etc", &etc).unwrap();
        let failure = projected_entries(&spec(held.path())).expect_err("a linked etc");
        assert_eq!(failure.path(), etc);
        assert!(failure.detail().contains("not a directory"), "{failure}");

        // Only `etc` beneath a readable, unsearchable root: the top-level
        // expansion skips it as reserved, and composing it is what fails.
        let closed = tempfile::tempdir().unwrap();
        fs::create_dir(closed.path().join("etc")).unwrap();
        let mut permissions = fs::metadata(closed.path()).unwrap().permissions();
        permissions.set_mode(0o400);
        fs::set_permissions(closed.path(), permissions.clone()).unwrap();
        let failure = projected_entries(&spec(closed.path()));
        permissions.set_mode(0o755);
        fs::set_permissions(closed.path(), permissions).unwrap();
        let failure = failure.expect_err("its etc cannot be inspected");
        assert_eq!(failure.path(), closed.path().join("etc"));
        assert!(failure.detail().contains("denied"), "{failure}");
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
                .contains("could not be projected: No such file"),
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

        let held = whole_tree();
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

    /// The whole-tree hole `SandboxSpec::validate` cannot close: `/usr` is not
    /// named by the specification at all, it is a name the realization happens
    /// to supply, and a scope beneath it would need its mount point created
    /// inside a read-only bind of the shared realization tree. Refused once the
    /// tree has been read, before the helper binds anything.
    #[test]
    fn a_scope_beneath_a_whole_tree_projected_directory_is_refused_where_the_tree_is_read() {
        let held = whole_tree();
        let nested = |node: &str| {
            spec(held.path()).granting(vec![ScopeGrant::new(
                ViewPath::new(node).unwrap(),
                PathBuf::from("/views/w0/out"),
                Writability::Writable,
            )])
        };

        let conflicting = nested("/usr/local/out");
        conflicting
            .validate()
            .expect("the specification alone cannot tell that /usr is projected");
        let failure = projected_entries(&conflicting)
            .expect_err("the realization supplies /usr, and it is bound read-only");
        assert_eq!(failure.path(), held.path().join("usr"));
        assert!(
            failure.detail().contains(
                "/usr/local/out is declared beneath the projected /usr, where its mount point \
                 cannot be created because the projected userspace is read-only"
            ),
            "{failure}"
        );

        projected_entries(&nested("/app/out"))
            .expect("this realization supplies no /app, so the scope stands on the tmpfs root");
        projected_entries(&nested("/out"))
            .expect("a top-level scope is created on the tmpfs root and overmounts what is there");
        projected_entries(&nested("/run"))
            .expect("a scope at a projected path is an overmount, not a nested mount point");
    }

    /// The same rule between two projections: a placed projection beneath a
    /// name the whole-tree form supplied has no mount point either, and the
    /// pair is refused rather than discovered as an `EROFS`.
    #[test]
    fn a_projection_beneath_a_whole_tree_projected_directory_is_refused() {
        let held = whole_tree();
        let root = held.path();
        let stacked = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        )
        .projecting(vec![
            RuntimeProjection::new(root.to_path_buf(), PathBuf::from("/")),
            RuntimeProjection::new(root.join("lib"), PathBuf::from("/usr/local/lib")),
        ]);
        stacked
            .validate()
            .expect("neither target settles it: /usr is the realization's own name");

        let failure =
            projected_entries(&stacked).expect_err("its mount point is inside read-only /usr");
        assert_eq!(failure.path(), root.join("usr"));
        assert!(
            failure.detail().contains(
                "the runtime projection at /usr/local/lib lies beneath the projected /usr"
            ),
            "{failure}"
        );

        let beside = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        )
        .projecting(vec![
            RuntimeProjection::new(root.to_path_buf(), PathBuf::from("/")),
            RuntimeProjection::new(root.join("lib"), PathBuf::from("/nix/store/")),
        ]);
        beside
            .validate()
            .expect("a name the realization does not supply");
        assert_eq!(
            projected_entries(&beside).unwrap().len(),
            7,
            "the whole tree's six entries and the placed one, none of them nested in another: \
             its empty etc is GIWRI's facility, so contributes no entries of its own"
        );
    }

    /// Creates a FIFO, which is the cheapest special file to make without
    /// privilege and stands for the whole class a projection must refuse.
    fn fifo(at: &Path) {
        nix::unistd::mkfifo(
            at,
            nix::sys::stat::Mode::S_IRUSR | nix::sys::stat::Mode::S_IWUSR,
        )
        .unwrap();
    }

    /// A read-only bind does not neutralize a special file: it reproduces one.
    /// Whatever kind it is, it is refused where it was found rather than
    /// projected as though it were an ordinary file.
    #[test]
    fn a_special_file_at_the_top_level_is_refused_rather_than_projected_as_a_file() {
        let held = whole_tree();
        let root = held.path();
        let pipe = root.join("pipe");
        fifo(&pipe);

        let failure =
            projected_entries(&spec(root)).expect_err("a FIFO is not projectable userspace");
        assert_eq!(failure.path(), pipe);
        assert!(
            failure.detail().contains("neither a regular file"),
            "{failure}"
        );
        assert!(failure.detail().contains("FIFO, or socket"), "{failure}");

        let named = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        )
        .projecting(vec![RuntimeProjection::new(
            pipe.clone(),
            PathBuf::from("/opt/pipe"),
        )]);
        assert_eq!(
            projected_entries(&named)
                .expect_err("naming its own target does not make it projectable")
                .path(),
            pipe,
            "the non-whole-tree form is classified by the same rule"
        );
    }

    /// The defect a top-level check alone cannot see: a directory is bound
    /// recursively, so a device node, FIFO, or socket anywhere beneath it
    /// arrives inside the private root. The whole tree is walked before the
    /// directory is accepted.
    #[test]
    fn a_special_file_nested_inside_a_projected_directory_is_refused() {
        let held = whole_tree();
        let root = held.path();
        fs::create_dir(root.join("usr").join("share")).unwrap();
        let pipe = root.join("usr").join("share").join("pipe");
        fifo(&pipe);

        let failure = projected_entries(&spec(root))
            .expect_err("a recursive bind would carry the FIFO in with the directory");
        assert_eq!(failure.path(), pipe);
        assert!(
            failure.detail().contains("neither a regular file"),
            "{failure}"
        );

        let named = SandboxSpec::new(
            PathBuf::from("/engine/sandbox"),
            Vec::new(),
            Duration::from_secs(1),
        )
        .projecting(vec![RuntimeProjection::new(
            root.join("usr"),
            PathBuf::from("/usr"),
        )]);
        assert_eq!(
            projected_entries(&named)
                .expect_err("the same tree, named at its own target")
                .path(),
            pipe
        );
    }

    /// The walk reads every directory beneath a projected one, so a subtree
    /// that cannot be listed is the same all-or-nothing fact as a realization
    /// that cannot be listed — named at the subtree, not at the root.
    #[test]
    fn a_subtree_that_cannot_be_listed_fails_the_whole_projection() {
        use std::os::unix::fs::PermissionsExt as _;

        let held = whole_tree();
        let root = held.path();
        let closed = root.join("usr").join("private");
        fs::create_dir(&closed).unwrap();
        let mut permissions = fs::metadata(&closed).unwrap().permissions();
        permissions.set_mode(0o000);
        fs::set_permissions(&closed, permissions.clone()).unwrap();

        let failure = projected_entries(&spec(root)).expect_err("the walk cannot see inside it");

        permissions.set_mode(0o755);
        fs::set_permissions(&closed, permissions).unwrap();

        assert_eq!(failure.path(), closed);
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

//! Where an engine-private directory is, and the authority its two halves
//! carry.
//!
//! The mechanism that resolves it — a root opened the ordinary way, a
//! remainder descended one no-follow component at a time, cross-checked
//! against the kernel's own whole-path resolver — is
//! [`giwri_threshold::anchored_walk`]'s. What is here is the claim: which half
//! of a path is somebody's assertion about where their storage is, and which
//! half is nobody's and may hold only what the engine put there. That is a
//! question in GIWRI's vocabulary, so it stayed in GIWRI's crate when the
//! mechanism left.

use giwri_threshold::anchored_walk::AnchoredDirectory;
use std::io;
use std::path::{Path, PathBuf};

/// Where an engine-private directory is: a root somebody named, and the
/// remainder the engine composed beneath it.
///
/// The split is the whole content of the type, and it exists because the two
/// halves carry different authority. The root is a claim — an operator ran
/// `giwri` against this project, or a conformance harness pointed the engine at
/// this directory — and a claim is honoured, links and all, because a project
/// reached through a symbolic link is still that project. The remainder is
/// nobody's claim: it is `.giwri/runtime` and the names beneath it, spelled out
/// of this crate's own constants, so the only thing that may stand at any
/// component of it is the directory the engine put there.
///
/// Carrying the two together is what lets every consumer resolve the remainder
/// through [`AnchoredDirectory::open_beneath`] rather than re-splitting a
/// joined pathname at its last component — which was the earlier shape, and
/// which left every component but the last resolved the ordinary way.
#[derive(Debug, Clone)]
pub struct EnginePrivateLocation {
    root: PathBuf,
    relative: PathBuf,
}

impl EnginePrivateLocation {
    /// The engine-composed `relative` beneath the trusted `root`.
    #[must_use]
    pub fn beneath(root: impl Into<PathBuf>, relative: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            relative: relative.into(),
        }
    }

    /// A location the caller named outright, with no engine-composed remainder
    /// at all.
    ///
    /// For a harness that points the engine at a directory of its own choosing:
    /// there is nothing beneath the claim to protect, because the claim is the
    /// whole of the path.
    #[must_use]
    pub fn named(path: impl Into<PathBuf>) -> Self {
        Self {
            root: path.into(),
            relative: PathBuf::new(),
        }
    }

    /// The same location with its claimed root resolved against the working
    /// directory, where a relative spelling would otherwise survive into
    /// somewhere it cannot mean anything.
    ///
    /// Only the root half moves. The engine-composed remainder is a sequence of
    /// ordinary names by construction, and joining it on to make one absolute
    /// pathname would collapse the split the anchoring depends on.
    #[must_use]
    pub fn rooted_absolutely(mut self) -> Self {
        self.root = std::path::absolute(&self.root).unwrap_or(self.root);
        self
    }

    /// The location one component up the engine-composed remainder, or this
    /// location itself when the remainder has nothing left to drop.
    ///
    /// For a lock file that has to sit *beside* the directories it serializes
    /// rather than inside one of them: the provider that writes into
    /// `runtime/nix-held-roots` and the reclamation that empties it must both
    /// name the same file, and a file inside a directory reclamation may empty
    /// is not that file. A location a caller named outright has no remainder to
    /// climb and is its own scope, which is the honest answer for a harness
    /// pointing the engine at a directory of its own.
    #[must_use]
    pub fn enclosing(&self) -> Self {
        Self {
            root: self.root.clone(),
            relative: self
                .relative
                .parent()
                .map_or_else(PathBuf::new, Path::to_path_buf),
        }
    }

    /// The two halves joined, for display and for composing a path to hand to
    /// something that takes only a pathname.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.relative)
    }

    /// The same location with `name` appended to the engine-composed
    /// remainder — still beneath the same claimed root.
    #[must_use]
    pub fn join(&self, name: impl AsRef<Path>) -> Self {
        Self {
            root: self.root.clone(),
            relative: self.relative.join(name),
        }
    }

    /// The anchored directory this location names, refusing a symbolic link at
    /// any component of the remainder.
    ///
    /// # Errors
    ///
    /// As [`AnchoredDirectory::open_beneath`].
    pub(crate) fn open(&self) -> io::Result<AnchoredDirectory> {
        AnchoredDirectory::open_beneath(&self.root, &self.relative)
    }

    /// The same, creating any component of the remainder that is not there yet.
    ///
    /// # Errors
    ///
    /// As [`AnchoredDirectory::create_beneath`].
    pub(crate) fn create(&self) -> io::Result<AnchoredDirectory> {
        AnchoredDirectory::create_beneath(&self.root, &self.relative)
    }
}

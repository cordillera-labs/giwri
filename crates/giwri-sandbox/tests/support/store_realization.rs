//! The store-shaped realization both kernel-gated suites assemble, and the
//! host reads they both need to assemble one.
//!
//! # Why this is shared when the skip helpers are not
//!
//! An integration test is its own binary, and this crate's suites deliberately
//! restate the small things — the kernel probe, the fixture directory, the
//! output readers — so each file reads alone. This is the one place that trade
//! goes the other way. `tests/kernel_isolation.rs` measures M2.3 §8's
//! projection laws over a store-shaped realization and
//! `tests/network_conformance.rs` measures N4's network laws over one, and
//! what they hold in common is not prose: it is a *physical construction* that
//! has to match Nix's shape exactly for either measurement to mean anything —
//! this host's `ldd` answer, an `ld-*` loader put in one member, the libraries
//! it needs put beside it, each member seen at its own native absolute path,
//! and a payload started through that loader with an explicit library path.
//! Two spellings of that could drift apart while both suites still passed, and
//! then one of them would be measuring a shape Nix does not have.
//!
//! So the construction is one implementation, and each suite keeps only what
//! its own law is about: which members its closure holds, what goes in them,
//! and what its payload is told.
//!
//! # What stands in for a Nix-built binary, and what does not
//!
//! Neither gate host has Nix, so the executables are this host's own and their
//! ELF interpreter is this host's `/lib64/ld-linux-…` rather than a
//! `/nix/store/<glibc>/lib/ld-linux-…`. [`StoreClosure::command`] therefore
//! invokes the loader explicitly, from the member holding it, with a library
//! path into that same member — the resolution a `patchelf`-ed Nix binary
//! performs from its own ELF header, with GIWRI's test stating the paths
//! instead. Nothing here claims Nix built anything.

use giwri_sandbox::RuntimeProjection;
use std::path::{Path, PathBuf};

/// The member a closure keeps its loader and libraries in. Named the way Nix
/// names an output, because the point of a store-shaped specimen is that these
/// are the *native absolute paths* a projection binds at.
pub const C_LIBRARY_MEMBER: &str = "b1m9x2c4v7z0a8d5-c-library-2.40";

/// Where a store member is seen inside the sandbox: its own absolute store
/// path, unchanged. That it does not depend on where this executor holds the
/// store is the whole of what "native absolute path" means here.
pub fn member_at(member: &str) -> PathBuf {
    Path::new("/nix/store").join(member)
}

/// The absolute paths `program` is dynamically linked against, or `None` when
/// this host cannot answer.
pub fn dynamic_dependencies(program: &Path) -> Option<Vec<PathBuf>> {
    let output = std::process::Command::new("ldd")
        .arg(program)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut paths = Vec::new();
    for line in text.lines() {
        let candidate = line.rsplit(" => ").next().unwrap_or(line);
        let candidate = candidate.split(" (").next().unwrap_or(candidate).trim();
        let path = Path::new(candidate);
        if path.is_absolute() && path.is_file() {
            paths.push(path.to_path_buf());
        }
    }
    (!paths.is_empty()).then_some(paths)
}

/// Reproduces one host file at `destination`, with its mode, because a loader
/// that is not executable is not a loader.
///
/// A hard link first, and a copy only when the host cannot make one — the
/// store is a temporary directory and the file is this host's, so the two are
/// usually on one filesystem and usually are not (`/tmp` on its own mount, a
/// `TMPDIR` elsewhere) and either must work. The reason to try is size: every
/// store-shaped case reproduces the whole integration-test binary, and four of
/// them in one suite is four copies of it for no gain.
///
/// A link needs no `set_permissions` and must not be given one. It *is* the
/// host file — one inode under two names — so it already carries the mode the
/// copy path has to restore, and setting a mode on it would set the host
/// file's, which is not a test fixture's to touch. What both paths promise is
/// the same: a file at `destination` whose mode is the mode `held` has.
pub fn reproduce(held: &Path, destination: &Path) {
    use std::os::unix::fs::PermissionsExt as _;

    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    if std::fs::hard_link(held, destination).is_ok() {
        return;
    }
    std::fs::copy(held, destination).unwrap();
    let mode = std::fs::metadata(held).unwrap().permissions().mode();
    std::fs::set_permissions(destination, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A store on this executor's disk holding immutable members, of which a
/// stated closure is only some.
///
/// The shape is the point. Nothing here is a root filesystem, nothing is
/// mounted at `/`, and no member's contents resemble an FHS tree — an
/// executable lives in one member's `bin`, the loader and libraries it needs
/// live in [`C_LIBRARY_MEMBER`]'s `lib`, and both are named by absolute
/// `/nix/store/…` paths that must resolve *inside the sandbox* for the payload
/// to start at all.
pub struct StoreClosure {
    store: tempfile::TempDir,
    /// The loader's own file name inside the C library member's `lib`.
    loader: String,
}

impl StoreClosure {
    /// A store holding what `program` is linked against, or `None` with a
    /// printed reason when this host cannot say what that is.
    ///
    /// The skip is a skip rather than a failure for the same reason the kernel
    /// probes are: a host that cannot report its own dynamic linkage cannot be
    /// made to demonstrate a closure resolving across members, and pretending
    /// otherwise would measure nothing.
    pub fn assembled(case: &str, program: &Path) -> Option<Self> {
        let store = tempfile::tempdir().unwrap();
        let Some(dependencies) = dynamic_dependencies(program) else {
            println!(
                "SKIPPED {case}: this host's ldd could not report what {} needs, so there is no \
                 dynamically linked payload to resolve across store members",
                program.display()
            );
            return None;
        };
        let Some(loader) = dependencies
            .iter()
            .filter_map(|path| path.file_name()?.to_str())
            .find(|name| name.starts_with("ld-"))
            .map(str::to_owned)
        else {
            println!(
                "SKIPPED {case}: this host's {} names no ld-* loader, so a store member cannot \
                 be made to hold one",
                program.display()
            );
            return None;
        };

        let assembled = Self { store, loader };
        let library = Path::new(C_LIBRARY_MEMBER).join("lib");
        for dependency in &dependencies {
            assembled.place(&library, dependency);
        }
        Some(assembled)
    }

    /// Where this executor holds the store. `member_at` is where its members
    /// are *seen*, and the two are deliberately different paths.
    pub fn held(&self) -> &Path {
        self.store.path()
    }

    /// Reproduces `held` inside `directory` — a path relative to the store —
    /// under its own base name.
    pub fn place(&self, directory: &Path, held: &Path) {
        reproduce(
            held,
            &self.held().join(directory).join(held.file_name().unwrap()),
        );
    }

    /// Writes `contents` at `path`, relative to the store, creating whatever
    /// member directories it names.
    pub fn write(&self, path: &Path, contents: &[u8]) {
        let destination = self.held().join(path);
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::write(destination, contents).unwrap();
    }

    /// The stated closure, projected read-only member by member.
    ///
    /// The store directory itself is never among them. A whole-store bind
    /// would be one line shorter and would carry every unrelated package on
    /// this executor into every Waking, which is the ambient host state this
    /// milestone exists to expose.
    pub fn projections(&self, members: &[&str]) -> Vec<RuntimeProjection> {
        members
            .iter()
            .map(|member| RuntimeProjection::new(self.held().join(member), member_at(member)))
            .collect()
    }

    /// The command that starts the payload: the C library member's loader,
    /// told to find its libraries in that member, running `executable` — a
    /// path as it is *seen* — with `arguments`.
    pub fn command(&self, executable: &Path, arguments: &[&str]) -> Vec<String> {
        let library = member_at(C_LIBRARY_MEMBER).join("lib");
        let mut command = vec![
            library.join(&self.loader).display().to_string(),
            "--library-path".to_owned(),
            library.display().to_string(),
            executable.display().to_string(),
        ];
        command.extend(arguments.iter().map(|argument| (*argument).to_owned()));
        command
    }
}

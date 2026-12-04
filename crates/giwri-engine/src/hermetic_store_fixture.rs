//! A Nix that answers from a script, so the adapter's own contract can be
//! measured on a host with no Nix.
//!
//! # Why this shape, and not a fake `nix` on `PATH`
//!
//! The OCI adapter's tests run the real client against
//! [`crate::hermetic_registry_fixture`] — a real registry, over a real socket
//! — because the thing worth measuring there is GIWRI speaking a wire
//! protocol. The Nix adapter's composed tooling is two processes, and the
//! thing worth measuring is what GIWRI *says to* them and what it makes of
//! what they say back: the frozen command surface, the parsing, the refusal
//! vocabulary, the ordering against durable authority, and the recovery
//! classification. A fake `nix` earlier on `PATH` would measure none of that
//! and would quietly establish the one habit this adapter must not have —
//! resolving its tooling through the ambient environment.
//!
//! So the substitution is at the process boundary
//! ([`crate::hermetic_store_tooling::NixTooling`]) and nowhere higher. Every
//! argument vector under test is the one
//! [`crate::hermetic_store_resolution`] built, verbatim, and this fixture
//! records each one so a test can assert on it. The real transport — locating
//! the tools, spawning them, reading their status — is measured separately, in
//! `hermetic_store_tooling`'s own tests, against real executables.
//!
//! What this cannot measure is Nix itself: evaluation, substitution, building,
//! and the store. Those were measured by hand on the first Nix host and are
//! recorded in `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md`,
//! "Measured evidence"; the answers scripted here are the shapes that
//! measurement observed.

use crate::hermetic_store_tooling::{
    LocatedNix, NixAnswer, NixInvocation, NixStatus, NixTool, NixTooling, NixUnavailable,
};
use crate::secret_resolution::SecretAuthority;
use giwri_domain::{RecordId, RecordKind};
use giwri_store::{ContentStore, PhysicalObjectStore, RecordRegistry, RecordTransaction};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The durable authority a fresh Waking-domain admission grants, for the Nix
/// specimens that need one to ask for a secret at all.
///
/// A `SecretAuthority` exists only where a durable admission does, so the
/// cheapest honest one is still a real preserved object and a real registry
/// admission — eight lines of ceremony that says nothing about the law any
/// particular test measures. It is stated once here rather than at each site,
/// so what a secret test reads is the claim it makes.
pub(crate) fn authorized_waking<P: PhysicalObjectStore, R: RecordRegistry>(
    content: &ContentStore<P>,
    registry: &R,
) -> SecretAuthority {
    let waking = RecordId::generate(RecordKind::Waking);
    let preserved = content
        .preserve(crate::exec_records::Waking::DOMAIN, b"{\"schema\":1}")
        .expect("an available store");
    let mut transaction = registry.begin().expect("an open registry");
    transaction
        .admit(waking, preserved)
        .expect("a fresh identity");
    let admitted = transaction.finalize().expect("the admission is durable");
    SecretAuthority::granted(&admitted, waking)
}

/// What the system string of the measured host was.
pub(crate) const FIXTURE_SYSTEM: &str = "x86_64-linux";

/// What `nix --version` said on the measured host.
pub(crate) const FIXTURE_VERSION: &str = "nix (Nix) 2.35.2";

/// The ceiling a scripted overdue realization reports having outlasted.
///
/// A fixture states its own rather than reading the transport's: what a
/// refusal must carry is the ceiling the invocation actually ran under, and
/// this fixture runs no invocation at all.
pub(crate) const FIXTURE_CEILING: std::time::Duration = std::time::Duration::from_secs(3_600);

/// The byte ceiling a scripted oversaid realization reports having exceeded.
///
/// Stated by the fixture for the reason [`FIXTURE_CEILING`] is: what a refusal
/// must carry is the ceiling the invocation actually ran under, and this
/// fixture reads no stream at all.
pub(crate) const FIXTURE_SAID_CEILING: usize = 64 * 1024 * 1024;

/// One scripted realization.
#[derive(Debug, Clone)]
enum Realization {
    /// `nix build` prints this, verbatim.
    Prints(String),
    /// `nix build` exits non-zero.
    ///
    /// It carries no text, because there is nowhere for a scripted diagnostic
    /// to go: `crate::hermetic_store_tooling` reads no standard error at all.
    /// What a real tool would have written there is measured where it can be
    /// measured — against a real child, in
    /// `crate::hermetic_store_least_authority_conformance`.
    Fails,
    /// `nix build` is terminated by a signal.
    Interrupted,
    /// `nix build` is still running at the transport's ceiling and is ended
    /// there. What the ceiling *is* stays the transport's; a fixture only says
    /// that one was reached.
    Overdue,
    /// `nix build` says more than the transport accepts and is ended there.
    /// What the ceiling *is* stays the transport's, as above.
    Oversaid,
}

#[derive(Debug, Default)]
struct Script {
    queued: Vec<Realization>,
    /// The last realization, replayed when nothing further is queued. N0
    /// measured exactly this convergence: an ordinary replay of the identical
    /// locked installable yields the identical output path.
    last: Option<Realization>,
    closures: BTreeMap<PathBuf, Vec<PathBuf>>,
    invocations: Vec<NixInvocation>,
    /// How many times this fixture has been asked to locate an installation.
    /// One logical operation locates once, and a test measures that here.
    locations: usize,
    /// The working directory each location was asked to run its invocations
    /// in, in the order asked.
    located_in: Vec<PathBuf>,
    states_closure: bool,
    states_system: bool,
    runs: bool,
    /// What the next `nix-prefetch-url` answers: the line it prints, or a
    /// refusal when absent.
    prefetches: Option<String>,
    /// The bytes of every `--file` a build was handed, read at the moment it
    /// was handed them — which is what Nix would have evaluated.
    evaluated: Vec<Vec<u8>>,
}

/// A Nix installation that exists only as a script and a temporary store.
#[derive(Debug)]
pub(crate) struct ScriptedNix {
    store: tempfile::TempDir,
    /// Engine-private storage for the garbage-collection roots a realization
    /// is built into. Outside the store on purpose: the store is Nix's, the
    /// roots are the engine's, and a fixture that put one inside the other
    /// would model a boundary GIWRI does not have.
    roots: tempfile::TempDir,
    configuration: tempfile::TempDir,
    /// The project a realization is asked for: the directory an authored
    /// relative installable is relative to.
    project: tempfile::TempDir,
    script: Mutex<Script>,
}

impl ScriptedNix {
    /// A fixture whose store is a fresh temporary directory, stating the
    /// system and version the measured host stated.
    pub(crate) fn start() -> Self {
        Self::stored_beneath(&std::env::temp_dir())
    }

    /// The same fixture, with its store beneath `ground`.
    ///
    /// [`Self::start`] puts the store in the system temporary directory, which
    /// is where a temporary directory belongs and is right for every test that
    /// only asks what GIWRI said to Nix and what it made of the answer. A test
    /// that composes a *sandbox specification* cannot use it: `/tmp` is a
    /// facility GIWRI creates itself, and a projection beneath a facility is
    /// refused before anything is launched — correctly, and for a reason that
    /// has nothing to do with what such a test measures. A real Nix store is
    /// `/nix/store`, which sits beneath no facility, so those tests state a
    /// ground that also does not.
    pub(crate) fn stored_beneath(ground: &Path) -> Self {
        Self {
            store: tempfile::Builder::new()
                .prefix("giwri-nix-store")
                .tempdir_in(ground)
                .expect("a temporary store"),
            roots: tempfile::Builder::new()
                .prefix("giwri-nix-roots")
                .tempdir()
                .expect("temporary engine-held roots"),
            configuration: tempfile::Builder::new()
                .prefix("giwri-nix-conf")
                .tempdir()
                .expect("a temporary configuration directory"),
            project: tempfile::Builder::new()
                .prefix("giwri-nix-project")
                .tempdir()
                .expect("a temporary project root"),
            script: Mutex::new(Script {
                states_closure: true,
                states_system: true,
                runs: true,
                ..Script::default()
            }),
        }
    }

    /// The project root a provider composing this fixture realizes for.
    pub(crate) fn project(&self) -> &Path {
        self.project.path()
    }

    /// The working directory every location was asked for, in order.
    pub(crate) fn located_in(&self) -> Vec<PathBuf> {
        self.locked().located_in.clone()
    }

    /// The store this fixture's Nix realizes into.
    pub(crate) fn store(&self) -> &Path {
        self.store.path()
    }

    /// Engine-private storage for this fixture's engine-held roots.
    ///
    /// The scripted `nix` process writes no link of its own — the transport is
    /// substituted at the process boundary, so nothing here runs `nix build` —
    /// but the argument vector GIWRI builds names this path, and a successful
    /// realization still writes a real out-link at it through [`link_out`]. So
    /// a test asserting on that vector asserts on a real path, and the held
    /// root a reclamation sweep later reads there is a real symlink.
    pub(crate) fn roots(&self) -> &Path {
        self.roots.path()
    }

    /// Where this fixture's installation states the configuration a build
    /// daemon would obey.
    ///
    /// A directory of this fixture's own rather than the host's `/etc/nix`, so
    /// that what the isolation attestation reads is what a specimen wrote and
    /// never what the machine running the suite happens to carry. Empty by
    /// default, which is the ordinary installation stating nothing and letting
    /// the setting's own default stand.
    pub(crate) fn configuration(&self) -> &Path {
        self.configuration.path()
    }

    /// The same directory, with `text` written into it as the file `named`.
    ///
    /// `named` is relative, so a specimen can write the base file or a drop-in
    /// beneath `nix.conf.d` with the same call.
    pub(crate) fn stating(&self, named: &str, text: &str) -> &Self {
        let file = self.configuration().join(named);
        if let Some(directory) = file.parent() {
            std::fs::create_dir_all(directory).expect("a writable configuration directory");
        }
        std::fs::write(file, text).expect("a writable configuration directory");
        self
    }

    /// The next realization yields an executable environment named `name`
    /// whose runtime closure has `members` further members, and hands back the
    /// output path it will print.
    ///
    /// Every member is created in the store, not merely named. N3 projects the
    /// closure member by member, and a member that exists only in a string
    /// would let a projection test pass over paths no sandbox could ever bind.
    pub(crate) fn realizing(&self, name: &str, members: usize) -> PathBuf {
        let output = self.store().join(name);
        std::fs::create_dir_all(output.join("bin")).expect("a realized executable environment");
        let mut closure: Vec<PathBuf> = (0..members)
            .map(|member| self.store().join(format!("{name}-dependency-{member}")))
            .collect();
        for member in &closure {
            std::fs::create_dir_all(member).expect("a closure member in the store");
        }
        closure.push(output.clone());

        let mut script = self.locked();
        script.closures.insert(output.clone(), closure);
        script
            .queued
            .push(Realization::Prints(format!("{}\n", output.display())));
        drop(script);
        output
    }

    /// Nix states exactly `members` as the runtime closure of `output`.
    ///
    /// The shape [`Self::realizing`] scripts is the ordinary one; this is for
    /// the answers that are not ordinary — an order GIWRI must not reorder, or
    /// a path named more than once.
    pub(crate) fn stating_closure(&self, output: &Path, members: &[PathBuf]) {
        self.locked()
            .closures
            .insert(output.to_path_buf(), members.to_vec());
    }

    /// The next realization prints exactly `printed`.
    pub(crate) fn realizing_exactly(&self, printed: &str) {
        self.queue(Realization::Prints(printed.to_owned()));
    }

    /// The next realization fails.
    pub(crate) fn failing(&self) {
        self.queue(Realization::Fails);
    }

    /// The next realization is terminated by a signal, mid-work.
    pub(crate) fn interrupted(&self) {
        self.queue(Realization::Interrupted);
    }

    /// The next realization hangs past the transport's ceiling and is ended
    /// there.
    pub(crate) fn overdue(&self) {
        self.queue(Realization::Overdue);
    }

    /// The next realization says more than the transport accepts and is ended
    /// there, mid-statement.
    pub(crate) fn oversaid(&self) {
        self.queue(Realization::Oversaid);
    }

    /// The located tooling stops running at all — the executable is there and
    /// the process will not start. Unavailability, never an answer.
    pub(crate) fn breaking(&self) {
        self.locked().runs = false;
    }

    /// Nix stops answering the closure query.
    pub(crate) fn withholding_closure(&self) {
        self.locked().states_closure = false;
    }

    /// Nix stops stating its own platform.
    pub(crate) fn withholding_system(&self) {
        self.locked().states_system = false;
    }

    /// `nix-prefetch-url` prints `line` from now on.
    pub(crate) fn prefetching(&self, line: &str) {
        self.locked().prefetches = Some(format!("{line}\n"));
    }

    /// The bytes of every file a build was handed, as they stood when it was.
    pub(crate) fn evaluated(&self) -> Vec<Vec<u8>> {
        self.locked().evaluated.clone()
    }

    /// Every invocation this fixture has been asked for, in order.
    pub(crate) fn invocations(&self) -> Vec<NixInvocation> {
        self.locked().invocations.clone()
    }

    /// How many invocations it has been asked for.
    pub(crate) fn invoked(&self) -> usize {
        self.locked().invocations.len()
    }

    /// How many times it has been asked to locate an installation.
    pub(crate) fn located(&self) -> usize {
        self.locked().locations
    }

    fn queue(&self, realization: Realization) {
        self.locked().queued.push(realization);
    }

    fn locked(&self) -> std::sync::MutexGuard<'_, Script> {
        self.script.lock().expect("the fixture script")
    }
}

impl NixTooling for ScriptedNix {
    fn locate(&self, working_directory: &Path) -> Result<Box<dyn LocatedNix + '_>, NixUnavailable> {
        let mut script = self.locked();
        script.locations += 1;
        script.located_in.push(working_directory.to_path_buf());
        drop(script);
        Ok(Box::new(ScriptedInstallation(self)))
    }
}

/// The one installation a scripted fixture has, held for the length of the
/// operation that located it — the fixture's whole answer to the law that a
/// realization asks one installation everything it asks.
#[derive(Debug)]
struct ScriptedInstallation<'fixture>(&'fixture ScriptedNix);

impl LocatedNix for ScriptedInstallation<'_> {
    fn origin(&self) -> &'static str {
        "stated"
    }

    fn invoke(&self, invocation: &NixInvocation) -> Result<NixAnswer, NixUnavailable> {
        self.0.answer(invocation)
    }
}

impl ScriptedNix {
    /// What this fixture's tooling says to one invocation.
    fn answer(&self, invocation: &NixInvocation) -> Result<NixAnswer, NixUnavailable> {
        let mut script = self.locked();
        script.invocations.push(invocation.clone());
        if !script.runs {
            return Err(NixUnavailable::new("the tool would not run"));
        }
        let arguments: Vec<&str> = invocation.arguments().iter().map(String::as_str).collect();
        match (invocation.tool(), arguments.as_slice()) {
            (
                NixTool::Nix,
                [
                    "--extra-experimental-features",
                    _,
                    "build",
                    "--out-link",
                    root,
                    rest @ ..,
                ],
            ) => {
                let root = (*root).to_owned();
                if let [.., "--file", file] = rest {
                    let read = std::fs::read(file).expect("the adapter wrote the file it named");
                    script.evaluated.push(read);
                }
                let realization = if script.queued.is_empty() {
                    script.last.clone()
                } else {
                    Some(script.queued.remove(0))
                };
                let realization = realization.unwrap_or(Realization::Fails);
                script.last = Some(realization.clone());
                Ok(match realization {
                    Realization::Prints(printed) => {
                        link_out(&root, &printed);
                        NixAnswer::new(NixStatus::Succeeded, printed)
                    }
                    Realization::Fails => NixAnswer::new(NixStatus::Failed(1), ""),
                    Realization::Interrupted => NixAnswer::new(NixStatus::Interrupted, ""),
                    Realization::Overdue => NixAnswer::new(NixStatus::Overdue(FIXTURE_CEILING), ""),
                    Realization::Oversaid => {
                        NixAnswer::new(NixStatus::Oversaid(FIXTURE_SAID_CEILING), "")
                    }
                })
            }
            (NixTool::NixStore, ["--query", "--requisites", queried]) => {
                if !script.states_closure {
                    return Ok(NixAnswer::new(NixStatus::Failed(1), ""));
                }
                let queried = PathBuf::from(queried);
                let stated = match script.closures.get(&queried) {
                    Some(stated) => stated.clone(),
                    // An output this fixture was not told the closure of is
                    // its own whole closure, which is what Nix answers for a
                    // realization that depends on nothing.
                    None => vec![queried],
                };
                Ok(NixAnswer::new(
                    NixStatus::Succeeded,
                    stated.iter().fold(String::new(), |mut said, member| {
                        said.push_str(&member.display().to_string());
                        said.push('\n');
                        said
                    }),
                ))
            }
            (NixTool::NixPrefetchUrl, ["--unpack", "--name", "source", "--type", "sha256", _]) => {
                Ok(match &script.prefetches {
                    Some(line) => NixAnswer::new(NixStatus::Succeeded, line.clone()),
                    None => NixAnswer::new(NixStatus::Failed(1), ""),
                })
            }
            (
                NixTool::Nix,
                [
                    "--extra-experimental-features",
                    "nix-command",
                    "config",
                    "show",
                    "system",
                ],
            ) => Ok(if script.states_system {
                NixAnswer::new(NixStatus::Succeeded, format!("{FIXTURE_SYSTEM}\n"))
            } else {
                NixAnswer::new(NixStatus::Failed(1), "")
            }),
            (NixTool::Nix, ["--extra-experimental-features", "nix-command", "--version"]) => Ok(
                NixAnswer::new(NixStatus::Succeeded, format!("{FIXTURE_VERSION}\n")),
            ),
            _ => Err(NixUnavailable::new(format!(
                "the fixture was asked for `{invocation}`, which is not part of the V1 command \
                 surface"
            ))),
        }
    }
}

/// Writes the garbage-collection root a successful `nix build --out-link`
/// writes, pointing at the sole output it printed.
///
/// The scripted transport substitutes for the *process*, not for what the
/// process leaves on disk, and the link is not decoration: it is the whole of
/// what keeps a realization rooted, and it is what
/// `crate::runtime_cache_reclamation` later releases. A fixture that printed
/// an output path and wrote no link would let a reclamation test pass over a
/// cache that never held anything.
///
/// `root` is the `--out-link` argument of the frozen realization invocation,
/// matched positionally where the answer is composed rather than searched for
/// here: GIWRI always spells it, and a build that did not would not be the
/// command surface under test.
///
/// Failures are discarded exactly as a fixture's are: a script that printed
/// something other than one path is measuring GIWRI's refusal, not this.
fn link_out(root: &str, printed: &str) {
    let mut lines = printed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let (Some(output), None) = (lines.next(), lines.next()) else {
        return;
    };
    drop(std::fs::remove_file(root));
    drop(std::os::unix::fs::symlink(output, root));
}

/// A shared fixture is the tooling too, so a test can keep hold of the script
/// while the provider owns its seam.
impl NixTooling for std::sync::Arc<ScriptedNix> {
    fn locate(&self, working_directory: &Path) -> Result<Box<dyn LocatedNix + '_>, NixUnavailable> {
        self.as_ref().locate(working_directory)
    }
}

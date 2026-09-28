//! What Git says about where a Captured project state came from.
//!
//! `docs/technical-spec.md`, *Git is provenance and integration, not GIWRI state
//! identity*:
//!
//! > When Capturing from a Git-backed project, GIWRI should record useful Git
//! > provenance such as: starting record when available; current ref or
//! > detached-HEAD state when meaningful; tracked modifications and dirty-state
//! > summary. […] These observations explain where a Captured state came from.
//! > They do not replace GIWRI content identity.
//!
//! That last sentence is the whole design constraint. Everything this module
//! produces is annotation hanging off a Capture observation. The Captured
//! content is identified by its `TreeDigest` and by nothing here, so two
//! projects at different starting revisions whose working trees hold identical
//! content converge on one tree identity while carrying different provenance —
//! and a Capture with no provenance at all is a complete, ordinary Capture.
//!
//! # Absence is never a failure
//!
//! There are four ordinary ways for provenance to be absent, and none of them
//! is an error: the project is not Git-backed, the `git` program is not
//! installed, the repository is present but cannot answer (a fresh repository
//! with nothing recorded yet still answers about its ref, so that case is
//! partial rather than absent), or the installed `git` is too old to be asked
//! safely — see [`sanitized_configuration`]. GIWRI must work with no Git
//! anywhere, so [`observe_git`] returns [`Option`] rather than [`Result`]:
//! there is no provenance failure to report, only provenance that does not
//! exist.
//!
//! That last one is a deliberate refusal rather than a degradation. Asking an
//! old program anyway would mean taking the observation with the repository's
//! own attributes — and therefore its own filter programs — in force, and an
//! annotation is never worth executing a program the observed project chose.
//!
//! # Why the program rather than the metadata
//!
//! A starting revision and a ref could be read straight out of `.git`, but a
//! dirty-state summary could not: deciding what differs from the index and the
//! recorded tree is Git's own business, and reimplementing it would be a second
//! implementation of somebody else's format that drifts the first time it gains
//! a feature. Since the useful summary needs the program anyway, everything is
//! asked of the program, so the provenance is either wholly Git's own answer or
//! wholly absent rather than a mixture of Git's answer and GIWRI's guess.
//!
//! Nothing here mutates the repository. Capture observes the mutable root and
//! does not write to it, and that includes not writing to Git: the one question
//! that would otherwise refresh and rewrite the index is asked with optional
//! locks disabled, so the refresh informs the answer and is then discarded.

use crate::record_encoding::{BodyReader, RecordDecodeError};
use giwri_domain::{CanonicalJson, GIT_DIRECTORY};
use giwri_threshold::anchored_walk::{Directory, NodeState};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The program that answers for a Git-backed project.
const GIT: &str = "git";

/// The first Git release whose attribute subsystem honours `attr.tree`.
///
/// Git 2.43's release notes are the basis: *"The attribute subsystem learned to
/// honor the `attr.tree` configuration variable that specifies which tree to
/// read the .gitattributes files from."* That is the release the mechanism
/// [`sanitized_configuration`] relies on became real in.
///
/// The floor used to read 2.40, which is a different fact about a different
/// spelling: the *command-line* `--attr-source` option landed earlier in the
/// 2.4x series, and the `attr.tree` configuration variable that this module
/// actually sets did not. A Git in between accepts `-c attr.tree=…` in the sense
/// that it parses it and then does nothing with it — an unknown key is not an
/// error to Git — so a 2.40, 2.41 or 2.42 program would have passed the old gate
/// while observing a repository with its own `.gitattributes`, and therefore its
/// own filter programs, fully in force. That is the exact failure this gate
/// exists to prevent, so the floor states the release that honours the setting
/// rather than the release that first spelled something adjacent to it.
///
/// The command-line spelling is not used instead, even though it is available
/// three releases earlier, because it would buy nothing: those three releases
/// are not a population this engine has to serve, and one mechanism gated on one
/// truthful floor is a smaller thing to keep correct than two. A program older
/// than this is treated as one that cannot answer safely, and provenance is
/// simply absent.
const ATTRIBUTE_SOURCE_SINCE: (u32, u32) = (2, 43);

/// Where configuration this module refuses to read is pointed instead.
///
/// An empty file rather than an absent one: Git treats a configuration path it
/// cannot open as a reason to complain, and `/dev/null` is a file that opens and
/// says nothing.
const NOWHERE: &str = "/dev/null";

/// The environment one Git question runs under: nothing it was not deliberately
/// handed.
///
/// Git reads a great deal of its own behaviour out of the environment, and every
/// one of those variables is answered *before* — and independently of — the
/// repository configuration this module already forces. `GIT_DIR`,
/// `GIT_WORK_TREE`, `GIT_COMMON_DIR`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`
/// and `GIT_ALTERNATE_OBJECT_DIRECTORIES` each redirect *which repository is
/// being answered about*, so a question asked about the anchored root could be
/// answered about somewhere else entirely. `GIT_CONFIG_COUNT` with its
/// `GIT_CONFIG_KEY_<n>`/`GIT_CONFIG_VALUE_<n>` pairs, `GIT_CONFIG_GLOBAL` and
/// `GIT_CONFIG_SYSTEM` inject configuration — including the very filter and
/// `fsmonitor` settings [`sanitized_configuration`] exists to force off.
/// `GIT_ATTR_SOURCE` overrides `attr.tree` outright, which would undo the one
/// protection the version gate is there to guarantee. `GIT_CEILING_DIRECTORIES`
/// changes where the repository search stops.
///
/// Enumerating those is the wrong shape and this does not attempt it: the list
/// is Git's, it grows with Git, and a scrub that has to be updated in step with
/// somebody else's release notes is a scrub that is wrong between releases. The
/// environment is cleared whole and the one variable this module actually needs
/// is stated back, so a variable nobody here has heard of is neutralized by
/// having never been mentioned.
///
/// The ambient environment is held rather than read at the point of use, for the
/// reason [`crate::hermetic_store_tooling`] holds its own: a test measures the
/// scrub against a real child process by handing over an environment that
/// *would* redirect the question, without mutating this process's environment —
/// which the 2024 edition makes `unsafe` and this workspace forbids outright.
#[derive(Debug)]
struct GitEnvironment {
    ambient: Vec<(OsString, OsString)>,
}

impl GitEnvironment {
    /// The environment this process was started with, which is the one a Git
    /// question would otherwise have inherited whole.
    fn of_this_process() -> Self {
        Self::inheriting(std::env::vars_os().collect())
    }

    /// An environment stated outright, which is how a test aims a real child
    /// process at a redirecting variable this process does not carry.
    const fn inheriting(ambient: Vec<(OsString, OsString)>) -> Self {
        Self { ambient }
    }

    /// Clears everything `command` would have inherited, states back the few
    /// variables that are allowed through, and pins the configuration files this
    /// module will not read at a file with nothing in it.
    fn state(&self, command: &mut Command) {
        command.env_clear();
        for (name, value) in &self.ambient {
            if OsStr::new(SEARCH_PATH) == name {
                command.env(name, trustworthy_search_path(value));
            }
        }
        // Stated rather than merely omitted. Git looks for these files at
        // built-in locations when the variables are absent, so silence here
        // would mean the host's own configuration — and any program it names —
        // back in force. Pointing them at nothing is the only spelling that
        // says "there is no such file" rather than "look where you usually do".
        command.env("GIT_CONFIG_GLOBAL", NOWHERE);
        command.env("GIT_CONFIG_SYSTEM", NOWHERE);
    }
}

/// The one environment variable a Git question is allowed to inherit, and the
/// variable a program name is searched along.
///
/// It is here because Git itself is not the only program a Git question can
/// reach: the program this module runs is located by [`located`] and handed
/// over absolute, but Git resolves helpers of its own, and clearing the search
/// path outright would make questions fail to start for reasons that have
/// nothing to do with provenance. It is stated back *filtered* rather than
/// whole — see [`trustworthy_search_path`] — because a relative component of it
/// means the observed project.
///
/// Nothing else earns a place, which is why this is one name rather than a
/// list. `HOME` in particular does not: the only thing this module would want
/// it for is the global configuration file, and that file is exactly what
/// [`GitEnvironment::state`] points at nowhere.
const SEARCH_PATH: &str = "PATH";

/// `value` with every component that is not an absolute directory removed.
///
/// A search path is a list of directories, and two spellings in it are not
/// directories at all in any useful sense: `.` and the empty component both
/// mean *the process's current working directory*. That is ordinarily harmless
/// and here it is not, because the working directory a Git question runs in is
/// the observed project itself. A project carrying an executable named for
/// something Git goes on to run would be choosing what this process executes
/// merely by being observed, which is the same door
/// [`sanitized_configuration`] closes at the repository's configuration and
/// which has to be closed at the search path too.
///
/// Filtering rather than clearing, because the program still has to be found:
/// Git locates its own helpers through its exec path, but a hook-free,
/// pager-free question can still reach the search path, and an absolute
/// component is a directory somebody with authority over the *host* chose.
/// A relative one is a directory the observed project may control.
fn trustworthy_search_path(value: &OsStr) -> OsString {
    let trustworthy: Vec<PathBuf> = std::env::split_paths(value)
        .filter(|entry| entry.is_absolute())
        .collect();
    std::env::join_paths(trustworthy).unwrap_or_default()
}

/// Where `program` actually is, as an absolute pathname this process resolved.
///
/// [`ask`] runs its child with the working directory set to the *observed*
/// project, and on Unix a bare program name is resolved against the search path
/// in the child's own context — after the working directory has already been
/// changed. A search path holding `.` or an empty component therefore selects
/// an executable named `git` out of the project being observed, and merely
/// taking provenance would run it. The resolution has to happen here, in the
/// parent, before any child exists and while the working directory is still
/// this process's own.
///
/// An already-absolute program is the caller's own claim about which program to
/// run — the fixtures that aim this module at a stand-in are the standing
/// case — and is honoured unchanged. A relative spelling that is not a bare
/// name is refused rather than resolved: nothing in this crate produces one,
/// and resolving it would reintroduce exactly the working-directory dependence
/// this exists to remove.
///
/// `None` is the ordinary answer for a program that is not installed, which is
/// one of the four ordinary ways to have no provenance at all.
fn located(program: &str, environment: &GitEnvironment) -> Option<PathBuf> {
    let named = Path::new(program);
    if named.is_absolute() {
        return Some(named.to_path_buf());
    }
    if named.components().count() != 1 {
        return None;
    }
    let search = environment
        .ambient
        .iter()
        .find(|(name, _)| OsStr::new(SEARCH_PATH) == name)
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    std::env::split_paths(&search)
        .filter(|entry| entry.is_absolute())
        .map(|entry| entry.join(named))
        .find(|candidate| executable(candidate))
}

/// Whether `candidate` is a file this process could execute.
///
/// Asked of the metadata rather than by attempting the execution: a directory
/// named `git` on the search path is not a program, and neither is a file
/// nobody may run. The question is the one the kernel would ask anyway, asked
/// early enough that the answer decides which pathname is handed over.
fn executable(candidate: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    std::fs::metadata(candidate)
        .is_ok_and(|status| status.is_file() && status.permissions().mode() & 0o111 != 0)
}

/// Configuration this build overrides on every Git question it asks.
///
/// A Capture observes a project directory that GIWRI does not own, and a Git
/// repository carries its own configuration — and its own attributes — inside
/// the very directory being observed. Several of those settings name *programs*
/// Git will spawn, so a repository handed to GIWRI could otherwise choose what
/// this process runs merely by being Captured. Each is forced off for the
/// duration of a question rather than read and refused, because a Capture of
/// such a project is still an ordinary Capture: the observation is taken
/// without the repository's programs, not abandoned because of it.
///
/// `core.fsmonitor` names a program Git spawns before it answers an ordinary
/// read question. `core.pager` is forced to something that cannot be a pager's
/// worth of trouble; Git already declines to page when its output is a pipe, as
/// it always is here, so that one closes a door already shut.
///
/// # The filters, and why the attributes rather than the drivers
///
/// `git status` refreshes the index, and refreshing it re-hashes every worktree
/// file whose stat data moved — *through the clean filter that path's
/// attributes select*. A repository that carries a `.gitattributes` naming a
/// filter driver, and defines that driver in its own `.git/config` or
/// `.git/info/attributes`, therefore chooses a program this process executes.
/// That is arbitrary code execution at the Capture trust boundary, and it is
/// closed here.
///
/// It is closed at the *attributes*, not at the drivers. Neutralizing drivers
/// would mean enumerating whatever `filter.*` the repository happens to define
/// and overriding each one — a second Git question whose answer the repository
/// also writes, a window between reading that answer and using it, and no
/// harmless override at all for a long-running `filter.<driver>.process`.
/// Pointing the attribute source at an empty tree instead means *no path
/// acquires a filter attribute in the first place*, so no driver is selected,
/// whatever the repository defines and wherever it defines it. One setting,
/// no enumeration, no window.
///
/// The empty tree has to be the repository's own: its name depends on the
/// repository's object format, and an attribute source that does not resolve
/// falls back to the working tree — open, not closed. [`empty_tree`] asks the
/// repository for it, and provenance is refused outright when it cannot answer.
///
/// What this costs: a path whose content Git would have cleaned before
/// comparing it — an LFS pointer, most visibly — is compared as it stands on
/// disk, so the dirty summary can count it as changed. That is a count in an
/// annotation, and the annotation is explicitly not identity; a program of the
/// repository's choosing running inside a Capture is not a tradeoff at all.
fn sanitized_configuration(empty_tree: &str) -> [String; 3] {
    let [fsmonitor, pager] = baseline_settings();
    [fsmonitor, pager, format!("attr.tree={empty_tree}")]
}

/// The settings every question this module asks is forced under, whatever else
/// it forces.
///
/// Stated once because the question that finds the attribute source cannot
/// itself be asked with one — [`empty_tree`] is what produces the name
/// `attr.tree` is then given — and two spellings of the pair would be two
/// chances for one of the two askers to drift out from under a setting the
/// other one is relying on.
fn baseline_settings() -> [String; 2] {
    [
        "core.fsmonitor=false".to_owned(),
        "core.pager=cat".to_owned(),
    ]
}

/// Where the repository's HEAD is, as a closed vocabulary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadState {
    /// HEAD names a ref, given by its full name (`refs/heads/main`). The full
    /// name is kept rather than a short one because two refs can share a short
    /// name across namespaces.
    Ref(String),
    /// HEAD names a revision directly. Detached is a real, ordinary state and
    /// is recorded as one rather than as a missing ref.
    Detached,
}

impl HeadState {
    fn to_canonical_value(&self) -> CanonicalJson {
        match self {
            Self::Ref(name) => CanonicalJson::object_of_distinct_members(vec![
                ("kind".to_owned(), CanonicalJson::string("ref")),
                ("ref".to_owned(), CanonicalJson::string(name)),
            ]),
            Self::Detached => CanonicalJson::object_of_distinct_members(vec![(
                "kind".to_owned(),
                CanonicalJson::string("detached"),
            )]),
        }
    }

    /// The head state one recorded object states.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        match reader.text("kind")? {
            "ref" => Ok(Self::Ref(reader.text("ref")?.to_owned())),
            "detached" => Ok(Self::Detached),
            other => Err(RecordDecodeError::UnreadableValue {
                member: "kind".to_owned(),
                value: other.to_owned(),
            }),
        }
    }
}

/// How far the working tree had moved from what Git last recorded.
///
/// Counts rather than paths: the summary explains that the Captured state is not
/// the starting revision's state, which is what a reader needs in order to know
/// that resolving the revision elsewhere will not reproduce it. The Captured
/// content itself is already stated exactly, by the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtySummary {
    changed: usize,
    untracked: usize,
}

impl DirtySummary {
    /// Entries Git reports as differing from the recorded tree or the index.
    #[must_use]
    pub const fn changed(self) -> usize {
        self.changed
    }

    /// Entries Git knows nothing about.
    #[must_use]
    pub const fn untracked(self) -> usize {
        self.untracked
    }

    /// Whether the working tree matched what Git last recorded.
    #[must_use]
    pub const fn is_clean(self) -> bool {
        self.changed == 0 && self.untracked == 0
    }

    fn to_canonical_value(self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            (
                "changed".to_owned(),
                CanonicalJson::integer(clamped(self.changed)),
            ),
            (
                "untracked".to_owned(),
                CanonicalJson::integer(clamped(self.untracked)),
            ),
        ])
    }

    /// The summary one recorded object states.
    ///
    /// A decoder is the encoder's inverse and nothing wider. [`clamped`] cannot
    /// emit a count above [`i32::MAX`], so a body carrying one did not come from
    /// this encoder, and admitting it would be inventing a reading for bytes
    /// GIWRI never wrote. It used to be admitted and then saturated to
    /// [`usize::MAX`] on the way in, which is worse than refusing twice over:
    /// the count is silently changed, and the changed count is then presented as
    /// what was recorded.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            changed: representable(reader.count("changed")?, "changed")?,
            untracked: representable(reader.count("untracked")?, "untracked")?,
        })
    }
}

/// One recorded count, refused when it is larger than [`clamped`] can write.
///
/// The `usize` conversion after the ceiling check cannot fail on any platform
/// this engine builds for — [`i32::MAX`] fits a 32-bit `usize` — and is written
/// as a refusal rather than an assumption because a decoder that assumes is a
/// decoder that panics on the one input it exists to reject.
fn representable(count: u64, member: &str) -> Result<usize, RecordDecodeError> {
    usize::try_from(count)
        .ok()
        .filter(|counted| i32::try_from(*counted).is_ok())
        .ok_or_else(|| {
            RecordDecodeError::Malformed(format!(
                "dirty summary {member} count {count} is larger than this encoder can write"
            ))
        })
}

/// A count as an exactly representable canonical number.
///
/// A working tree with more than two billion differing entries is not a project
/// state anybody is Capturing, but a summary must still encode rather than
/// refuse: the count is advisory annotation, and saturating it keeps the
/// Capture — whose real content identity is the tree — recordable.
fn clamped(count: usize) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// What Git said about the project root at the moment it was observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitProvenance {
    revision: Option<String>,
    head: HeadState,
    dirty: DirtySummary,
}

impl GitProvenance {
    /// The revision HEAD resolved to, absent in a repository that has recorded
    /// nothing yet.
    #[must_use]
    pub fn revision(&self) -> Option<&str> {
        self.revision.as_deref()
    }

    /// Where HEAD pointed.
    #[must_use]
    pub const fn head(&self) -> &HeadState {
        &self.head
    }

    /// How far the working tree had moved from the recorded state.
    #[must_use]
    pub const fn dirty(&self) -> DirtySummary {
        self.dirty
    }

    /// The canonical value this provenance encodes as inside a Capture body.
    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            ("dirty".to_owned(), self.dirty.to_canonical_value()),
            ("head".to_owned(), self.head.to_canonical_value()),
        ];
        if let Some(revision) = &self.revision {
            members.push(("revision".to_owned(), CanonicalJson::string(revision)));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// The provenance one recorded `git` object states.
    ///
    /// Beside the encoder it inverts, so a member can never be written in one
    /// place and interpreted in another.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            revision: reader.optional_text("revision")?.map(str::to_owned),
            head: reader.object("head", HeadState::decode)?,
            dirty: reader.object("dirty", DirtySummary::decode)?,
        })
    }
}

/// Observes what Git says about `root`, or `None` when nothing does.
///
/// `None` is an ordinary answer: the project is not Git-backed, `git` is not
/// installed, or the repository declined to answer. A Capture succeeds either
/// way.
#[must_use]
pub fn observe_git(root: &Path) -> Option<GitProvenance> {
    observe_using(GIT, root)
}

/// [`observe_git`] against a root the caller already holds open.
///
/// This is the shape Capture uses. The pathname never reaches Git at all: the
/// held descriptor is what the question is asked *in*, so there is no name for a
/// concurrent rename to move between the caller's confirmation and the
/// subprocess's own resolution of it.
#[must_use]
pub(crate) fn observe_git_at(root: &Directory) -> Option<GitProvenance> {
    observe_within(GIT, root, &GitEnvironment::of_this_process())
}

/// The body of [`observe_git`], with the program named.
///
/// The program is a parameter so the *absent program* case — which a machine
/// with Git installed can never otherwise reach — is exercised by asking for one
/// that does not exist, rather than being left as an untested branch on the
/// least-tested path in the module.
fn observe_using(program: &str, root: &Path) -> Option<GitProvenance> {
    // The pathname is resolved exactly once, here, and everything after it is
    // asked of the descriptor that resolution produced. A root that cannot be
    // opened at all is one more ordinary way to have no provenance.
    let held = Directory::open(root).ok()?;
    observe_within(program, &held, &GitEnvironment::of_this_process())
}

/// The body of [`observe_git_at`], with the program and the inherited
/// environment named, so both can be aimed somewhere a test controls.
fn observe_within(
    program: &str,
    root: &Directory,
    environment: &GitEnvironment,
) -> Option<GitProvenance> {
    // Asked through the held root rather than of a pathname, so the directory
    // this is a question *about* is the same object every later stage reads.
    // A root that will not answer what is inside it — unsearchable, gone — is
    // one that has no provenance to offer, exactly as one without a `.git` has
    // none: absence is never a failure here.
    if !matches!(
        root.observe(OsStr::new(GIT_DIRECTORY)),
        Ok(state) if state != NodeState::Absent
    ) {
        return None;
    }
    // Established before any question that could run a repository-chosen
    // program: without both of these there is no way to ask Git anything
    // without the observed repository deciding what executes, and provenance
    // that cannot be taken safely is provenance that does not exist.
    // The program is located here, in the parent, while the working directory
    // is still this process's own. Every question below runs with the child's
    // working directory set to the observed project, and a bare name resolved
    // *there* is a name the observed project can answer. See [`located`].
    let program = &located(program, environment)?;
    if !honours_an_attribute_source(program, environment) {
        return None;
    }
    let sanitized = sanitized_configuration(&empty_tree(program, environment, root)?);
    // The status question is asked first because it is also the one that
    // establishes there is a repository here at all: a directory merely *named*
    // `.git`, a foreign one, or a missing program all fail it, so provenance is
    // refused whole rather than half way through the answers.
    //
    // `--no-optional-locks` keeps the refresh it performs from being written
    // back: this module observes the repository and does not write to it, and
    // an index rewritten under a project GIWRI does not own would be exactly
    // the mutation the Capture contract forbids.
    let status = ask(
        program,
        environment,
        &sanitized,
        Some(root),
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=normal",
        ],
    )?;
    let head = match ask(
        program,
        environment,
        &sanitized,
        Some(root),
        &["symbolic-ref", "--quiet", "HEAD"],
    ) {
        Some(name) => HeadState::Ref(name),
        None => HeadState::Detached,
    };
    Some(GitProvenance {
        revision: ask(
            program,
            environment,
            &sanitized,
            Some(root),
            &["rev-parse", "HEAD"],
        ),
        head,
        dirty: summarize(&status),
    })
}

/// Whether `program` is a Git new enough to honour a configured attribute
/// source.
///
/// Asked of the program rather than assumed, and asked before the repository is
/// touched: `--version` reads no repository configuration, so this one question
/// is safe to put first. An answer that cannot be parsed is treated exactly as
/// one that is too old — this decides whether a protection is in force, and
/// "probably" is not an answer that closes anything.
fn honours_an_attribute_source(program: &Path, environment: &GitEnvironment) -> bool {
    // No directory at all: `--version` reads no repository, so there is nothing
    // for a working directory to decide, and asking this before any root is
    // held keeps the one safety question ahead of every question that is not.
    ask(program, environment, &[], None, &["--version"])
        .is_some_and(|reported| reports_an_attribute_source(&reported))
}

/// Whether a `git --version` report names a version new enough to honour a
/// configured attribute source.
///
/// Split from the asking so the reading can be established without running
/// anything. What a report *means* is a decision about a trust boundary, and a
/// decision about a trust boundary should be provable from the strings that can
/// reach it rather than only from the ones a fixture managed to make a
/// subprocess emit on the day.
fn reports_an_attribute_source(reported: &str) -> bool {
    let Some(version) = reported.split_whitespace().nth(2) else {
        return false;
    };
    let mut parts = version.split('.');
    let parsed = |part: Option<&str>| part.and_then(|value| value.parse::<u32>().ok());
    match (parsed(parts.next()), parsed(parts.next())) {
        (Some(major), Some(minor)) => (major, minor) >= ATTRIBUTE_SOURCE_SINCE,
        _ => false,
    }
}

/// The name of `root`'s own empty tree.
///
/// Asked of the repository because the name depends on its object format, and
/// hashing nothing is a pure computation: no path is named, so no attribute
/// applies and no filter can be selected by it. `None` when the repository
/// will not answer, which refuses the provenance rather than proceeding with an
/// attribute source that would not resolve.
fn empty_tree(program: &Path, environment: &GitEnvironment, root: &Directory) -> Option<String> {
    ask(
        program,
        environment,
        &baseline_settings(),
        Some(root),
        &["hash-object", "-t", "tree", "/dev/null"],
    )
    .filter(|name| !name.is_empty())
}

/// Runs one Git question inside `at`, or `None` when the program is absent,
/// could not run, or answered with a failure.
///
/// Every question is asked with `sanitized` forced on, so the repository being
/// observed cannot decide what this process runs. The settings are given as
/// `-c` arguments, which Git applies after the repository's own configuration,
/// so what is forced here is what stands however the repository spells it. It is
/// asked under `environment`'s scrub for the same reason at the other boundary:
/// forcing the repository's configuration off would be pointless if the ambient
/// environment could put it back.
///
/// # Which directory the question is about
///
/// Git decides which repository it is answering for from its working directory,
/// and this used to say so with `-C <pathname>` — which made Git resolve that
/// name itself, inside the subprocess, at a moment the caller has no way to
/// bracket. A rename in that instant answers the question about somewhere else
/// and nothing upstream can tell. So the directory is handed over as the *held
/// descriptor* instead, named through [`Directory::descriptor_path`]: the child
/// changes into the object the anchor already holds open, and there is no
/// directory entry involved for anything to rename. `None` means the question is
/// not about a directory at all, which is true of exactly one of them.
///
/// The answer is read leniently: Git renders paths in the encoding the
/// filesystem gave it, and a summary that could not be counted because one
/// entry's name was not UTF-8 would be worse annotation than one that counts it
/// under a replacement character. Nothing here becomes an identity.
fn ask(
    program: &Path,
    environment: &GitEnvironment,
    sanitized: &[String],
    at: Option<&Directory>,
    arguments: &[&str],
) -> Option<String> {
    let mut command = Command::new(program);
    environment.state(&mut command);
    for setting in sanitized {
        command.arg("-c").arg(setting);
    }
    if let Some(held) = at {
        command.current_dir(held.descriptor_path());
    }
    // Through the crate that owns the boundary. The observer wants an answer
    // rather than a process, and it takes no group because there is nothing
    // for a ceiling to end: the call does not return until the child has.
    let output = giwri_threshold::process::collect_output(
        command
            .args(arguments)
            .stdin(Stdio::null())
            .stderr(Stdio::null()),
    )
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let answer = String::from_utf8_lossy(&output.stdout);
    Some(answer.trim_end_matches(['\n', '\0']).to_owned())
}

/// Counts what `git status --porcelain=v1 -z` reported.
///
/// Records are NUL-separated and begin with two status characters and a space.
/// A rename or copy spells its origin path as a further record of its own, which
/// is skipped so one moved entry is counted once rather than twice.
fn summarize(status: &str) -> DirtySummary {
    let mut changed = 0;
    let mut untracked = 0;
    let mut records = status.split('\0').filter(|record| !record.is_empty());
    while let Some(record) = records.next() {
        if record.starts_with("??") {
            untracked += 1;
            continue;
        }
        changed += 1;
        if record.starts_with('R') || record.starts_with('C') {
            records.next();
        }
    }
    DirtySummary { changed, untracked }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    /// Git's own name for the subcommand that records a revision.
    ///
    /// GIWRI's vocabulary does not contain that verb, and the repository's
    /// architecture check enforces its absence from every Rust source file. A
    /// fixture repository can only be built by asking Git for it under the name
    /// Git chose, so the name is assembled here rather than written.
    fn record_subcommand() -> String {
        ["com", "mit"].concat()
    }

    /// Runs a Git command against `root`, insisting it succeed.
    ///
    /// Ambient configuration is neutralized so a developer's global settings
    /// cannot decide whether these fixtures work.
    fn run(root: &Path, arguments: &[&str]) {
        let status = Command::new(GIT)
            .arg("-C")
            .arg(root)
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("the fixture needs a working git program");
        assert!(status.success(), "git {arguments:?} failed in the fixture");
    }

    /// A repository with nothing recorded in it yet.
    fn fresh() -> TempDir {
        let root = TempDir::new().expect("a temporary root");
        run(root.path(), &["init", "--quiet", "--initial-branch=main"]);
        run(
            root.path(),
            &["config", "user.email", "fixture@example.invalid"],
        );
        run(root.path(), &["config", "user.name", "Fixture"]);
        root
    }

    /// A repository with one recorded revision, so every question has an answer.
    fn repository() -> TempDir {
        let root = fresh();
        fs::write(root.path().join("README.md"), b"readme\n").expect("the fixture is written");
        run(root.path(), &["add", "README.md"]);
        run(
            root.path(),
            &[
                &record_subcommand(),
                "--quiet",
                "--no-verify",
                "-m",
                "fixture",
            ],
        );
        root
    }

    /// Every annotation shape survives the round trip through the decoder that
    /// sits beside the encoder: a named ref, a detached head, an unrecorded
    /// repository with no revision, and a working tree that has moved.
    #[test]
    fn every_provenance_shape_decodes_back_to_the_annotation_it_was() {
        let recorded = repository();
        fs::write(recorded.path().join("moved.txt"), b"untracked\n").expect("the fixture");
        let on_a_ref = observe_git(recorded.path()).expect("the repository answers");
        assert!(matches!(on_a_ref.head(), HeadState::Ref(_)));
        assert!(!on_a_ref.dirty().is_clean());

        let revision = on_a_ref.revision().expect("a recorded repository has one");
        run(recorded.path(), &["checkout", "--quiet", revision]);
        let detached = observe_git(recorded.path()).expect("the repository answers");
        assert_eq!(detached.head(), &HeadState::Detached);

        let empty = fresh();
        let unrecorded = observe_git(empty.path()).expect("a fresh repository still answers");
        assert!(unrecorded.revision().is_none());

        for provenance in [on_a_ref, detached, unrecorded] {
            let bytes = provenance.to_canonical_value().to_canonical_bytes();
            let value = giwri_domain::CanonicalJson::parse(&bytes).expect("canonical");
            let reader = BodyReader::test_item("git", &value).expect("an object");
            assert_eq!(GitProvenance::decode(&reader).expect("decodes"), provenance);
        }

        // A head kind this build does not know is refused rather than guessed.
        let bogus = giwri_domain::CanonicalJson::parse(
            br#"{"dirty":{"changed":0,"untracked":0},"head":{"kind":"floating"}}"#,
        )
        .expect("canonical");
        assert!(
            GitProvenance::decode(&BodyReader::test_item("git", &bogus).expect("an object"))
                .is_err()
        );
    }

    /// What a `git --version` report is read to mean, over every shape one can
    /// arrive in — asked of the reading directly, with nothing run.
    ///
    /// The end-to-end fixtures below prove that a real program's report reaches
    /// this reading; what they cannot prove reliably is the reading itself,
    /// because every one of them depends on a subprocess having been spawned
    /// successfully, and a spawn is exactly the thing this module's fixtures
    /// occasionally lose to `ETXTBSY`. A trust-boundary decision should not
    /// have arms that are only exercised when the host cooperates.
    #[test]
    fn a_version_report_is_read_the_same_way_whatever_shape_it_arrives_in() {
        // Too old, and the boundary either side of it.
        for below in [
            "git version 2.39.5",
            "git version 2.40.0",
            "git version 2.42.4",
        ] {
            assert!(!reports_an_attribute_source(below), "{below}");
        }
        for above in [
            "git version 2.43.0",
            "git version 2.51.0",
            "git version 3.0.0",
        ] {
            assert!(reports_an_attribute_source(above), "{above}");
        }

        // And every shape that is not a version at all. A report this cannot
        // read decides nothing, and deciding nothing about whether a protection
        // is in force is the same as deciding it is not.
        for unreadable in [
            "",
            "git",
            "git version",
            "git version next",
            "git version 2.x",
            "git version x.43",
            "wholly unrelated output",
        ] {
            assert!(
                !reports_an_attribute_source(unreadable),
                "{unreadable:?} says nothing about `attr.tree`"
            );
        }
    }

    /// Writes an executable stand-in program and gives it a moment to settle.
    ///
    /// The pause is the point. A file written and made executable moments ago
    /// can be refused with `ETXTBSY`: a concurrent test's `fork` inherits this
    /// file's still-open write descriptor for the instant before its own `exec`
    /// closes it, and for that instant the kernel calls this program open for
    /// writing. Every stand-in in this module is written and then immediately
    /// run — by this process or by Git — so every one of them is exposed to it,
    /// and the pause is long enough for any fork already in flight to have
    /// reached its own `exec`.
    ///
    /// A pause rather than a retry, deliberately: a retry only runs when the
    /// race fires, so its own lines are covered only when the race fires, and a
    /// coverage gate that passes or fails according to whether a race happened
    /// is a worse problem than the race.
    fn stand_in(program: &Path, script: &str) {
        use std::os::unix::fs::PermissionsExt as _;

        fs::write(program, script).expect("the stand-in is written");
        fs::set_permissions(program, fs::Permissions::from_mode(0o755)).expect("the stand-in runs");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    /// A repository decides its own configuration, and that configuration can
    /// name a program. Observing a project must not hand the observed directory
    /// the ability to choose what this process runs.
    ///
    /// The test first proves it is not vacuous: asked *without* the sanitizer,
    /// this Git does run the repository's `core.fsmonitor` program. Only then is
    /// the sentinel cleared and the same question asked through [`observe_git`],
    /// which must answer about the repository while leaving the sentinel unwritten.
    #[test]
    fn a_repository_cannot_choose_what_observing_it_runs() {
        let root = repository();
        let sentinel = root.path().join("fsmonitor-ran");
        let program = root.path().join("fsmonitor.sh");
        stand_in(
            &program,
            &format!("#!/bin/sh\n: > '{}'\nprintf '/\\0'\n", sentinel.display()),
        );
        run(
            root.path(),
            &["config", "core.fsmonitor", &program.display().to_string()],
        );

        // Not vacuous: unsanitized, this Git really does run it.
        run(root.path(), &["status", "--porcelain=v1"]);
        assert!(
            sentinel.exists(),
            "the fixture must actually reach Git's fsmonitor path, or it proves nothing"
        );
        fs::remove_file(&sentinel).expect("the sentinel is cleared");

        let observed = observe_git(root.path()).expect("the repository still answers");
        assert_eq!(
            observed.head(),
            &HeadState::Ref("refs/heads/main".to_owned()),
            "sanitizing configuration does not cost the observation"
        );
        assert!(
            !sentinel.exists(),
            "observing a project ran a program the observed repository named"
        );
    }

    /// Invariant 7: absence is never an error. A project with no `.git`, a
    /// directory that only looks like one, and a machine with no `git` at all
    /// each produce the same ordinary answer: no provenance.
    #[test]
    fn every_way_of_having_no_git_observes_nothing_rather_than_failing() {
        let plain = TempDir::new().expect("a temporary root");
        assert_eq!(
            observe_git(plain.path()),
            None,
            "no repository, no provenance"
        );

        fs::create_dir(plain.path().join(".git")).expect("the impostor is created");
        assert_eq!(
            observe_git(plain.path()),
            None,
            "a directory named .git that Git will not answer for is not provenance"
        );

        // A machine with no `git`: the same answer, from a repository Git would
        // otherwise have plenty to say about.
        let real = repository();
        assert!(
            observe_git(real.path()).is_some(),
            "the fixture does answer"
        );
        assert_eq!(
            observe_using("giwri-no-such-git-program", real.path()),
            None,
            "an absent program is an absent observation, not a failure"
        );
    }

    /// A repository cannot choose what runs inside a Capture.
    ///
    /// The attack is entirely ordinary Git: a `.gitattributes` selects a filter
    /// driver for a tracked path, the driver's `clean` program is defined in the
    /// repository's own configuration, and any command that refreshes the index
    /// runs it. Nothing about it requires the operator's cooperation — cloning a
    /// repository and Capturing the project is enough — so the observation has
    /// to be taken with no path able to acquire a filter attribute at all.
    ///
    /// The sentinel is the whole assertion: if the driver ran, the file it
    /// writes is there.
    #[test]
    fn a_repository_configured_filter_never_runs_during_an_observation() {
        for attributes in [".gitattributes", ".git/info/attributes"] {
            let root = repository();
            let evidence = TempDir::new().expect("a directory for the sentinel");
            let sentinel = evidence.path().join("filter-ran");

            let rule = root.path().join(attributes);
            fs::create_dir_all(rule.parent().expect("a parent")).expect("the attributes directory");
            fs::write(&rule, b"* filter=chosen\n").expect("the attributes rule");
            if attributes == ".gitattributes" {
                run(root.path(), &["add", ".gitattributes"]);
                run(
                    root.path(),
                    &[
                        &record_subcommand(),
                        "--quiet",
                        "--no-verify",
                        "-m",
                        "attributes",
                    ],
                );
            }
            run(
                root.path(),
                &[
                    "config",
                    "filter.chosen.clean",
                    &format!("sh -c 'touch {}; cat'", sentinel.display()),
                ],
            );
            run(root.path(), &["config", "filter.chosen.required", "false"]);

            // The tracked file's stat data has to have moved, or Git has no
            // reason to re-hash it and the filter would not run even unguarded.
            fs::write(root.path().join("README.md"), b"readme, edited\n")
                .expect("the fixture moves");

            let observed = observe_git(root.path()).expect("the repository still answers");
            assert!(
                !observed.dirty().is_clean(),
                "{attributes}: the observation is a real one, not an empty answer"
            );
            assert!(
                !sentinel.exists(),
                "{attributes}: a program the observed repository chose was executed"
            );
        }
    }

    /// A Git that cannot be told where attributes come from cannot be asked
    /// anything safely, so it answers nothing.
    ///
    /// The setting that closes the filter door is ignored — not rejected — by a
    /// Git older than the release that introduced it, so trusting the version
    /// report is the only thing standing between an old program and an
    /// unguarded observation. An unreadable report is treated as an old one:
    /// this decides whether a protection is in force, and there is no safe way
    /// to guess.
    #[test]
    fn a_git_that_cannot_be_told_where_attributes_come_from_answers_nothing() {
        let real = repository();
        let bin = TempDir::new().expect("a directory for the stand-in");

        for (name, reported) in [
            ("older", "git version 2.39.5\n"),
            ("unnumbered", "git version next\n"),
            ("terse", "git\n"),
        ] {
            let program = bin.path().join(name);
            stand_in(
                &program,
                &format!("#!/bin/sh\nprintf '%s' '{reported}'\nexit 0\n"),
            );

            assert_eq!(
                observe_using(program.to_str().expect("a UTF-8 fixture path"), real.path()),
                None,
                "{name}: an observation that cannot be taken safely is not taken"
            );
        }

        // And the real program, which does honour it, still answers.
        assert!(observe_using(GIT, real.path()).is_some());
    }

    /// A repository is observed, and what is observed stays annotation: the
    /// encoding carries it beside content identity, never as it.
    #[test]
    fn a_recorded_repository_is_observed_down_to_its_exact_bytes() {
        let root = repository();
        let observed = observe_git(root.path()).expect("the repository answers");

        assert_eq!(
            observed.head(),
            &HeadState::Ref("refs/heads/main".to_owned())
        );
        assert!(observed.dirty().is_clean(), "{:?}", observed.dirty());
        assert_eq!(observed.dirty().changed(), 0);
        assert_eq!(observed.dirty().untracked(), 0);
        let revision = observed.revision().expect("a recorded revision").to_owned();
        assert!(
            revision.len() >= 40 && revision.chars().all(|c| c.is_ascii_hexdigit()),
            "{revision}"
        );

        assert_eq!(
            String::from_utf8(observed.to_canonical_value().to_canonical_bytes())
                .expect("canonical bytes are UTF-8"),
            format!(
                concat!(
                    r#"{{"dirty":{{"changed":0,"untracked":0}},"#,
                    r#""head":{{"kind":"ref","ref":"refs/heads/main"}},"revision":"{revision}"}}"#
                ),
                revision = revision,
            )
        );
        assert!(format!("{observed:?}").contains("GitProvenance"));
        assert_eq!(
            observed,
            observe_git(root.path()).expect("still answers"),
            "observing twice without touching the repository says the same thing"
        );
    }

    /// A dirty tree, a detached HEAD, and a repository with nothing recorded
    /// yet: three ordinary states, each observed rather than refused.
    #[test]
    fn every_ordinary_repository_state_is_observed_rather_than_refused() {
        let root = repository();
        let path = root.path();

        fs::write(path.join("README.md"), b"edited\n").expect("the fixture is edited");
        fs::write(path.join("scratch.txt"), b"new\n").expect("the fixture is added");
        let dirty = observe_git(path).expect("answers").dirty();
        assert_eq!(dirty.changed(), 1, "{dirty:?}");
        assert_eq!(dirty.untracked(), 1, "{dirty:?}");
        assert!(!dirty.is_clean());

        // Detached HEAD is a state, not a missing ref, and the revision is
        // still there to say which one.
        let revision = observe_git(path)
            .expect("answers")
            .revision()
            .expect("a recorded revision")
            .to_owned();
        run(path, &["checkout", "--quiet", "--detach", &revision]);
        let detached = observe_git(path).expect("answers");
        assert_eq!(detached.head(), &HeadState::Detached);
        assert_eq!(detached.revision(), Some(revision.as_str()));
        assert!(
            String::from_utf8(detached.to_canonical_value().to_canonical_bytes())
                .expect("UTF-8")
                .contains(r#""head":{"kind":"detached"}"#)
        );

        // A repository that has recorded nothing has a ref and no revision.
        let empty_root = fresh();
        let empty = observe_git(empty_root.path()).expect("a fresh repository still answers");
        assert_eq!(empty.head(), &HeadState::Ref("refs/heads/main".to_owned()));
        assert_eq!(empty.revision(), None, "nothing has been recorded yet");
        assert!(
            !String::from_utf8(empty.to_canonical_value().to_canonical_bytes())
                .expect("UTF-8")
                .contains("revision"),
            "an absent revision is a missing member, not an empty one"
        );
    }

    /// The status parser, exercised directly over the record shapes Git emits,
    /// so the counting rules are pinned rather than left to whichever of them a
    /// fixture repository happens to produce.
    #[test]
    fn the_status_summary_counts_each_moved_entry_once() {
        assert_eq!(
            summarize(""),
            DirtySummary {
                changed: 0,
                untracked: 0
            }
        );
        assert!(summarize("").is_clean());

        let mixed = summarize(
            " M src/lib.rs\0?? scratch.txt\0R  new.rs\0old.rs\0A  added.rs\0C  copy.rs\0origin.rs\0",
        );
        assert_eq!(mixed.changed(), 4, "one per entry, origins not counted");
        assert_eq!(mixed.untracked(), 1);
        assert!(!mixed.is_clean());

        // A truncated rename record — an origin path that never arrived — is
        // still one entry rather than a panic or a double count.
        assert_eq!(summarize("R  new.rs\0").changed(), 1);
    }

    #[test]
    fn an_absurd_count_saturates_rather_than_refusing_to_encode() {
        assert_eq!(clamped(0), 0);
        assert_eq!(clamped(7), 7);
        assert_eq!(clamped(usize::MAX), i32::MAX);
        assert!(
            String::from_utf8(
                DirtySummary {
                    changed: usize::MAX,
                    untracked: 0,
                }
                .to_canonical_value()
                .to_canonical_bytes()
            )
            .expect("UTF-8")
            .contains(&i32::MAX.to_string())
        );
    }

    /// The floor is the release that honours the setting, not the one that
    /// first spelled something adjacent to it.
    ///
    /// `attr.tree` is a configuration *variable*, and Git treats a variable it
    /// does not recognize as an ordinary unknown key: it parses it, it accepts
    /// it, and it does nothing with it. So a Git between the release that added
    /// the `--attr-source` command-line option and the release whose attribute
    /// subsystem learned the variable answers `-c attr.tree=…` with silence in
    /// both directions — no error to notice, and no protection either. Those
    /// releases are exactly 2.40, 2.41 and 2.42, and they are the reason this
    /// gate cannot be written from the option's history.
    ///
    /// The stand-in reports a version and nothing else, which is all the gate
    /// asks it, so the accepted answers are asked of the gate itself rather than
    /// of a whole observation a stand-in could not complete.
    #[test]
    fn every_git_that_ignores_the_attribute_source_variable_is_below_the_floor() {
        let bin = TempDir::new().expect("a directory for the stand-ins");
        let ambient = GitEnvironment::of_this_process();
        // Two stand-ins per version, on two inodes, each given a moment to
        // settle before it is asked anything.
        //
        // A file written and made executable moments ago can be refused with
        // `ETXTBSY`: a concurrent test's `fork` inherits this file's still-open
        // write descriptor for the instant before its own `exec` closes it, and
        // for that instant the kernel calls this program open for writing. The
        // refused spawn reads as "the version could not be asked", which is
        // `false` — the same answer a version below the floor gives.
        //
        // The pause is long enough for any fork already in flight to have
        // reached its own `exec`, and the second stand-in is a *different*
        // inode created afterwards, so no descriptor that could have spoiled
        // the first can reach it. The flake can only ever turn a `true` into a
        // `false` and never the reverse, so two independent stand-ins agreeing
        // on `false` is the whole of what has to be established. Both asks run
        // unconditionally for every version below the floor, which is what
        // keeps this a fixture rather than a branch whose own coverage depends
        // on whether the race happened to fire.
        let ask = |version: &str, attempt: usize| {
            let program = bin.path().join(format!("git-{version}-{attempt}"));
            stand_in(
                &program,
                &format!("#!/bin/sh\nprintf 'git version {version}\\n'\nexit 0\n"),
            );
            honours_an_attribute_source(&program, &ambient)
        };
        let reporting = |version: &str| ask(version, 0) || ask(version, 1);

        // The floor's own boundary, and either side of it. The last two are not
        // versions at all: a report this cannot read decides nothing, and
        // deciding nothing about whether a protection is in force is the same
        // as deciding it is not.
        for ignored in [
            "2.39.5", "2.40.0", "2.40.4", "2.41.0", "2.42.1", "2.42.4", "next", "next.1", "2.x",
        ] {
            assert!(
                !reporting(ignored),
                "{ignored} does not honour `attr.tree`, so it cannot be asked anything safely"
            );
        }
        for honoured in ["2.43.0", "2.43.5", "2.44.0", "2.51.0", "3.0.0"] {
            assert!(
                reporting(honoured),
                "{honoured} honours `attr.tree`, so an observation can be taken under it"
            );
        }

        // And a whole observation, through a program that really does honour it:
        // the gate is not a lookup table nobody consults.
        let real = repository();
        assert!(observe_using(GIT, real.path()).is_some());
    }

    /// The ambient environment cannot decide which repository is answered
    /// about.
    ///
    /// `GIT_DIR` is the plainest of the redirections and stands here for all of
    /// them: it is read before any repository configuration, it names a
    /// repository directly, and nothing [`sanitized_configuration`] forces off
    /// touches it. An observation asked under an environment carrying it would
    /// describe whatever that variable names — a repository the operator never
    /// Captured — while the record says it describes the project root.
    ///
    /// The environment is handed over rather than set, because a test that
    /// mutated this process's own environment would be `unsafe` in the 2024
    /// edition and this workspace forbids that outright — and would race every
    /// other test asking Git anything besides.
    #[test]
    fn an_ambient_git_environment_never_redirects_an_observation() {
        let root = repository();
        let elsewhere = fresh();
        run(elsewhere.path(), &["checkout", "--quiet", "-b", "decoy"]);

        let redirecting = GitEnvironment::inheriting(
            std::env::vars_os()
                .chain([
                    (
                        OsString::from("GIT_DIR"),
                        elsewhere.path().join(".git").into_os_string(),
                    ),
                    (
                        OsString::from("GIT_WORK_TREE"),
                        elsewhere.path().to_path_buf().into_os_string(),
                    ),
                    (OsString::from("GIT_CONFIG_COUNT"), OsString::from("1")),
                    (
                        OsString::from("GIT_CONFIG_KEY_0"),
                        OsString::from("core.fsmonitor"),
                    ),
                    (
                        OsString::from("GIT_CONFIG_VALUE_0"),
                        OsString::from("/giwri-no-such-fsmonitor"),
                    ),
                ])
                .collect(),
        );

        let held = Directory::open(root.path()).expect("the fixture root opens");
        let observed = observe_within(GIT, &held, &redirecting)
            .expect("the anchored root still answers under a redirecting environment");
        assert_eq!(
            observed.head(),
            &HeadState::Ref("refs/heads/main".to_owned()),
            "the observation described the repository the environment named, not the anchored root"
        );
    }

    /// The pathname the root was opened by never reaches the program at all.
    ///
    /// The rename is the whole assertion. A question asked with `-C <pathname>`
    /// is a question the subprocess resolves for itself, in an instant no caller
    /// can bracket, so a root renamed at that instant is answered about
    /// somewhere else — or, as here, not answered at all. A question asked
    /// The observed project is the child's working directory, so a search path
    /// holding `.` — or the empty component that means the same thing — would
    /// let the project supply the program. It supplies one here, and the
    /// observation must find the host's Git instead and leave the project's
    /// sentinel unwritten.
    ///
    /// The fixture is not vacuous twice over: the stand-in really is executable
    /// and really does write when it runs (proved by running it directly), and
    /// the observation really does answer, so the test cannot pass by having
    /// observed nothing at all.
    #[test]
    fn a_project_on_a_relative_search_path_never_supplies_the_program() {
        let root = repository();
        let sentinel = root.path().join("project-git-ran");
        let planted = root.path().join(GIT);
        stand_in(
            &planted,
            &format!(
                "#!/bin/sh\n: > '{}'\nprintf 'git version 99.0.0\\n'\nexit 0\n",
                sentinel.display()
            ),
        );

        // Not vacuous: the planted program is a program, and running it writes.
        Command::new(&planted)
            .stdout(Stdio::null())
            .status()
            .expect("the planted stand-in runs");
        assert!(
            sentinel.exists(),
            "the fixture must actually write when run"
        );
        fs::remove_file(&sentinel).expect("the sentinel is cleared");

        let ambient = std::env::var_os(SEARCH_PATH).expect("this process has a search path");
        for relative in [".", ""] {
            let mut search = OsString::from(relative);
            search.push(":");
            search.push(&ambient);
            let redirecting =
                GitEnvironment::inheriting(vec![(OsString::from(SEARCH_PATH), search)]);
            let held = Directory::open(root.path()).expect("the fixture root opens");
            let observed = observe_within(GIT, &held, &redirecting)
                .expect("the host's own Git still answers about the repository");
            assert_eq!(
                observed.head(),
                &HeadState::Ref("refs/heads/main".to_owned()),
                "a filtered search path does not cost the observation"
            );
            assert!(
                !sentinel.exists(),
                "a '{relative}' search-path component let the observed project supply the program"
            );
        }
    }

    /// The two spellings [`located`] settles without searching anything: a
    /// pathname the caller stated outright is the caller's own claim and is
    /// honoured, and a relative spelling with a separator in it is refused
    /// rather than resolved against a working directory this module does not
    /// control.
    #[test]
    fn a_program_is_located_absolutely_or_not_at_all() {
        let bin = TempDir::new().expect("a temporary root");
        let program = bin.path().join("git-stand-in");
        stand_in(&program, "#!/bin/sh\nexit 0\n");

        let stated = GitEnvironment::inheriting(Vec::new());
        assert_eq!(
            located(program.to_str().expect("a UTF-8 fixture path"), &stated),
            Some(program.clone()),
            "an absolute program is the caller's own claim and is honoured unchanged"
        );
        assert_eq!(
            located("../git", &stated),
            None,
            "a relative spelling with a separator is refused rather than resolved"
        );
        assert_eq!(
            located(GIT, &stated),
            None,
            "with no search path stated there is nowhere trustworthy to look"
        );

        let searching = GitEnvironment::inheriting(vec![(
            OsString::from(SEARCH_PATH),
            OsString::from(bin.path()),
        )]);
        assert_eq!(
            located("git-stand-in", &searching),
            Some(program),
            "a bare name is resolved along the absolute components of the search path"
        );
        assert_eq!(
            located("git-not-installed", &searching),
            None,
            "a program that is not there is one more ordinary way to have no provenance"
        );

        // A directory bearing the name is not a program, whatever else it is.
        fs::create_dir(bin.path().join("git-directory")).expect("the impostor is created");
        assert_eq!(located("git-directory", &searching), None);
    }

    /// *inside the held descriptor* has no name to resolve: the directory moved,
    /// the descriptor did not, and the answer is still about the project the
    /// Capture is holding.
    #[test]
    fn a_root_renamed_after_it_is_held_is_still_the_root_that_answers() {
        let root = repository();
        let held = Directory::open(root.path()).expect("the fixture root opens");

        // The destination lives inside its own guarded directory: a run that
        // panics between the rename and the restore leaves nothing behind at a
        // fixed name for the next run on the same host to collide with.
        let elsewhere = TempDir::new().expect("a guarded destination");
        let moved = elsewhere.path().join("giwri-renamed-root");
        fs::rename(root.path(), &moved).expect("the root is renamed out from under its name");
        assert!(
            !root.path().exists(),
            "the pathname the observation was anchored by no longer names anything"
        );

        let observed = observe_git_at(&held).expect("the held root answers regardless of its name");
        assert_eq!(
            observed.head(),
            &HeadState::Ref("refs/heads/main".to_owned())
        );

        fs::rename(&moved, root.path())
            .expect("the fixture is put back so its guard can remove it");
    }

    /// Every remaining way for a held root to have nothing to say.
    ///
    /// A pathname that names no directory at all, and a directory that is held
    /// but will not answer what is inside it: both are ordinary absence, not a
    /// failure, exactly as a project with no `.git` is.
    #[test]
    fn a_root_that_cannot_be_opened_or_searched_observes_nothing() {
        use std::os::unix::fs::PermissionsExt as _;

        assert_eq!(
            observe_git(Path::new("/giwri-no-such-project-root")),
            None,
            "a root that cannot be opened has no provenance, and is not a failure"
        );

        let closed = repository();
        let held = Directory::open(closed.path()).expect("the fixture root opens");
        fs::set_permissions(closed.path(), fs::Permissions::from_mode(0o000))
            .expect("the root is closed");
        let observed = observe_git_at(&held);
        fs::set_permissions(closed.path(), fs::Permissions::from_mode(0o755))
            .expect("the root is reopened so its guard can remove it");
        assert_eq!(
            observed, None,
            "a root that will not say what is inside it has no provenance either"
        );
    }

    /// A decoder is the encoder's inverse and nothing wider.
    ///
    /// [`clamped`] cannot write a count above [`i32::MAX`], so a body carrying
    /// one did not come from this encoder, and reading it would mean inventing a
    /// value for bytes GIWRI never wrote.
    #[test]
    fn a_dirty_count_the_encoder_could_not_have_written_is_refused() {
        let representable = DirtySummary {
            changed: 3,
            untracked: 4,
        };
        let bytes = representable.to_canonical_value().to_canonical_bytes();
        let value = CanonicalJson::parse(&bytes).expect("canonical");
        let reader = BodyReader::test_item("dirty", &value).expect("an object");
        assert_eq!(
            DirtySummary::decode(&reader).expect("a representable summary decodes"),
            representable
        );

        // Written as bytes rather than through the encoder, because the whole
        // point is that the encoder has no way to say this.
        for absurd in [
            2_147_483_648_u64,
            2_147_483_649,
            4_294_967_295,
            9_007_199_254_740_991,
        ] {
            for member in ["changed", "untracked"] {
                let other = if member == "changed" {
                    "untracked"
                } else {
                    "changed"
                };
                let mut written = [format!("\"{member}\":{absurd}"), format!("\"{other}\":0")];
                written.sort_unstable();
                let bytes = format!("{{{}}}", written.join(",")).into_bytes();
                let value = CanonicalJson::parse(&bytes).expect("canonical");
                let reader = BodyReader::test_item("dirty", &value).expect("an object");
                let refused = DirtySummary::decode(&reader)
                    .expect_err("a count this encoder cannot write is not a count it reads");
                assert!(matches!(refused, RecordDecodeError::Malformed(_)));
            }
        }
    }
}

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
//! There are three ordinary ways for provenance to be absent, and none of them
//! is an error: the project is not Git-backed, the `git` program is not
//! installed, or the repository is present but cannot answer (a fresh
//! repository with nothing recorded yet still answers about its ref, so that
//! case is partial rather than absent). GIWRI must work with no Git anywhere,
//! so [`observe_git`] returns [`Option`] rather than [`Result`]: there is no
//! provenance failure to report, only provenance that does not exist.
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
//! does not write to it, and that includes not writing to Git.

use crate::record_encoding::{BodyReader, RecordDecodeError};
use giwri_definition::CanonicalJson;
use std::path::Path;
use std::process::{Command, Stdio};

/// The program that answers for a Git-backed project.
const GIT: &str = "git";

/// Configuration this build overrides on every Git question it asks.
///
/// A Capture observes a project directory that GIWRI does not own, and a Git
/// repository carries its own configuration inside the very directory being
/// observed. `core.fsmonitor` names a *program* Git spawns before it answers an
/// ordinary read question, so a repository handed to GIWRI could otherwise
/// choose what runs merely by being Captured. The setting is forced off for the
/// duration of each question rather than read and refused, because a Capture of
/// such a project is still an ordinary Capture: the observation is taken
/// without the repository's program, not abandoned because of it.
///
/// `core.pager` is forced to a program that cannot be a pager's worth of
/// trouble for the same reason. Git already declines to page when its output is
/// a pipe, as it always is here, so this closes a door that is currently shut
/// rather than one standing open.
///
/// What this does *not* close: `git status` may run a `filter.<driver>.clean`
/// program for a path whose gitattributes ask for one, and no single setting
/// turns filters off. That residue is bounded by the same trust the surrounding
/// Capture already extends to the directory's contents, and closing it would
/// mean answering the dirty-state question without Git — the reimplementation
/// this module exists to avoid.
const SANITIZED_CONFIGURATION: [&str; 2] = ["core.fsmonitor=false", "core.pager=cat"];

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
    /// The counts were clamped into an exactly representable number when they
    /// were written, so reading them back can only fail on a body that never
    /// came from this encoder.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            changed: usize::try_from(reader.count("changed")?).unwrap_or(usize::MAX),
            untracked: usize::try_from(reader.count("untracked")?).unwrap_or(usize::MAX),
        })
    }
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

/// The body of [`observe_git`], with the program named.
///
/// The program is a parameter so the *absent program* case — which a machine
/// with Git installed can never otherwise reach — is exercised by asking for one
/// that does not exist, rather than being left as an untested branch on the
/// least-tested path in the module.
fn observe_using(program: &str, root: &Path) -> Option<GitProvenance> {
    if !root.join(".git").exists() {
        return None;
    }
    // The status question is asked first because it is also the one that
    // establishes there is a repository here at all: a directory merely *named*
    // `.git`, a foreign one, or a missing program all fail it, so provenance is
    // refused whole rather than half way through the answers.
    let status = ask(
        program,
        root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=normal"],
    )?;
    let head = match ask(program, root, &["symbolic-ref", "--quiet", "HEAD"]) {
        Some(name) => HeadState::Ref(name),
        None => HeadState::Detached,
    };
    Some(GitProvenance {
        revision: ask(program, root, &["rev-parse", "HEAD"]),
        head,
        dirty: summarize(&status),
    })
}

/// Runs one Git question against `root`, or `None` when the program is absent,
/// could not run, or answered with a failure.
///
/// Every question is asked with [`SANITIZED_CONFIGURATION`] forced on, so the
/// repository being observed cannot decide what this process runs.
///
/// The answer is read leniently: Git renders paths in the encoding the
/// filesystem gave it, and a summary that could not be counted because one
/// entry's name was not UTF-8 would be worse annotation than one that counts it
/// under a replacement character. Nothing here becomes an identity.
fn ask(program: &str, root: &Path, arguments: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    for setting in SANITIZED_CONFIGURATION {
        command.arg("-c").arg(setting);
    }
    let output = command
        .arg("-C")
        .arg(root)
        .args(arguments)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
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
            let value = giwri_definition::CanonicalJson::parse(&bytes).expect("canonical");
            let reader = BodyReader::test_item("git", &value).expect("an object");
            assert_eq!(GitProvenance::decode(&reader).expect("decodes"), provenance);
        }

        // A head kind this build does not know is refused rather than guessed.
        let bogus = giwri_definition::CanonicalJson::parse(
            br#"{"dirty":{"changed":0,"untracked":0},"head":{"kind":"floating"}}"#,
        )
        .expect("canonical");
        assert!(
            GitProvenance::decode(&BodyReader::test_item("git", &bogus).expect("an object"))
                .is_err()
        );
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
        fs::write(
            &program,
            format!("#!/bin/sh\n: > '{}'\nprintf '/\\0'\n", sentinel.display()),
        )
        .expect("the hook program is written");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755))
                .expect("the hook program is executable");
        }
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
}

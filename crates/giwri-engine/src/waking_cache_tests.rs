//! A Waking's cache bindings across its terminal paths: which outcomes
//! publish the Waking's writes as a new generation, which discard them, what
//! a host without an overlay and the unsandboxed path give the payload, and
//! that an exactly reused Summon — which never runs — publishes nothing.
//!
//! The sandboxed cases run against a stand-in helper: a shell script that
//! reads the request the engine wrote, plants a file in each cache's upper
//! layer exactly where the real helper's overlay would have put the payload's
//! write, and answers with the report a test chose. What the real helper and
//! kernel do is measured in `giwri-sandbox`'s kernel conformance and, for a
//! cache that cannot be claimed, in `tests/cache_fallback_sandboxed.rs`.

use crate::cache_mount::{CACHE_DIRECTORY, CURRENT, CacheOutcome, CacheStore};
use crate::materialization_cache::CopyMechanism;
use crate::runtime_fixture::any_effective_runtime;
use crate::view_assembly::{BoundScope, CacheBinding, ViewSpec};
use crate::{ActivationPlan, Attempt, Executor, MaterializationCache};
use giwri_domain::{
    ActivationId, ClockQuality, Disposition, ExecutionContinuationId, ExecutorInstanceId, RecordId,
    RecordKind, WakingId,
};
use giwri_grammar::{BindingKind, CacheName, ConsumerRitualDocument, Name, ViewPath};
use giwri_ritual::ValidatedConsumerRitual;
use giwri_sandbox::{LinuxNamespaceSandbox, Sandbox, Unsandboxed};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn cache_name() -> CacheName {
    CacheName::new("c").unwrap()
}

struct Engine {
    _root: tempfile::TempDir,
    project: PathBuf,
    store: Store,
    cache: MaterializationCache,
}

impl Engine {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("project");
        fs::create_dir_all(&project).unwrap();
        let cache = MaterializationCache::with_mechanism(&project, CopyMechanism::Copying);
        Self {
            _root: root,
            project,
            store: ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
            cache,
        }
    }

    fn caches(&self) -> CacheStore {
        CacheStore::beneath(self.cache.engine_root())
    }

    /// What `current` of the one cache names, or `None` without one.
    fn current(&self) -> Option<Vec<String>> {
        let current = self
            .cache
            .engine_root()
            .join(CACHE_DIRECTORY)
            .join("c")
            .join(CURRENT);
        fs::symlink_metadata(&current).ok()?;
        let mut names: Vec<String> = fs::read_dir(&current)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        Some(names)
    }

    fn run(&self, sandbox: &impl Sandbox, plan: &ActivationPlan) -> Attempt {
        let registry = MemoryRecordRegistry::new();
        Executor::new(
            &self.store,
            &registry,
            sandbox,
            &self.cache,
            self.project.parent().unwrap().join("work"),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized)
        .execute(plan, any_effective_runtime())
        .expect("the attempt reached a known outcome")
        .expect_attempted()
    }
}

/// A plan whose Summon runs `script` with one cache bound at `/cache/c`.
fn cached(script: &str) -> ActivationPlan {
    let body = format!(
        "command = [\"/bin/sh\", \"-c\", {script:?}]\n\
         binding = [{{ kind = \"create\", path = \"/dist\" }}, \
         {{ kind = \"cache\", name = \"c\", path = \"/cache/c\" }}]\n"
    );
    let document = format!(
        "{}[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n\
         name = \"r\"\nentries = [\"build\"]\n[ritual.summon.build]\n{body}",
        giwri_grammar::schema_line!()
    );
    let ritual = ValidatedConsumerRitual::validate(
        ConsumerRitualDocument::parse(&document)
            .unwrap()
            .into_plain()
            .unwrap(),
    )
    .unwrap();
    ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &ritual.ritual().summons[&name("build")],
        ritual.runtime(&name("build")).unwrap(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            BindingKind::Create,
            ViewPath::new("/dist").unwrap(),
        )])
        .with_caches(vec![CacheBinding::new(
            cache_name(),
            ViewPath::new("/cache/c").unwrap(),
        )]),
    )
}

/// A stand-in helper that plants `written` in every cache's upper layer, as
/// a payload writing through the overlay would have, and then reports
/// `report` — the lines after the report header.
fn stand_in(directory: &Path, report: &str) -> LinuxNamespaceSandbox {
    let helper = directory.join("giwri-sandbox-helper");
    let script = format!(
        "#!/bin/sh\n\
         while IFS= read -r line; do\n\
           case \"$line\" in\n\
             'cache '*) set -- $line; echo written > \"$5/written\" ;;\n\
             'workdir '*) break ;;\n\
           esac\n\
         done\n\
         printf '%s\\n' {header:?}\n\
         printf '%b' {report:?}\n",
        header = giwri_sandbox::encode_report(&giwri_sandbox::HelperReport::Exited { code: 0 })
            .lines()
            .next()
            .expect("a report opens with its header")
            .to_owned(),
    );
    let staged = directory.join("staged");
    fs::write(&staged, script).unwrap();
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).unwrap();
    fs::rename(&staged, &helper).unwrap();
    LinuxNamespaceSandbox::unconfined_at(helper)
}

fn only_report(attempt: &Attempt) -> &crate::CacheReport {
    let reports = attempt.cache_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].name(), &cache_name());
    &reports[0]
}

#[test]
fn a_normal_exit_publishes_the_wakings_writes_whatever_its_status() {
    for code in [0, 3] {
        let engine = Engine::new();
        let helpers = tempfile::tempdir().unwrap();
        let sandbox = stand_in(helpers.path(), &format!("outcome exited {code}\n"));
        let attempt = engine.run(&sandbox, &cached("true"));
        assert_eq!(
            attempt.disposition(),
            if code == 0 {
                Disposition::Resolved
            } else {
                Disposition::ExecutionFailed
            }
        );
        let report = only_report(&attempt);
        assert!(report.mounted().is_some(), "{report:?}");
        assert!(
            matches!(report.outcome(), CacheOutcome::Published { .. }),
            "{report:?}"
        );
        assert_eq!(engine.current(), Some(vec!["written".to_owned()]));
    }
}

#[test]
fn a_timeout_a_kill_or_a_sandbox_failure_discards_the_wakings_writes() {
    for report in [
        "outcome timeout 1000\n",
        "outcome signalled 9\n",
        "outcome setup-failed root-construction bind no\\sbind\n",
        "outcome spawn-failed no\\simage\n",
    ] {
        let engine = Engine::new();
        let helpers = tempfile::tempdir().unwrap();
        let sandbox = stand_in(helpers.path(), report);
        let attempt = engine.run(&sandbox, &cached("true"));
        let cache = only_report(&attempt);
        assert!(
            matches!(cache.outcome(), CacheOutcome::Discarded(reason) if !reason.is_empty()),
            "{report}: {cache:?}"
        );
        assert_eq!(engine.current(), Some(Vec::new()), "{report}");
    }
}

#[test]
fn a_host_without_an_overlay_gives_an_empty_cache_that_is_never_published() {
    let engine = Engine::new();
    let helpers = tempfile::tempdir().unwrap();
    let sandbox = stand_in(
        helpers.path(),
        "cache-fallback c overlay\\sunavailable\noutcome exited 0\n",
    );
    let attempt = engine.run(&sandbox, &cached("true"));
    assert_eq!(attempt.disposition(), Disposition::Resolved);
    let report = only_report(&attempt);
    assert_eq!(
        report.outcome(),
        &CacheOutcome::Fallback("overlay unavailable".to_owned())
    );
    assert!(
        report.to_string().contains("'c'") && report.to_string().contains("overlay unavailable"),
        "the diagnostic names the cache and the reason: {report}"
    );
    assert_eq!(engine.current(), Some(Vec::new()), "nothing was published");
}

#[test]
fn the_unsandboxed_path_gives_an_empty_unpublished_cache_with_a_diagnostic() {
    let engine = Engine::new();
    seed(&engine, "seeded");
    let variable = crate::process_environment::scope_path_variable("/cache/c");
    let attempt = engine.run(
        &Unsandboxed::new(),
        &cached(&format!(
            "[ -z \"$(ls -A \"${variable}\")\" ] || exit 21; echo x > \"${variable}/x\""
        )),
    );
    assert_eq!(
        attempt.disposition(),
        Disposition::Resolved,
        "the payload saw an empty, writable cache: {:?}",
        attempt.result().outcome()
    );
    let report = only_report(&attempt);
    assert_eq!(report.mounted(), None);
    assert!(
        matches!(report.outcome(), CacheOutcome::Fallback(reason) if reason.contains("unsandboxed")),
        "{report:?}"
    );
    assert_eq!(engine.current(), Some(vec!["seeded".to_owned()]));
}

fn seed(engine: &Engine, file: &str) {
    let claim = engine
        .caches()
        .claim(&cache_name(), WakingId::generate())
        .unwrap();
    fs::write(claim.upper().join(file), b"seed").unwrap();
    assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));
}

/// An unavailable cache is a miss, never a failure: the Summon runs
/// against an empty private directory, the diagnostic names the cache and
/// why, and nothing is published.
#[test]
fn a_cache_that_cannot_be_claimed_runs_empty_and_unpublished() {
    let engine = Engine::new();
    fs::create_dir_all(engine.cache.engine_root()).unwrap();
    let blocked = engine.cache.engine_root().join(CACHE_DIRECTORY);
    fs::write(&blocked, b"").unwrap();
    let helpers = tempfile::tempdir().unwrap();
    let sandbox = stand_in(helpers.path(), "outcome exited 0\n");
    let attempt = engine.run(&sandbox, &cached("true"));
    assert_eq!(attempt.disposition(), Disposition::Resolved);
    let report = only_report(&attempt);
    assert_eq!(report.mounted(), None);
    assert!(
        matches!(report.outcome(), CacheOutcome::Fallback(reason) if reason.contains("could not be claimed")),
        "{report:?}"
    );
    assert!(report.to_string().contains("'c'"), "{report}");
    assert!(
        fs::symlink_metadata(&blocked).unwrap().is_file(),
        "nothing was published"
    );
}

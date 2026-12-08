//! The shipped composed feature loop through the actual CLI binary (plan
//! 1.10, 7.2): a parent with two Alcoves, filled by two imported Rituals
//! through `giwri.toml`, checked, awakened, resumed under its pinned texts,
//! and recorded; and its hand-written inline twin, whose execution is the
//! independent evidence that composing is flattening (DB-04).

#![cfg(unix)]

#[path = "support/shipped_example.rs"]
mod shipped_example;

use assert_cmd::Command;
use giwri_domain::{RecordId, RecordKind};
use giwri_engine::{
    EffectiveConfigurationSnapshot, ExecutionContinuationRecord, GraphInstanceRecord,
};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

const SDLC: &str = include_str!("../../../examples/composed-feature-loop/rituals/sdlc.ritual.toml");
const BUILD: &str =
    include_str!("../../../examples/composed-feature-loop/rituals/build.ritual.toml");
const TEST: &str = include_str!("../../../examples/composed-feature-loop/rituals/test.ritual.toml");
const INLINE: &str =
    include_str!("../../../examples/composed-feature-loop/rituals/inline.ritual.toml");
const PROJECT: &str = include_str!("../../../examples/composed-feature-loop/giwri.toml");
const GREETING: &str = include_str!("../../../examples/composed-feature-loop/src/greeting.txt");

fn giwri(root: &Path, args: &[&str]) -> (Option<i32>, Value, String) {
    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .arg("--json")
        .arg("--project")
        .arg(root)
        .args(args)
        .output()
        .expect("the actual binary runs");
    let envelope = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    (
        output.status.code(),
        envelope,
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The text-mode run of `args`, with the giwri.toml path as `--project`
/// for the static commands.
fn giwri_text(args: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args(args)
        .output()
        .expect("the actual binary runs");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The shipped `giwri.toml` before its Ritual bindings.
fn unbound_manifest() -> String {
    PROJECT
        .split("# The parent names its Alcoves")
        .next()
        .expect("the shipped manifest")
        .to_owned()
}

/// The example's files, on the local Runtime, with `deliver` prefixed by
/// `deliver_prefix`, and nothing bound.
fn unbound_project(deliver_prefix: &str) -> TempDir {
    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::create_dir_all(root.join("rituals")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    let local = shipped_example::on_the_local_runtime;
    let sdlc = local(SDLC).replace(
        "command = [\"/bin/sh\", \"-c\", \"printf 'Delivered",
        &format!("command = [\"/bin/sh\", \"-c\", \"{deliver_prefix}printf 'Delivered"),
    );
    for (name, text) in [
        ("giwri.toml", unbound_manifest()),
        ("rituals/sdlc.ritual.toml", sdlc),
        ("rituals/build.ritual.toml", local(BUILD)),
        ("rituals/test.ritual.toml", local(TEST)),
        (
            "rituals/inline.ritual.toml",
            shipped_example::on_the_local_runtimes(INLINE, 3),
        ),
        ("src/greeting.txt", GREETING.to_owned()),
    ] {
        fs::write(root.join(name), text).expect("the example file is written");
    }
    project
}

/// The example as the README sets up tracking: each Ritual tracked, and the
/// Grimoire `track` reported added to its shipped binding.
fn project(deliver_prefix: &str) -> TempDir {
    let project = unbound_project(deliver_prefix);
    let root = project.path();
    let mut manifest = PROJECT.to_owned();
    for alias in ["sdlc", "build", "test"] {
        let tracked = track(root, &format!("rituals/{alias}.ritual.toml"), alias);
        let grimoire = tracked["payload"]["grimoire"]
            .as_str()
            .unwrap_or_else(|| panic!("{alias} is tracked: {tracked}"));
        let bound = format!("path = \"rituals/{alias}.ritual.toml\"\n");
        assert!(manifest.contains(&bound), "the shipped {alias} binding");
        manifest = manifest.replace(&bound, &format!("{bound}grimoire = \"{grimoire}\"\n"));
    }
    fs::write(root.join("giwri.toml"), manifest).unwrap();
    project
}

fn path(root: &Path, file: &str) -> String {
    root.join(file).to_str().expect("a UTF-8 path").to_owned()
}

fn awaken(root: &Path, file: &str) -> (Option<i32>, Value, String) {
    let ritual = path(root, file);
    let mut args = vec![
        "invoke",
        ritual.as_str(),
        "--unsandboxed",
        "--max-in-flight",
        "1",
    ];
    // A bound Ritual's run is associated with its one matching revision; an
    // unbound one, the inline twin, runs unlinked.
    if file.ends_with("inline.ritual.toml") {
        args.push("--unlinked");
    }
    giwri(root, &args)
}

fn family<T>(
    root: &Path,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, giwri_engine::RecordDecodeError>,
) -> Vec<T> {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the CLI leaves a readable record registry");
    giwri_engine::recorded_family(content.as_ref(), &registry, kind, decode)
        .expect("the recorded family is readable")
}

fn configurations(root: &Path) -> Vec<EffectiveConfigurationSnapshot> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = ContentStore::new(objects);
    family(root, RecordKind::GraphInstance, GraphInstanceRecord::decode)
        .iter()
        .map(|instance| {
            let bytes = content.load(&instance.effective_configuration()).unwrap();
            EffectiveConfigurationSnapshot::decode(&bytes).unwrap()
        })
        .collect()
}

/// The visit trace: each attempted Summon in the order the run reports it.
fn trace(envelope: &Value) -> Vec<(String, bool)> {
    envelope["payload"]["visits"]
        .as_array()
        .unwrap_or_else(|| panic!("the execution reports its visits: {envelope}"))
        .iter()
        .map(|visit| {
            (
                visit["summon"].as_str().unwrap().to_owned(),
                visit["attempted"] == true,
            )
        })
        .collect()
}

fn leaves(envelope: &Value) -> Vec<String> {
    envelope["payload"]["outcome"]["leaves"]
        .as_array()
        .unwrap_or_else(|| panic!("the outcome lists its leaves: {envelope}"))
        .iter()
        .map(|leaf| leaf["node"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_composed_parent_checks_strict_clean_with_its_project() {
    let project = project("");
    let root = project.path();
    let manifest = path(root, "giwri.toml");
    for file in [
        "rituals/sdlc.ritual.toml",
        "rituals/inline.ritual.toml",
        "rituals/build.ritual.toml",
        "rituals/test.ritual.toml",
    ] {
        let (code, stdout, stderr) = giwri_text(&[
            "--project",
            &manifest,
            "check",
            "--strict",
            &path(root, file),
        ]);
        assert_eq!(code, Some(0), "{file}: {stdout}{stderr}");
    }
    let (code, _, stderr) = giwri_text(&["check", &path(root, "rituals/sdlc.ritual.toml")]);
    assert_eq!(code, Some(1));
    assert!(stderr.contains("ritual.alcove"), "{stderr}");
}

#[test]
fn a_broken_fill_is_reported_in_its_own_file() {
    let project = project("");
    let root = project.path();
    fs::write(
        root.join("rituals/build.ritual.toml"),
        BUILD.replace("result = \"compile\"", "result = \"nothing\""),
    )
    .unwrap();
    let manifest = path(root, "giwri.toml");
    let parent = path(root, "rituals/sdlc.ritual.toml");
    let (code, _, stderr) = giwri_text(&["--project", &manifest, "check", &parent]);
    assert_eq!(code, Some(1));
    assert!(
        stderr.starts_with("rituals/build.ritual.toml: ritual.contract.result: "),
        "{stderr}"
    );
    let (_, stdout, _) = giwri_text(&["--json", "--project", &manifest, "validate", &parent]);
    let envelope: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(envelope["error"]["code"], "invalid_contract", "{envelope}");
    assert_eq!(envelope["error"]["file"], "rituals/build.ritual.toml");
}

#[test]
fn the_static_json_documents_of_a_composed_definition_are_refused() {
    let project = project("");
    let root = project.path();
    let manifest = path(root, "giwri.toml");
    let parent = path(root, "rituals/sdlc.ritual.toml");
    for command in ["graph", "check"] {
        let (_, stdout, _) = giwri_text(&["--json", "--project", &manifest, command, &parent]);
        let envelope: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(
            envelope["error"]["code"], "composed_static_document_unsupported",
            "{command}: {envelope}"
        );
    }
    let (code, stdout, _) = giwri_text(&["--project", &manifest, "graph", &parent]);
    assert_eq!(code, Some(0));
    assert!(stdout.contains("build/compile"), "{stdout}");
}

/// The example as shipped: its bindings name no Grimoire, so it checks and
/// runs, unlinked, before anything is tracked.
#[test]
fn the_shipped_example_awakens_untracked() {
    let project = unbound_project("");
    let root = project.path();
    fs::write(root.join("giwri.toml"), PROJECT).unwrap();
    let parent = path(root, "rituals/sdlc.ritual.toml");
    let (code, stdout, stderr) = giwri_text(&[
        "--project",
        &path(root, "giwri.toml"),
        "check",
        "--strict",
        &parent,
    ]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stderr.contains("untracked; `giwri ritual track`"),
        "{stderr}"
    );
    let (code, envelope, stderr) = giwri(
        root,
        &[
            "invoke",
            &parent,
            "--unlinked",
            "--unsandboxed",
            "--max-in-flight",
            "1",
        ],
    );
    assert_eq!(code, Some(0), "{envelope}{stderr}");
    assert_eq!(leaves(&envelope), ["deliver"]);
    assert_eq!(
        envelope["warnings"][0]["code"], "binding_untracked",
        "{envelope}"
    );
}

/// DB-04's independent evidence: the composed parent and its inline twin
/// record the same visits.
#[test]
fn the_composed_run_records_schema_three_and_the_inline_twins_trace() {
    let project = project("");
    let root = project.path();
    let (code, composed, stderr) = awaken(root, "rituals/sdlc.ritual.toml");
    assert_eq!(code, Some(0), "{composed}{stderr}");
    assert_eq!(leaves(&composed), ["deliver"]);
    let (code, inline, stderr) = awaken(root, "rituals/inline.ritual.toml");
    assert_eq!(code, Some(0), "{inline}{stderr}");
    assert_eq!(trace(&composed), trace(&inline));
    assert_eq!(
        trace(&composed)
            .iter()
            .filter(|(summon, attempted)| summon == "implement" && *attempted)
            .count(),
        3,
        "{composed}"
    );
    let schemas: Vec<bool> = configurations(root)
        .iter()
        .map(|configuration| configuration.composition().is_some())
        .collect();
    assert_eq!(
        schemas.iter().filter(|composed| **composed).count(),
        1,
        "only the composed run pins a composition"
    );
}

#[test]
fn a_fill_runs_standalone() {
    let project = project("");
    let root = project.path();
    let (code, envelope, stderr) = awaken(root, "rituals/build.ritual.toml");
    assert_eq!(code, Some(0), "{envelope}{stderr}");
    assert_eq!(leaves(&envelope), ["compile"]);
    assert!(
        configurations(root)
            .iter()
            .all(|configuration| configuration.composition().is_none()),
        "a standalone run keeps schema 2"
    );
}

#[test]
fn an_unbound_parent_is_missing_its_fills() {
    let project = project("");
    let root = project.path();
    let manifest = fs::read_to_string(root.join("giwri.toml")).unwrap();
    fs::write(
        root.join("giwri.toml"),
        manifest.replace("fill = { build = \"build\", test = \"test\" }\n", ""),
    )
    .unwrap();
    let (_, envelope, _) = awaken(root, "rituals/sdlc.ritual.toml");
    assert_eq!(envelope["error"]["code"], "missing_fill", "{envelope}");
}

/// A run crashed in `deliver`, after every fill node ran, and then
/// `change` applied to the project before the resume.
fn resumed_after(change: impl FnOnce(&Path)) {
    let marker_directory = TempDir::new().unwrap();
    let marker = marker_directory.path().join("crashed");
    let crash = format!(
        "test -e '{}' || {{ : > '{}'; kill -KILL $PPID; sleep 5; }}; ",
        marker.display(),
        marker.display()
    );
    let project = project(&crash);
    let root = project.path();
    let (code, _, _) = awaken(root, "rituals/sdlc.ritual.toml");
    assert_eq!(code, None, "the coordinator was killed");
    assert!(marker.exists());
    change(root);
    let [continuation] = family(
        root,
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one root continuation"));
    let continuation: RecordId = continuation.id();
    let (code, resumed, stderr) = giwri(root, &["resume", &continuation.to_string()]);
    assert_eq!(code, Some(0), "{resumed}{stderr}");
    assert_eq!(leaves(&resumed), ["deliver"]);
    let (code, overlay, stderr) = giwri_text(&[
        "--project",
        root.to_str().unwrap(),
        "graph",
        &family(root, RecordKind::GraphInstance, GraphInstanceRecord::decode)[0]
            .id()
            .to_string(),
    ]);
    assert_eq!(code, Some(0), "{overlay}{stderr}");
    assert!(overlay.contains("build/compile"), "{overlay}");
}

#[test]
fn a_resume_continues_under_the_pinned_texts_after_a_fill_is_edited() {
    resumed_after(|root| {
        fs::write(root.join("rituals/build.ritual.toml"), "not a Ritual").unwrap();
    });
}

#[test]
fn a_resume_continues_under_the_pinned_texts_after_a_fill_is_deleted() {
    resumed_after(|root| fs::remove_file(root.join("rituals/test.ritual.toml")).unwrap());
}

#[test]
fn a_resume_continues_under_the_pinned_texts_after_the_fill_map_changes() {
    resumed_after(|root| {
        let manifest = fs::read_to_string(root.join("giwri.toml")).unwrap();
        let swapped = manifest.replace(
            "fill = { build = \"build\", test = \"test\" }",
            "fill = { build = \"test\", test = \"build\" }",
        );
        assert_ne!(manifest, swapped);
        fs::write(root.join("giwri.toml"), swapped).unwrap();
    });
}

#[test]
fn the_json_overlay_of_a_composed_run_is_refused_and_its_text_is_not_a_definition() {
    let project = project("");
    let root = project.path();
    let (code, _, stderr) = awaken(root, "rituals/sdlc.ritual.toml");
    assert_eq!(code, Some(0), "{stderr}");
    let instance = &family(root, RecordKind::GraphInstance, GraphInstanceRecord::decode)[0];
    let (_, overlay, _) = giwri(root, &["graph", &instance.id().to_string()]);
    assert_eq!(
        overlay["error"]["code"], "composed_static_document_unsupported",
        "{overlay}"
    );
    let (_, document, _) = giwri(root, &["graph", &instance.definition_text().to_string()]);
    assert_eq!(
        document["error"]["code"], "composed_definition_text",
        "{document}"
    );
}

fn track(root: &Path, file: &str, name: &str) -> Value {
    let (_, envelope, _) = giwri(
        root,
        &["ritual", "track", &path(root, file), "--name", name],
    );
    envelope
}

/// N6 and N10: a shared parent is recorded where nothing fills it, after
/// the parent-local checks, which refuse what they can decide.
#[test]
fn an_unbound_parent_is_recorded_after_its_parent_local_checks() {
    let project = unbound_project("");
    let root = project.path();
    let tracked = track(root, "rituals/sdlc.ritual.toml", "sdlc");
    // The stanza `track` reports, with no `fill`: nothing fills the parent.
    let stanza = tracked["payload"]["binding"]["toml"]
        .as_str()
        .unwrap_or_else(|| panic!("{tracked}"));
    let manifest = fs::read_to_string(root.join("giwri.toml")).unwrap() + "\n" + stanza;
    fs::write(root.join("giwri.toml"), manifest).unwrap();
    let parent = root.join("rituals/sdlc.ritual.toml");
    let text = fs::read_to_string(&parent).unwrap();
    fs::write(&parent, text.replace("default = 4", "default = 5")).unwrap();
    let (code, recorded, stderr) = giwri(
        root,
        &["ritual", "record", &path(root, "rituals/sdlc.ritual.toml")],
    );
    assert_eq!(code, Some(0), "{recorded}{stderr}");

    for (spoiled, expected) in [
        (
            text.replace("from = \"build.log\", target = \"/in/build.log\"", "from = \"build.state.x\", target = \"/in/build.log\""),
            "invalid_alcove_reference",
        ),
        (
            text.replace("from = \"build.log\", target = \"/in/build.log\"", "from = \"build.nope\", target = \"/in/build.log\""),
            "invalid_alcove_reference",
        ),
        (
            text.replace(
                "input.source = { kind = \"tree\", from = \"implement.work\" }\noutput.artifacts",
                "input.source = { kind = \"tree\", from = \"invocation.impl_rounds\" }\noutput.artifacts",
            ),
            "alcove_binding_mismatch",
        ),
        (
            text.replace(
                "{ producer = \"test\", outcome = \"pass\" }",
                "{ producer = \"test\", outcome = \"nope\" }",
            ),
            "invalid_predicate",
        ),
    ] {
        assert_ne!(spoiled, text);
        fs::write(&parent, &spoiled).unwrap();
        let (code, refused, _) = giwri(root, &["ritual", "record", &path(root, "rituals/sdlc.ritual.toml")]);
        assert_eq!(code, Some(1), "{refused}");
        assert_eq!(refused["error"]["code"], expected, "{refused}");
    }
}

#[test]
fn a_fill_is_tracked_standalone_and_a_bound_parent_under_its_fills() {
    let project = unbound_project("");
    let root = project.path();
    for (file, name) in [
        ("rituals/build.ritual.toml", "build"),
        ("rituals/test.ritual.toml", "test"),
    ] {
        let tracked = track(root, file, name);
        assert!(tracked["payload"]["grimoire"].is_string(), "{tracked}");
    }
    fs::write(
        root.join("rituals/test.ritual.toml"),
        TEST.replace("result = \"suites\"", "result = \"nothing\""),
    )
    .unwrap();
    let refused = track(root, "rituals/test.ritual.toml", "test2");
    assert_eq!(refused["error"]["code"], "invalid_contract", "{refused}");
}

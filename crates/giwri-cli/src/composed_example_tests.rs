//! The composed example through the in-process CLI: every command that
//! loads a composed definition, live or pinned, and its refusals (plan
//! 1.10). `tests/composed_feature_loop_execution.rs` drives the same example
//! through the actual binary, crashes and resumes included.

use crate::execute;
use giwri_domain::{ContentDigest, DigestDomain, RecordKind};
use giwri_engine::{EffectiveConfigurationSnapshot, GraphInstanceRecord};
use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use tempfile::TempDir;

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/composed-feature-loop"
);
const SOURCE: &str = "source = { oci = \"docker.io/library/busybox:latest\" }\n";

fn run(args: &[&str]) -> (bool, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut command_line = vec!["giwri"];
    command_line.extend(args);
    let code = execute(&command_line, &mut out, &mut err);
    (
        format!("{code:?}") == format!("{:?}", ExitCode::SUCCESS),
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn json(args: &[&str]) -> Value {
    let mut flagged = vec!["--json"];
    flagged.extend(args);
    let (_, out, _) = run(&flagged);
    serde_json::from_str(&out).unwrap_or(Value::Null)
}

fn shipped(file: &str) -> String {
    fs::read_to_string(Path::new(EXAMPLE).join(file)).unwrap()
}

fn at(root: &Path, file: &str) -> String {
    root.join(file).to_str().unwrap().to_owned()
}

/// The example on the local Runtime, with `giwri.toml` exactly as shipped:
/// every binding untracked.
fn shipped_project() -> TempDir {
    let project = TempDir::new().unwrap();
    let root = project.path();
    fs::create_dir_all(root.join("rituals")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/greeting.txt"), shipped("src/greeting.txt")).unwrap();
    for file in ["sdlc", "build", "test"] {
        let path = format!("rituals/{file}.ritual.toml");
        fs::write(root.join(&path), shipped(&path).replace(SOURCE, "")).unwrap();
    }
    fs::write(root.join(PROJECT_MANIFEST), shipped(PROJECT_MANIFEST)).unwrap();
    project
}

/// The example with each Ritual tracked, and the Grimoires (and the
/// parent's Bloodline) `track` reported added to the shipped bindings.
fn project() -> TempDir {
    let project = shipped_project();
    let root = project.path();
    let mut manifest = shipped(PROJECT_MANIFEST);
    for alias in ["sdlc", "build", "test"] {
        let path = at(root, &format!("rituals/{alias}.ritual.toml"));
        let tracked = json(&[
            "--project",
            root.to_str().unwrap(),
            "ritual",
            "track",
            &path,
            "--name",
            alias,
        ]);
        let grimoire = tracked["payload"]["grimoire"].as_str().unwrap();
        let bound = format!("path = \"rituals/{alias}.ritual.toml\"\n");
        assert!(manifest.contains(&bound), "the shipped {alias} binding");
        manifest = manifest.replace(&bound, &format!("{bound}grimoire = \"{grimoire}\"\n"));
        if alias == "sdlc" {
            let bloodline = tracked["payload"]["bloodline"].as_str().unwrap();
            manifest = manifest.replace(
                FILL,
                &format!("{FILL}\ndefault_bloodline = \"{bloodline}\""),
            );
        }
    }
    fs::write(root.join(PROJECT_MANIFEST), manifest).unwrap();
    project
}

fn rebind(root: &Path, from: &str, to: &str) {
    let manifest = fs::read_to_string(root.join(PROJECT_MANIFEST)).unwrap();
    assert!(manifest.contains(from));
    fs::write(root.join(PROJECT_MANIFEST), manifest.replace(from, to)).unwrap();
}

const FILL: &str = "fill = { build = \"build\", test = \"test\" }";

#[test]
fn static_commands_compose_through_the_project_binding() {
    let project = project();
    let root = project.path();
    let manifest = at(root, PROJECT_MANIFEST);
    let parent = at(root, "rituals/sdlc.ritual.toml");
    let (ok, view, _) = run(&["--project", &manifest, "graph", &parent]);
    assert!(ok && view.contains("build/compile"), "{view}");
    for command in ["graph", "check"] {
        let refused = json(&["--project", &manifest, command, &parent]);
        assert_eq!(
            refused["error"]["code"], "composed_static_document_unsupported",
            "{refused}"
        );
    }
    let validated = json(&["--project", &manifest, "validate", &parent]);
    assert!(validated["payload"].is_object(), "{validated}");

    // A binding that fills too little or too much is giwri.toml's refusal.
    for (fill, code) in [
        ("fill = { build = \"build\" }", "missing_fill"),
        (
            "fill = { build = \"build\", test = \"test\", lint = \"build\" }",
            "unknown_alcove",
        ),
    ] {
        rebind(root, FILL, fill);
        let refused = json(&["--project", &manifest, "validate", &parent]);
        assert_eq!(refused["error"]["code"], code, "{refused}");
        assert_eq!(refused["error"]["file"], PROJECT_MANIFEST);
        assert!(
            refused["error"]["message"]
                .as_str()
                .unwrap()
                .contains("ritual.sdlc.fill"),
            "{refused}"
        );
        rebind(root, fill, FILL);
    }

    // A fill's own refusal is located in its bound path.
    let build = root.join("rituals/build.ritual.toml");
    let text = fs::read_to_string(&build).unwrap();
    fs::write(
        &build,
        text.replace("result = \"compile\"", "result = \"x\""),
    )
    .unwrap();
    let refused = json(&["--project", &manifest, "validate", &parent]);
    assert_eq!(refused["error"]["file"], "rituals/build.ritual.toml");
    fs::write(&build, &text).unwrap();

    // The root's own refusal is reported as a plain document's.
    let sdlc = fs::read_to_string(&parent).unwrap();
    fs::write(&parent, "not toml =").unwrap();
    let refused = json(&["--project", &manifest, "validate", &parent]);
    assert_eq!(refused["error"]["code"], "syntax", "{refused}");
    assert!(refused["error"].get("file").is_none());
    fs::write(&parent, &sdlc).unwrap();

    // A bound parent is recorded under its fills.
    fs::write(&parent, sdlc.replace("default = 4", "default = 5")).unwrap();
    let recorded = json(&[
        "--project",
        root.to_str().unwrap(),
        "ritual",
        "record",
        &parent,
    ]);
    assert!(recorded["payload"]["revision"].is_string(), "{recorded}");
}

fn family<T>(
    root: &Path,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, giwri_engine::RecordDecodeError>,
) -> Vec<T> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    giwri_engine::recorded_family(content.as_ref(), &registry, kind, decode).unwrap()
}

#[test]
fn a_composed_run_is_graphed_from_its_pinned_texts() {
    let project = project();
    let root = project.path();
    let project_root = root.to_str().unwrap();
    let parent = at(root, "rituals/sdlc.ritual.toml");
    let awakened = json(&[
        "--project",
        project_root,
        "awaken",
        &parent,
        "--unsandboxed",
    ]);
    assert_eq!(
        awakened["payload"]["outcome"]["leaves"][0]["node"], "deliver",
        "{awakened}"
    );
    let [instance] = family(root, RecordKind::GraphInstance, GraphInstanceRecord::decode)
        .try_into()
        .unwrap_or_else(|_| panic!("one run"));
    let id = instance.id().to_string();
    fs::remove_file(root.join("rituals/build.ritual.toml")).unwrap();
    let (ok, view, _) = run(&["--project", project_root, "graph", &id]);
    assert!(ok && view.contains("build/compile"), "{view}");
    let refused = json(&["--project", project_root, "graph", &id]);
    assert_eq!(
        refused["error"]["code"],
        "composed_static_document_unsupported"
    );
    let text = instance.definition_text().to_string();
    let refused = json(&["--project", project_root, "graph", &text]);
    assert_eq!(refused["error"]["code"], "composed_definition_text");

    // A pinned fill text is an ordinary definition text of its own.
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = ContentStore::new(objects);
    let bytes = content.load(&instance.effective_configuration()).unwrap();
    let configuration = EffectiveConfigurationSnapshot::decode(&bytes).unwrap();
    let fill = configuration.composition().unwrap().fills()[0]
        .definition_text()
        .to_string();
    let document = json(&["--project", project_root, "graph", &fill]);
    assert_eq!(document["payload"]["ritual"], "build", "{document}");
    let (ok, view, _) = run(&["--project", project_root, "graph", &fill]);
    assert!(ok && view.contains("compile"), "{view}");
}

/// The pinned loader's refusals, as resume, report and graph see them: a
/// fill's in its pinned label, anything else as the run's admission error.
#[test]
fn pinned_definition_refusals_are_located_or_explained() {
    let directory = TempDir::new().unwrap();
    let content = ContentStore::new(LocalObjectStore::create(directory.path()).unwrap());
    let preserve = |text: &str| {
        content
            .preserve(DigestDomain::DefinitionText, text.as_bytes())
            .unwrap()
            .digest()
    };
    let (parent, build, test) = (
        shipped("rituals/sdlc.ritual.toml"),
        shipped("rituals/build.ritual.toml"),
        shipped("rituals/test.ritual.toml"),
    );
    let root = preserve(&parent);
    let name = |value: &str| giwri_grammar::Name::new(value).unwrap();
    let broken = preserve(&build.replace("result = \"compile\"", "result = \"x\""));
    let pinned = giwri_engine::PinnedComposition::new(
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"any"),
        vec![
            giwri_engine::PinnedFill::new(name("build"), broken),
            giwri_engine::PinnedFill::new(name("test"), preserve(&test)),
        ],
    )
    .unwrap();
    let pinned_definition = crate::awaken_command::pinned_definition;
    let located = pinned_definition(&content, root, Some(&pinned), directory.path());
    assert!(matches!(located, Err(error) if error.file().is_some()));
    let unfilled = pinned_definition(&content, root, None, directory.path());
    assert!(matches!(unfilled, Err(error) if error.file().is_none()));
    let absent = ContentDigest::compute(DigestDomain::DefinitionText, b"never preserved");
    let missing = pinned_definition(&content, absent, None, directory.path());
    assert!(matches!(missing, Err(error) if error.file().is_none()));
}

/// The example as shipped binds its three Rituals without Grimoires: it is
/// checked and run with no history, and each says once that it is untracked.
#[test]
fn the_shipped_example_checks_and_awakens_with_its_bindings_untracked() {
    let project = shipped_project();
    let root = project.path();
    let manifest = at(root, PROJECT_MANIFEST);
    let (ok, _, stderr) = run(&[
        "--project",
        &manifest,
        "check",
        "--strict",
        &at(root, "rituals/sdlc.ritual.toml"),
    ]);
    assert!(ok, "{stderr}");
    assert_eq!(
        stderr
            .matches("untracked; `giwri ritual track` starts its history")
            .count(),
        1,
        "{stderr}"
    );
    assert!(stderr.contains("warning: ritual.sdlc: "), "{stderr}");
    let checked = json(&[
        "--project",
        &manifest,
        "check",
        "--strict",
        &at(root, "rituals/build.ritual.toml"),
    ]);
    let codes = |envelope: &Value| -> Vec<(String, String)> {
        envelope["warnings"]
            .as_array()
            .unwrap_or_else(|| panic!("{envelope}"))
            .iter()
            .map(|warning| {
                (
                    warning["code"].as_str().unwrap().to_owned(),
                    warning["location"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    assert_eq!(
        codes(&checked),
        [("binding_untracked".to_owned(), "ritual.build".to_owned())]
    );

    let awakened = json(&[
        "--project",
        root.to_str().unwrap(),
        "awaken",
        &at(root, "rituals/sdlc.ritual.toml"),
        "--unlinked",
        "--unsandboxed",
    ]);
    assert_eq!(
        awakened["payload"]["outcome"]["leaves"][0]["node"], "deliver",
        "{awakened}"
    );
    assert_eq!(
        codes(&awakened),
        [("binding_untracked".to_owned(), "ritual.sdlc".to_owned())]
    );
    for kind in [RecordKind::Grimoire, RecordKind::RitualRevision] {
        assert!(
            family(root, kind, |_| Ok::<_, giwri_engine::RecordDecodeError>(())).is_empty(),
            "no history is created implicitly"
        );
    }
    assert_eq!(
        fs::read_to_string(root.join(PROJECT_MANIFEST)).unwrap(),
        shipped(PROJECT_MANIFEST)
    );
}

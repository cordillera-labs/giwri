//! A package-set Nix Runtime realized by a real Nix, through the actual CLI
//! binary, in a git checkout with no flake — the measurement
//! `crates/giwri-engine/src/hermetic_store_package_set_conformance.rs` cannot
//! make with its scripted Nix (plan `2026-12-04-nix-runtime-definitions.md`,
//! item 1.7).
//!
//! Ignored by the quality gate, which is hermetic: the first resolution
//! downloads a nixpkgs archive. Run on a host with Nix and an installed
//! sandbox helper:
//!
//! ```text
//! GIWRI_NIX=$(command -v nix) cargo test -p giwri-cli --test real_nix_package_set -- --ignored
//! ```
//!
//! The Nix child runs with an empty `HOME`, so a host `nix.conf` that already
//! enables the experimental features cannot hide a missing GIWRI flag.

#![cfg(target_os = "linux")]

use assert_cmd::Command;
use giwri_domain::RecordKind;
use giwri_engine::{RealizationIdentity, RuntimeResolutionResult};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore};
use std::fs;
use std::path::Path;
use std::sync::Arc;

/// The reference nixpkgs revision the plan's Step 0 measured.
const NIXPKGS: &str = "478c8314389ef60a6286b825d8ab363ab62f73bd";

fn project(packages: &str) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
    fs::write(
        root.join("giwri.toml"),
        concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-0000000000a1\"\n\
             name = \"nix-package-set\"\n[capture]\ninclude = []\n"
        ),
    )
    .unwrap();
    fs::write(
        root.join("ritual.toml"),
        format!(
            "{}[ritual]\nname = \"probe\"\nentries = [\"hello\"]\ndefault-runtime = \"env\"\n\
             [ritual.runtime.env]\ncapabilities = []\n\
             [ritual.runtime.env.source.nix]\nnixpkgs = \"{NIXPKGS}\"\npackages = [{packages}]\n\
             [ritual.summon.hello]\n\
             command = [\"bash\", \"-c\", \"mkdir -p out && bash --version > out/v\"]\n\
             binding = [{{ kind = \"create\", path = \"/out/\" }}]\n\
             slots.v = {{ path = \"/out/v\", kind = \"file\" }}\n",
            giwri_grammar::schema_line!()
        ),
    )
    .unwrap();
    project
}

fn awaken(root: &Path, nix: &Path, home: &Path) -> Option<i32> {
    Command::cargo_bin("giwri")
        .unwrap()
        .arg("--project")
        .arg(root)
        .args(["invoke", "ritual.toml", "--unlinked"])
        .current_dir(root)
        .env("HOME", home)
        .env("GIWRI_NIX", nix)
        .output()
        .unwrap()
        .status
        .code()
}

fn results(root: &Path) -> Vec<RuntimeResolutionResult> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    giwri_engine::recorded_family(
        content.as_ref(),
        &registry,
        RecordKind::RuntimeResolutionResult,
        RuntimeResolutionResult::decode,
    )
    .unwrap()
}

fn stated(result: &RuntimeResolutionResult, fact: &str) -> Option<String> {
    let facts = result.realization()?;
    facts
        .provenance()
        .iter()
        .find(|(name, _)| name.as_str() == fact)
        .map(|(_, text)| text.as_str().to_owned())
}

fn output(result: &RuntimeResolutionResult) -> String {
    match result.realization().expect("resolved").identity() {
        RealizationIdentity::Strong(path) => path.as_str().to_owned(),
        RealizationIdentity::Weak => panic!("a Nix output path is strong"),
    }
}

#[test]
#[ignore = "realizes a nixpkgs package set with a real Nix; the quality gate is hermetic"]
fn a_package_set_realizes_in_a_flakeless_checkout_then_reuses_its_recorded_pin() {
    let Some(nix) = std::env::var_os("GIWRI_NIX") else {
        println!("SKIPPED: GIWRI_NIX names no Nix on this host");
        return;
    };
    let nix = Path::new(&nix);
    let home = tempfile::tempdir().unwrap();
    let project = project("\"bashInteractive\", \"coreutils\"");
    let root = project.path();

    assert_eq!(
        awaken(root, nix, home.path()),
        Some(0),
        "the first run succeeds"
    );
    let first = results(root);
    assert_eq!(first.len(), 1);
    assert_eq!(
        stated(&first[0], "nixpkgs-sha256-origin").as_deref(),
        Some("fetched")
    );

    // No copy of the checkout reaches the closure: the expression names
    // nixpkgs and nothing of the project.
    let closure = std::process::Command::new(nix.with_file_name("nix-store"))
        .args(["--query", "--requisites", &output(&first[0])])
        .env("HOME", home.path())
        .output()
        .unwrap();
    let closure = String::from_utf8(closure.stdout).unwrap();
    for path in closure.lines() {
        assert!(
            !Path::new(path).join("giwri.toml").exists(),
            "{path} is a copy of the checkout"
        );
    }

    // A changed definition — the revision unchanged — reuses the recorded pin
    // rather than asking for it again, and the unchanged packages realize the
    // same output.
    fs::write(
        root.join("ritual.toml"),
        fs::read_to_string(root.join("ritual.toml"))
            .unwrap()
            .replace("> out/v", "> out/v; true"),
    )
    .unwrap();
    assert_eq!(
        awaken(root, nix, home.path()),
        Some(0),
        "the second run succeeds"
    );
    let second: Vec<_> = results(root)
        .into_iter()
        .filter(|result| result.id() != first[0].id())
        .collect();
    assert_eq!(second.len(), 1, "a second resolution ran");
    assert_eq!(
        stated(&second[0], "nixpkgs-sha256-origin").as_deref(),
        Some("recorded")
    );
    assert_eq!(output(&second[0]), output(&first[0]));
    assert_eq!(
        stated(&second[0], "nixpkgs-sha256"),
        stated(&first[0], "nixpkgs-sha256")
    );
}

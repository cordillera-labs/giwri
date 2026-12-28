//! Golden runtime overlays (plan item 1.5, §7.4) for the shipped
//! feature-loop example's scripted round (§2.3), through the actual CLI binary.
//!
//! An overlay carries `UUIDv7` record identities, so before comparison every
//! identity is replaced by the place it holds in the run — an Activation by
//! its node and visit path, a fate or decision by its Activation's, a visit
//! by its path, an expansion by its site and scope, a cohort result or stop by its group and scope — and every
//! list of strings is sorted, because a list ordered by identity is order
//! free. After that the overlay is the golden, and it is the same whatever
//! order the Wakings completed in, apart from the set of cancelled members
//! of a stopped group (§7.4).

#![cfg(unix)]

#[path = "support/shipped_example.rs"]
mod shipped_example;

use assert_cmd::Command;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn giwri_json(root: &Path, args: &[&str]) -> Value {
    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .arg("--json")
        .arg("--project")
        .arg(root)
        .args(args)
        .output()
        .expect("the actual binary runs");
    assert!(
        output.status.success(),
        "{args:?}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("the CLI emits a JSON envelope")
}

/// The example as it ships, run once with `max_in_flight` Wakings at a
/// time; the overlay of its one `GraphInstance`.
fn overlay(max_in_flight: &str) -> Value {
    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::create_dir(root.join("src")).expect("the source directory");
    let shipped_ritual = shipped_example::on_the_local_runtime(include_str!(
        "../../../examples/feature-loop/ritual.toml"
    ));
    for (name, text) in [
        (
            "giwri.toml",
            include_str!("../../../examples/feature-loop/giwri.toml"),
        ),
        ("ritual.toml", &shipped_ritual),
        (
            "src/greeting.txt",
            include_str!("../../../examples/feature-loop/src/greeting.txt"),
        ),
    ] {
        fs::write(root.join(name), text).expect("the example file is written");
    }
    let ritual = root.join("ritual.toml");
    let awakened = giwri_json(
        root,
        &[
            "invoke",
            ritual.to_str().unwrap(),
            "--unsandboxed",
            "--unlinked",
            "--max-in-flight",
            max_in_flight,
        ],
    );
    // The payload names no GraphInstance (DEFERRED.md); a leaf's
    // `why activation` does.
    let leaf = awakened["payload"]["outcome"]["leaves"][0]["fact"]
        .as_str()
        .expect("the round ends in a leaf");
    let why = giwri_json(
        root,
        &["why", "activation", leaf.trim_start_matches("activation:")],
    );
    let instance = why["payload"]["provenance"]["graph_instance"]
        .as_str()
        .unwrap()
        .to_owned();
    giwri_json(root, &["graph", &instance])["payload"].clone()
}

/// Every record identity of `overlay`, named by the place it holds.
fn placeholders(overlay: &Value) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    let mut name = |id: &Value, as_: String| {
        if let Some(id) = id.as_str() {
            let kind = id.split(':').next().unwrap();
            names.insert(id.to_owned(), format!("{kind}:<{as_}>"));
        }
    };
    name(&overlay["graph_instance"], "instance".to_owned());
    name(&overlay["snapshot"], "snapshot".to_owned());
    for branch in overlay["branches"].as_array().unwrap() {
        name(&branch["leaf_continuation"], "leaf".to_owned());
        for visit in branch["visits"].as_array().unwrap() {
            let path = visit["path"].as_str().unwrap();
            name(&visit["visit"], path.to_owned());
            name(&visit["exhaustion"], path.to_owned());
        }
        for activation in branch["activations"].as_array().unwrap() {
            let member = &activation["member"]["key"];
            let at = format!(
                "{}{}@{}",
                activation["node"].as_str().unwrap(),
                member
                    .as_str()
                    .map_or(String::new(), |key| format!("[{key}]")),
                activation["scope"].as_str().unwrap()
            );
            name(&activation["member"]["occurrence"], at.clone());
            name(&activation["activation"], at.clone());
            name(&activation["admission"]["decision"], at.clone());
            name(&activation["result"]["fate"], at);
        }
        for expansion in branch["expansions"].as_array().unwrap() {
            let at = format!(
                "{}@{}",
                expansion["site"].as_str().unwrap(),
                expansion["scope"].as_str().unwrap()
            );
            name(&expansion["expansion"], at);
        }
        for cohort in branch["cohorts"]
            .as_array()
            .unwrap()
            .iter()
            .chain(branch["stops"].as_array().unwrap())
        {
            let at = format!(
                "{}@{}",
                cohort["group"].as_str().unwrap(),
                cohort["scope"].as_str().unwrap()
            );
            name(&cohort["result"], at.clone());
            name(&cohort["stop"], at);
        }
    }
    names
}

/// `value` with every identity replaced and every list of strings sorted.
fn normalized(value: &Value, names: &BTreeMap<String, String>) -> Value {
    match value {
        Value::String(text) => {
            let mut text = text.clone();
            for (id, name) in names {
                text = text.replace(id.as_str(), name);
            }
            Value::String(text)
        }
        Value::Array(items) => {
            let mut items: Vec<Value> = items.iter().map(|item| normalized(item, names)).collect();
            if items.iter().all(Value::is_string) {
                items.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
            }
            Value::Array(items)
        }
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(key, item)| (key.clone(), normalized(item, names)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn normalize(overlay: &Value) -> Value {
    let names = placeholders(overlay);
    let value = normalized(overlay, &names);
    let text = value.to_string();
    let bytes = text.as_bytes();
    let stray = (0..bytes.len().saturating_sub(9)).find(|&index| {
        bytes[index] == b':'
            && bytes[index + 1..index + 9]
                .iter()
                .all(u8::is_ascii_hexdigit)
            && bytes[index + 9] == b'-'
    });
    assert_eq!(
        stray.map(|index| &text[index.saturating_sub(24)..index + 37]),
        None,
        "every record identity has a place"
    );
    value
}

fn golden_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/goldens/feature-loop-overlay.json")
}

/// The scripted round's overlay, one Waking at a time, is the golden.
/// `GIWRI_BLESS_GOLDENS=1` rewrites it; a blessed golden is read by hand
/// against §2.3 before it is kept.
#[test]
fn the_scripted_round_overlays_as_its_golden() {
    let overlay = normalize(&overlay("1"));
    let rendered = format!("{}\n", serde_json::to_string_pretty(&overlay).unwrap());
    if std::env::var_os("GIWRI_BLESS_GOLDENS").is_some() {
        fs::create_dir_all(golden_path().parent().unwrap()).unwrap();
        fs::write(golden_path(), &rendered).unwrap();
    }
    let golden = fs::read_to_string(golden_path()).expect("the golden overlay is present");
    assert_eq!(rendered, golden);
}

/// What completion order may change (§7.4, §11): the members of stopped
/// group occurrences — which of them ran before the stop, and so their
/// results and claims — and the inputs §7.3 reports as timing-dependent
/// (here, the optional suite reports of a stopped `test_shards`).
fn without_timing(mut overlay: Value) -> Value {
    for branch in overlay["branches"].as_array_mut().unwrap() {
        let stopped: Vec<String> = branch["cohorts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|cohort| cohort.get("stop").is_some())
            .flat_map(|cohort| cohort["members"].as_array().unwrap().clone())
            .map(|member| member.as_str().unwrap().to_owned())
            .collect();
        for activation in branch["activations"].as_array_mut().unwrap() {
            let timing: Vec<u64> = activation["timing_dependent"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|position| position.as_u64().unwrap())
                .collect();
            for input in activation["admission"]["inputs"].as_array_mut().unwrap() {
                if timing.contains(&input["position"].as_u64().unwrap()) {
                    *input = Value::String("<timing dependent>".to_owned());
                }
            }
            if stopped.contains(&activation["activation"].as_str().unwrap().to_owned()) {
                for field in ["result", "state"] {
                    activation[field] = Value::String("<stopped member>".to_owned());
                }
                activation["admission"]["group"]["claims"] =
                    Value::String("<stopped member>".to_owned());
            }
        }
    }
    overlay
}

/// Plan §7.4: after normalization the overlay is identical across
/// completion orders, apart from the set of cancelled members and the
/// timing-dependent inputs.
#[test]
fn the_overlay_is_the_same_whatever_order_wakings_complete_in() {
    let serial = without_timing(normalize(&overlay("1")));
    let parallel = without_timing(normalize(&overlay("4")));
    assert_eq!(serial, parallel);
}

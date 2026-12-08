from pathlib import Path

integration = Path("crates/giwri-cli/tests/capture_diff.rs")
stage = Path("/tmp/giwri-diff-stage")
old = integration.read_text()
fixtures = old[old.index("fn project()"):old.index("fn cli(")]
tests = """use serde_json::Value;
use std::{fs, path::Path};

""" + fixtures + """fn run(project: &Path, arguments: &[&str]) -> (bool, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut args = vec!["giwri", "--project", project.to_str().unwrap()];
    args.extend_from_slice(arguments);
    let exit = crate::execute(&args, &mut out, &mut err);
    (
        exit == std::process::ExitCode::SUCCESS,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn capture(project: &Path) -> String {
    let (ok, output, error) = run(project, &["--json", "capture"]);
    assert!(ok, "{output}{error}");
    let json: Value = serde_json::from_str(&output).unwrap();
    json["payload"]["tree"].as_str().unwrap().to_owned()
}

#[test]
fn compares_two_captures_without_git_or_the_mutable_source() {
    let project = project();
    let root = project.path();
    fs::write(root.join("source/text"), "same\\nold\\n").unwrap();
    fs::write(root.join("source/binary"), [0, 1]).unwrap();
    let before = capture(root);
    fs::write(root.join("source/text"), "same\\nnew").unwrap();
    fs::write(root.join("source/binary"), [0, 2]).unwrap();
    fs::write(root.join("source/large"), vec![b'a'; 4097]).unwrap();
    let after = capture(root);
    fs::remove_dir_all(root.join("source")).unwrap();

    let bare: giwri_domain::ContentRef = before.parse().unwrap();
    let (ok, text, error) = run(root, &["diff", &bare.bare_hex(), &after]);
    assert!(ok, "{error}");
    for expected in ["source/binary", "binary", "-old", "+new", "No newline", "truncated"] {
        assert!(text.contains(expected), "{expected:?} missing from {text}");
    }
    let (ok, output, error) = run(root, &["--json", "diff", &before, &after]);
    assert!(ok, "{output}{error}");
    let json: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(json["payload"]["version"], 1);
    assert_eq!(json["payload"]["truncated"], true);
    assert_eq!(json["payload"]["changes"][0]["path"], "source/binary");
    assert_eq!(json["payload"]["changes"][0]["content"]["kind"], "binary");
    assert_eq!(json["payload"]["changes"][1]["content"]["kind"], "omitted");
    assert_eq!(json["payload"]["changes"][2]["content"]["kind"], "text");
    let (ok, output, error) = run(root, &["diff", &after, &after]);
    assert!(ok, "{error}");
    assert_eq!(output, "No changes.\\n");
}

#[test]
fn rejects_invalid_inputs_without_creating_storage_and_labels_omitted_paths() {
    let project = project();
    let root = project.path();
    let absent = "0".repeat(64);
    assert!(!run(root, &["diff", &absent, &absent]).0);
    assert!(!root.join(".giwri").exists());
    let before = capture(root);
    let (ok, output, _) = run(root, &["--json", "diff", "invalid", &before]);
    assert!(!ok);
    let json: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(json["error"]["code"], "malformed_content_ref");
    assert!(!run(root, &["diff", &before]).0);
    let file = giwri_domain::ContentDigest::compute(giwri_domain::DigestDomain::FileContent, b"x");
    for index in 0..101 {
        fs::write(root.join(format!("source/{index:03}")), b"x").unwrap();
    }
    let after = capture(root);
    assert!(!run(root, &["diff", &before, &file.to_string()]).0);
    let (ok, output, error) = run(root, &["--json", "diff", &before, &after]);
    assert!(ok, "{output}{error}");
    let json: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(json["payload"]["changes"].as_array().unwrap().len(), 100);
    assert_eq!(json["payload"]["omitted_paths"], 1);
    assert_eq!(json["payload"]["truncated"], true);
}
"""
Path("crates/giwri-cli/src/diff_command/tests.rs").write_text(tests + (stage / "additional-tests").read_text())
integration.unlink()

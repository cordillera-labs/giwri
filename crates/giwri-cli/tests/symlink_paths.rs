//! End-to-end tests for symlink handling in tracked-path resolution.
//!
//! These run the real `giwri` binary against a real filesystem with real
//! symlinks, pinning the behavior that the unit tests in `ritual_command.rs`
//! exercise through the library entry point.

#[cfg(unix)]
mod unix {
    use assert_cmd::Command;
    use std::fs;
    use tempfile::TempDir;

    const BASE: &str = concat!(
        "giwri_schema = \"0.2.3\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\"]\n",
    );

    fn giwri() -> Command {
        Command::cargo_bin("giwri").unwrap()
    }

    fn write_file(dir: &std::path::Path, relative: &str, text: &str) {
        let full = dir.join(relative);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, text).unwrap();
    }

    #[test]
    fn a_symlinked_project_root_tracks_and_reports_status_correctly() {
        let real_project = TempDir::new().unwrap();
        let link_parent = TempDir::new().unwrap();
        let link = link_parent.path().join("linked-project");
        std::os::unix::fs::symlink(real_project.path(), &link).unwrap();

        write_file(real_project.path(), "ci.toml", BASE);
        write_file(
            real_project.path(),
            "giwri.toml",
            "giwri_schema = \"0.2.3\"\n\n[project]\nname = \"p\"\n",
        );
        let file_via_link = link.join("ci.toml");

        // Track through the symlinked root.
        let track = giwri()
            .args([
                "--json",
                "--project",
                link.to_str().unwrap(),
                "ritual",
                "track",
                file_via_link.to_str().unwrap(),
                "--name",
                "ci",
            ])
            .ok()
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&track.stdout).unwrap();
        assert_eq!(
            value["payload"]["binding"]["path"], "ci.toml",
            "the reported binding path must be project-relative, not absolute or link-relative"
        );

        // A project consumes a Grimoire through ordinary configuration, so the
        // reported stanza is what makes the document tracked. Declaring it here
        // is the whole round trip: what `track` printed is what `status` reads.
        let stanza = value["payload"]["binding"]["toml"].as_str().unwrap();
        write_file(
            real_project.path(),
            "giwri.toml",
            &format!("giwri_schema = \"0.2.3\"\n\n[project]\nname = \"p\"\n\n{stanza}"),
        );

        // Status via the real (non-symlinked) path against the symlinked root.
        let real_file = real_project.path().join("ci.toml");
        let status = giwri()
            .args([
                "--json",
                "--project",
                link.to_str().unwrap(),
                "ritual",
                "status",
                real_file.to_str().unwrap(),
            ])
            .ok()
            .unwrap();
        let status_value: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
        assert_eq!(
            status_value["payload"]["divergence"]["level"], "clean",
            "status via the real path must resolve to the same tracked document"
        );
    }

    #[test]
    fn a_symlinked_subdirectory_parent_component_escapes_the_project() {
        let project = TempDir::new().unwrap();
        let elsewhere = TempDir::new().unwrap();

        write_file(project.path(), "ci.toml", BASE);
        write_file(
            project.path(),
            "giwri.toml",
            "giwri_schema = \"0.2.3\"\n\n[project]\nname = \"p\"\n",
        );
        // Put the file where sub/../ci.toml will actually land after the
        // symlink is resolved: elsewhere's parent directory.
        let target_parent = elsewhere.path().parent().unwrap();
        write_file(target_parent, "ci.toml", BASE);

        // sub/ is a symlink to a directory outside the project.
        std::os::unix::fs::symlink(elsewhere.path(), project.path().join("sub")).unwrap();

        // sub/../ci.toml — the filesystem follows the symlink, then ..
        // goes to elsewhere's parent, which is outside the project.
        let spelled = project.path().join("sub/../ci.toml");

        let output = giwri()
            .args([
                "--json",
                "--project",
                project.path().to_str().unwrap(),
                "ritual",
                "track",
                spelled.to_str().unwrap(),
                "--name",
                "ci",
            ])
            .assert()
            .failure()
            .get_output()
            .clone();

        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            value["error"]["code"], "path_outside_project",
            "a symlinked subdirectory's .. must resolve through the link target"
        );
    }
}

//! End-to-end tests for symlink handling in tracked-path resolution.
//!
//! These run the real `giwri` binary against a real filesystem with real
//! symlinks, pinning the behavior that the unit tests in ritual_command.rs
//! exercise through the library entry point.

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::process::Command;
    use tempfile::TempDir;

    const BASE: &str = concat!(
        "giwri_schema = \"0.0.1\"\n\n",
        "[ritual]\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\"]\n",
    );

    fn giwri_bin() -> std::path::PathBuf {
        let mut path = std::env::current_exe().unwrap();
        // test binary is in target/debug/deps/; the giwri binary is in target/debug/
        path.pop();
        if path.ends_with("deps") {
            path.pop();
        }
        path.push("giwri");
        path
    }

    fn write_file(dir: &std::path::Path, relative: &str, text: &str) -> std::path::PathBuf {
        let full = dir.join(relative);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, text).unwrap();
        full
    }

    #[test]
    fn a_symlinked_project_root_tracks_and_reports_status_correctly() {
        let real_project = TempDir::new().unwrap();
        let link_parent = TempDir::new().unwrap();
        let link = link_parent.path().join("linked-project");
        std::os::unix::fs::symlink(real_project.path(), &link).unwrap();

        write_file(real_project.path(), "ci.toml", BASE);
        let file_via_link = link.join("ci.toml");

        // Track through the symlinked root.
        let output = Command::new(giwri_bin())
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
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "track failed: {}",
            String::from_utf8_lossy(&output.stderr),
        );

        let value: serde_json::Value =
            serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            value["payload"]["tracked_path"], "ci.toml",
            "tracked path must be project-relative, not absolute or link-relative"
        );

        // Status via the real (non-symlinked) path against the symlinked root.
        let real_file = real_project.path().join("ci.toml");
        let status = Command::new(giwri_bin())
            .args([
                "--json",
                "--project",
                link.to_str().unwrap(),
                "ritual",
                "status",
                real_file.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "status failed: {}",
            String::from_utf8_lossy(&status.stderr),
        );

        let status_value: serde_json::Value =
            serde_json::from_slice(&status.stdout).unwrap();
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
        // Put the file where sub/../ci.toml will actually land after the
        // symlink is resolved: elsewhere's parent directory.
        let target_parent = elsewhere.path().parent().unwrap();
        write_file(target_parent, "ci.toml", BASE);

        // sub/ is a symlink to a directory outside the project.
        std::os::unix::fs::symlink(
            elsewhere.path(),
            project.path().join("sub"),
        )
        .unwrap();

        // sub/../ci.toml — the filesystem follows the symlink, then ..
        // goes to elsewhere's parent, which is outside the project.
        let spelled = project.path().join("sub/../ci.toml");

        let output = Command::new(giwri_bin())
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
            .output()
            .unwrap();

        assert!(
            !output.status.success(),
            "track should fail when the resolved path is outside the project"
        );

        let value: serde_json::Value =
            serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            value["error"]["code"], "path_outside_project",
            "a symlinked subdirectory's .. must resolve through the link target"
        );
    }
}

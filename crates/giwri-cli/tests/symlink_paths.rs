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
        giwri_grammar::schema_line!(),
        "\n",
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
            concat!(
                giwri_grammar::schema_line!(),
                "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n\n[capture]\ninclude = []\n"
            ),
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

        // A project consumes a Grimoire through ordinary configuration. The
        // reported stanza binds the document, while its path must be granted
        // separately; declaring both is what makes `status` recognize it.
        let stanza = value["payload"]["binding"]["toml"].as_str().unwrap();
        write_file(
            real_project.path(),
            "giwri.toml",
            &format!(
                "giwri_schema = \"{giwri_schema_version}\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n\n[capture]\ninclude = [\"ci.toml\"]\n\n{stanza}",
                giwri_schema_version = giwri_grammar::SCHEMA_VERSION
            ),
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
        // The escape lands on the link target's *parent*, so that parent has to
        // be a directory this test owns: taking the process-wide temporary root
        // instead would write a fixed `ci.toml` into a directory shared with
        // every other test process on the host, race with them for it, and
        // leave it behind when the test's own temporary directories are
        // removed. One owned parent holding a named child is the same scenario
        // with nothing outside it touched.
        let outside = TempDir::new().unwrap();
        let elsewhere = outside.path().join("target");
        fs::create_dir(&elsewhere).unwrap();

        write_file(project.path(), "ci.toml", BASE);
        write_file(
            project.path(),
            "giwri.toml",
            concat!(
                giwri_grammar::schema_line!(),
                "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n\n[capture]\ninclude = []\n"
            ),
        );
        // Put the file where sub/../ci.toml will actually land after the
        // symlink is resolved: the link target's own parent.
        write_file(outside.path(), "ci.toml", BASE);

        // sub/ is a symlink to a directory outside the project.
        std::os::unix::fs::symlink(&elsewhere, project.path().join("sub")).unwrap();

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

    /// Publish resolves its destination one no-follow component at a time, so a
    /// symbolic link anywhere along the way — an ancestor included — is a
    /// recorded collision refusal rather than a path it resolves through. This
    /// is today's behavior, pinned deliberately through the real binary.
    #[test]
    fn publishing_through_a_symlinked_path_component_refuses_with_the_collision_recorded() {
        let project = TempDir::new().unwrap();
        write_file(
            project.path(),
            "giwri.toml",
            concat!(
                giwri_grammar::schema_line!(),
                "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n\n[capture]\ninclude = []\n"
            ),
        );
        write_file(project.path(), "README.md", "readme\n");

        let captured = giwri()
            .args([
                "--json",
                "--project",
                project.path().to_str().unwrap(),
                "capture",
            ])
            .ok()
            .unwrap();
        let captured: serde_json::Value = serde_json::from_slice(&captured.stdout).unwrap();
        let tree = captured["payload"]["tree"].as_str().unwrap().to_owned();

        let destination = TempDir::new().unwrap();
        let real = destination.path().join("real");
        fs::create_dir(&real).unwrap();
        let link = destination.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let published = giwri()
            .args([
                "--json",
                "--project",
                project.path().to_str().unwrap(),
                "publish",
                &tree,
                "--to",
                link.join("out").to_str().unwrap(),
            ])
            .assert()
            .failure()
            .get_output()
            .clone();
        let value: serde_json::Value = serde_json::from_slice(&published.stdout).unwrap();

        assert_eq!(
            value["payload"]["outcome"], "refused_collision",
            "a link component is a refusal the attempt records, not a path it follows"
        );
        let collisions = value["payload"]["collisions"].as_array().unwrap();
        assert_eq!(collisions.len(), 1, "{collisions:?}");
        let reported = collisions[0].as_str().unwrap();
        assert!(reported.contains("a symlink is already here"), "{reported}");
        assert!(reported.contains(link.to_str().unwrap()), "{reported}");
        assert_eq!(
            fs::read_dir(&real).unwrap().count(),
            0,
            "and nothing was published through the link"
        );
    }
}

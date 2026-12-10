//! `giwri cache list|prune|clear`: inspect and reclaim the project's reusable
//! cache bindings beneath `.giwri/cache/`.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::CacheCommand;
    use crate::error_code::code;
    use giwri_domain::WakingId;
    use giwri_engine::{CacheOutcome, CacheStore};
    use std::fs;

    fn project() -> tempfile::TempDir {
        let root = tempfile::tempdir().expect("a temporary project");
        fs::write(root.path().join("giwri.toml"), "").expect("an initialized project");
        root
    }

    fn store(root: &tempfile::TempDir) -> CacheStore {
        CacheStore::beneath(&root.path().join(".giwri"))
    }

    fn seed(root: &tempfile::TempDir, cache: &str, file: &str) {
        let claim = store(root)
            .claim(
                &giwri_grammar::CacheName::new(cache).unwrap(),
                WakingId::generate(),
            )
            .unwrap();
        fs::write(claim.upper().join(file), b"0123456789").unwrap();
        assert!(matches!(claim.publish(), CacheOutcome::Published { .. }));
    }

    fn json(rendered: &str) -> serde_json::Value {
        serde_json::from_str(rendered).expect("the machine envelope parses")
    }

    #[test]
    fn an_empty_project_lists_no_caches_and_creates_no_engine_state() {
        let root = project();
        let report = run(false, root.path(), &CacheCommand::List).unwrap();
        assert!(report.contains("no caches"), "{report}");
        assert!(!root.path().join(".giwri").exists());
    }

    #[test]
    fn list_reports_each_cache_and_each_malformed_entry() {
        let root = project();
        seed(&root, "cargo", "f");
        fs::write(root.path().join(".giwri/cache/stray"), b"").unwrap();

        let human = run(false, root.path(), &CacheCommand::List).unwrap();
        assert!(human.contains("cargo"), "{human}");
        assert!(human.contains("2 generations"), "{human}");
        assert!(human.contains("stray: malformed"), "{human}");

        let machine = json(&run(true, root.path(), &CacheCommand::List).unwrap());
        let caches = machine["payload"]["caches"].as_array().unwrap();
        assert_eq!(caches.len(), 1);
        assert_eq!(caches[0]["name"], "cargo");
        assert_eq!(caches[0]["generations"], 2);
        assert_eq!(caches[0]["in_use"], false);
        assert!(caches[0]["bytes"].as_u64().unwrap() > 0);
        let malformed = machine["payload"]["malformed"].as_array().unwrap();
        assert_eq!(malformed[0]["name"], "stray");
        assert!(!malformed[0]["reason"].as_str().unwrap().is_empty());
    }

    #[test]
    fn prune_reports_what_it_removed_for_one_cache_or_all() {
        let root = project();
        seed(&root, "cargo", "f");
        seed(&root, "npm", "g");

        let one = json(
            &run(
                true,
                root.path(),
                &CacheCommand::Prune {
                    name: Some("cargo".to_owned()),
                },
            )
            .unwrap(),
        );
        assert_eq!(one["payload"]["removed"], 1);
        let all = run(false, root.path(), &CacheCommand::Prune { name: None }).unwrap();
        assert!(all.contains("removed 1"), "{all}");
    }

    #[test]
    fn clear_moves_a_cache_away_and_refuses_an_absent_malformed_or_invalid_one() {
        let root = project();
        seed(&root, "cargo", "f");
        let cleared = run(
            false,
            root.path(),
            &CacheCommand::Clear {
                name: "cargo".to_owned(),
            },
        )
        .unwrap();
        assert!(cleared.contains("cleared cargo"), "{cleared}");
        assert!(!root.path().join(".giwri/cache/cargo/current").exists());

        let absent = run(
            false,
            root.path(),
            &CacheCommand::Clear {
                name: "absent".to_owned(),
            },
        )
        .unwrap_err();
        assert_eq!(code(&absent), "cache_not_found");

        fs::write(root.path().join(".giwri/cache/odd"), b"").unwrap();
        let malformed = run(
            false,
            root.path(),
            &CacheCommand::Clear {
                name: "odd".to_owned(),
            },
        )
        .unwrap_err();
        assert_eq!(code(&malformed), "cache_malformed");

        for invalid in ["a/b", "..", ""] {
            let refused = run(
                false,
                root.path(),
                &CacheCommand::Clear {
                    name: invalid.to_owned(),
                },
            )
            .unwrap_err();
            assert_eq!(code(&refused), "invalid_cache_name", "{invalid:?}");
        }
        let refused = run(
            false,
            root.path(),
            &CacheCommand::Prune {
                name: Some("a/b".to_owned()),
            },
        )
        .unwrap_err();
        assert_eq!(code(&refused), "invalid_cache_name");
    }

    #[test]
    fn an_unreadable_cache_root_is_an_error_and_never_an_empty_report() {
        let root = project();
        fs::create_dir_all(root.path().join(".giwri")).unwrap();
        fs::write(root.path().join(".giwri/cache"), b"not a directory").unwrap();
        let error = run(false, root.path(), &CacheCommand::List).unwrap_err();
        assert_eq!(code(&error), "unwritable_engine_substrate");
    }
}

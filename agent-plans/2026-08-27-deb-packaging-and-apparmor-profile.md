# Plan: Package GIWRI as a deb with the sandbox AppArmor profile

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Turn the sandbox helper's installation path from a compiled-in constant into a documented three-layer resolution the engine can state in its diagnoses; harden the S11 profile sketch into a loadable AppArmor policy attached to the packaged helper path; and produce a Debian package that installs both and loads the profile on hosts that have AppArmor.

**Consumes:** `agent-plans/2026-08-27-m2-sandbox-spike-report.md` §4 (the measured `unprivileged_userns` transition, bwrap's non-transitive exemption, and the §4.2 sketch), `crates/giwri-sandbox` (S12), `DEFERRED.md` AppArmor entry.
**Unblocks:** Clean-VM validation of the profile, and any host installation that is not a cargo build tree.
**Does not implement:** Loading the profile into a kernel, seccomp/cgroup hardening, the graduated network grant, or any change to the sandbox composition itself.

## 1. Helper path resolution — tests first

- [x] Unit tests in a new `crates/giwri-sandbox/src/installation.rs`, covering: an absolute override that exists resolves to it; a relative override is a typed error and never falls through; an absolute override naming no file is a typed error and never falls through; the packaged path wins when no override is set; the development candidates are tried in order only when the packaged path is absent; nothing installed anywhere is a typed error listing every probed path; the cargo `deps/` layout contributes the parent directory as a candidate.
- [x] Tests that a probe's `Unavailability` names the helper that was probed, for a diagnosis that would otherwise name only a stage and step.
- [x] Implement `installation.rs` and the `Sandbox::image` attribution.
- [x] Point `giwri-cli` at the shared resolution instead of its own constant.

## 2. The AppArmor profile

- [x] Write `packaging/apparmor/giwri-sandbox-helper` hardening the §4.2 sketch.
- [x] Statically validate as far as unprivileged tooling allows; record exactly what was and was not proven.

## 3. Debian packaging

- [x] `[package.metadata.deb]` in `crates/giwri-cli/Cargo.toml` with assets, conffile, and maintainer scripts.
- [x] `packaging/debian/postinst` and `packaging/debian/postrm`.
- [x] Build and inspect the `.deb`.

## 4. Documentation

- [x] `docs/packaging-and-host-integration.md`.
- [x] Narrow the `DEFERRED.md` AppArmor entry to clean-VM validation.

## 5. Validation

- [x] `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`, `cargo fmt --all --check`, pedantic Clippy, `cargo test --workspace`, `scripts/coverage.sh`.

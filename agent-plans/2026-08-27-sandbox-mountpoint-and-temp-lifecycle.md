# Plan: sandbox mount-target ownership and per-invocation temp lifecycle

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Give the real sandbox's mount target exactly one owner — the
`Sandbox` implementation that consumes the specification — so the availability
probe and a real Waking are covered by the same implementation, and give the
`awaken` per-invocation workspace an RAII lifetime so no invocation leaves a
directory beneath the system temporary root.

**Does not implement:** any change to the sandbox wire protocol, the setup-step
vocabulary, or the helper's stage-2 root construction; any change to
`/usr` or `/etc` on the host.

## 1. Tests first (red)

- [x] `giwri-sandbox`: launching a real-sandbox specification whose
      `sandbox_root` leaf does not exist makes the leaf exist before the helper
      is spawned (red today: nothing creates it).
- [x] `giwri-sandbox`: a `sandbox_root` that cannot be created is
      `SandboxError::Refused`, named and located, and never reaches the helper.
- [x] `giwri-sandbox`: `probe` against a root whose leaf is absent — the shape
      `awaken` actually produces — leaves the leaf existing and reports
      available.
- [x] `giwri-sandbox`: the `mount-denied` guidance names the missing mount point
      before it speculates about an outer container.
- [x] `giwri-cli`: after a probe-selecting `awaken` that fails, and after a
      successful `--unsandboxed` run, the invocation's temporary root is gone.
- [x] `kernel_isolation.rs`: the fixture stops pre-creating `root`, so the
      kernel criteria measure the same absent-leaf shape production produces.
- [x] `packaged_helper.rs`: a new host-aware integration test that exercises the
      packaged, profiled helper when it is present and functional.

## 2. Implementation

- [x] `SandboxSpec::prepare_root` — the one implementation of mount-target
      existence.
- [x] `LinuxNamespaceSandbox::launch` calls it after validation, before spawn.
- [x] Remove `giwri-engine`'s duplicate `prepare_root`.
- [x] Rewrite the `MountDenied` guidance.
- [x] `awaken` roots each invocation in a `tempfile::TempDir` removed on every
      exit path.

## 2b. Found while proving it (in scope because the fix uncovered it)

Once the mount point existed, the packaged helper probed *available* on the
development host for the first time, and the payload then failed to `exec` with
`EACCES` and `apparmor="DENIED" ... info="profile transition not found"`.

- [x] The shipped profile's payload transition named `&giwri_payload`, an
      unqualified reference that resolves against the helper profile's (empty)
      set of children. Corrected to `giwri-sandbox-helper//&giwri_payload`, the
      form Ubuntu's own bwrap profile uses, and documented in
      `docs/packaging-and-host-integration.md` with the operator's reload.
- [x] The new packaged-helper test treats a payload that will not start as a
      stale installation and skips with that reason, rather than failing a
      suite on a host whose `/etc/apparmor.d` copy predates the package.

## 3. Validation

- [x] `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`,
      `cargo fmt --all --check`, pedantic clippy with `-D warnings`,
      `cargo test --workspace`, `scripts/coverage.sh`.

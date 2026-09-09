# Plan: a locally built helper that a profile can attach to, beside the packaged one

**Date:** 2026-09-08
**Status:** Not Started
**Shelved:** 2026-09-08, in favour of relaxing `kernel.apparmor_restrict_unprivileged_userns` on a development host that is a dedicated VM. Measured the same day: the kernel-isolation suite went from twenty-seven criteria skipped to twenty-seven passed in 1.71 s, with no install, no second binary carrying the capability grant, and no repository change at all. This plan's own "Why" concedes the value is a shortened feedback loop rather than a prevented escape, and one sysctl shortens it for nothing. **What would bring it back:** a development host that is *not* a dedicated VM, where a host-wide relaxation is the wrong trade and a confined local helper is the only route left; or a reason to care about the local-versus-packaged distinction beyond the test suite. `GIWRI_REQUIRE_SANDBOX` (#101) is what keeps either route honest, by making a silently skipping suite a failure rather than a pass.
**Scope:** A second installed sandbox helper — `giwri-sandbox-helper-local` — root-owned at a fixed path with its own AppArmor profile, so a contributor can exercise the real sandbox from a checkout without displacing a packaged installation. `crates/giwri-sandbox/src/installation.rs` gains a resolution layer for it, the kernel-isolation suite prefers it when its bytes are the artifact under test, and `scripts/install-dev-helper.sh` becomes the thing that puts it there and takes it away again. The packaged path, the Debian package, and the profile attached to them are not touched.
**Consumes:** `crates/giwri-sandbox/src/installation.rs` (the three-layer resolution, `PACKAGED_HELPER_PATH`, `HelperOrigin`, `InstalledHelper::shadowed`, `ShadowedHelper`), `crates/giwri-sandbox/tests/kernel_isolation.rs` (`helper()`), `packaging/apparmor/giwri-sandbox-helper`, `scripts/install-dev-helper.sh`, `docs/packaging-and-host-integration.md`, `crates/giwri-cli` (the `sandbox_helper_shadowed` warning surface).
**Unblocks:** the kernel-isolation suite as a measurement a contributor can run, rather than one only CI performs. That gap has a measured cost: on 2026-09-08 a `process_group` call added to the stage-2 re-exec — which cannot succeed inside a fresh PID namespace — passed every local gate and failed CI.
**Does not implement:** `giwri-dev`. That is a separate, already-specified surface for repository maintenance (`docs/developer-tooling.md`), and folding a product-CLI concern into it would muddle a design that is already written down. No variant of the `giwri` product CLI: the CLI needs no installation, because nothing attaches a profile to it — it runs from the checkout. No change to `PACKAGED_HELPER_PATH`, to `packaging/debian`, or to the profile the package ships. No `--package` mode building a `.deb` from the tree: with two helper paths there is nothing left for it to resolve.

## Why

AppArmor attaches profiles by executable path. The profile granting the helper the capabilities it needs inside its own user namespace names `/usr/lib/giwri/giwri-sandbox-helper` exactly, so a helper in `target/debug` is one no profile can confine. On Ubuntu 24.04 and later `unshare(CLONE_NEWUSER)` then succeeds, AppArmor transitions the caller into the stock `unprivileged_userns` profile whose first rule is `audit deny capability`, and the `/proc/self/uid_map` write fails with `EPERM` three steps later. Every criterion in the kernel-isolation suite skips.

The current answer — install the locally built helper *over* the packaged one — works and is wrong in a specific way: it replaces half of a packaged installation. The packaged `/usr/bin/giwri` then speaks to a helper from a working tree, and the two handshake on `PROTOCOL_VERSION` and a build fingerprint. A disagreement is refused at the handshake rather than misunderstood, which is the versioning doing its job, but the packaged engine stops starting Wakings until the package is reinstalled. It also forces a mode switch: a packaged helper is a release build and the suite compares against its own debug build, so a coherent packaged installation and a runnable suite cannot both be true of one host at one moment.

Two paths remove the conflict rather than scheduling it. Nothing is displaced, nothing needs restoring, and the two artifacts are the two things they always were: what the package ships, and what this checkout built.

## Security

This installs a **second binary carrying the userns capability grant**, and that is the part of this plan to think hardest about rather than inherit by analogy.

- The local path must be root-owned and non-user-writable, for exactly the reason the packaged one is: a capability-granting profile attached to a path its own user can write is a privilege-escalation primitive rather than a sandbox. Installing therefore requires root, and that cannot be designed out.
- The local profile must grant no more than the packaged profile. It should be *generated* from `packaging/apparmor/giwri-sandbox-helper` by substituting the attachment path and profile name, not maintained as a second checked-in file, so the grant cannot drift between them. The generation is a textual substitution of two lines and must be asserted by a test, because a silent failure to substitute would attach nothing and a partial substitution could attach the grant to the wrong path.
- Resolution preferring the local helper over the packaged one is a development convenience on a machine that has one, and a way to shadow the packaged helper on a machine that should not. Installing it takes root, so its presence is an explicit act — but the CLI must say so, the way it already says so for the reverse case.

## Design decisions this plan makes

**The name is `giwri-sandbox-helper-local`**, installed at `/usr/lib/giwri/giwri-sandbox-helper-local`, with its profile at `/etc/apparmor.d/giwri-sandbox-helper-local`. A suffix on the existing artifact rather than a new noun: it is the same helper, locally built, it sorts beside its sibling, and the profile name stays obviously parallel. `-dev` is rejected because `giwri-dev` is a different thing.

**Resolution order becomes override → local → packaged → development layout.** The local layer must precede the packaged one or the case this plan exists for — a contributor on a machine that also has the package — does not work. Absence still falls through; only the override is a typed error when it does not resolve, exactly as today.

**The shadowing warning gains its mirror.** `installation.rs` already carries `ShadowedHelper` for "the packaged helper was chosen while a build-layout helper also exists". Choosing the local helper while a packaged one exists is the same trap pointing the other way and must be surfaced the same way, through the existing `sandbox_helper_shadowed` warning surface rather than a new one.

## Implementation checklist

### 1. Tests, before any of it exists

- [ ] Resolution prefers a local helper over a packaged one when both are present.
- [ ] Resolution falls through a missing local helper to the packaged one, and through both to the development layout.
- [ ] A stated `GIWRI_SANDBOX_HELPER` still outranks the local layer, and still fails as a typed error rather than falling through.
- [ ] Choosing the local helper while a packaged one exists reports a shadowing, naming both paths.
- [ ] Choosing the local helper with no packaged one present shadows nothing.
- [ ] The generated profile attaches to the local path and names the local profile, and is otherwise byte-identical to the packaged profile — the assertion that the grant did not widen.
- [ ] Place these as `#[cfg(test)]` units inside `installation.rs`, because `scripts/coverage.sh` measures `--lib` only.
- [ ] Confirm each fails before the implementation exists.

### 2. Resolution

- [ ] Add `LOCAL_HELPER_PATH` beside `PACKAGED_HELPER_PATH`, and a `HelperOrigin` variant for it.
- [ ] Insert the layer between the override and the packaged path, and extend the module doc: what the layer is for, why it precedes the packaged one, and that it is installed by hand rather than by a package.
- [ ] Extend the shadowing report to the new pairing.

### 3. The profile

- [ ] Generate the local profile from the packaged one at install time, substituting the `profile <name> <path>` line and nothing else.
- [ ] Refuse to install a profile whose substitution did not take, rather than loading one that attaches to the wrong path or to nothing.
- [ ] State in `packaging/apparmor/giwri-sandbox-helper` that a second profile is derived from it, so an editor of the packaged profile knows the derived one exists.

### 4. The script

- [ ] `scripts/install-dev-helper.sh` installs to the local path with the generated profile, and no longer touches the packaged path.
- [ ] Keep the build going through the test target (`cargo test --test kernel_isolation --no-run`), not `cargo build --bin`: the two produce different binaries — measured 2026-09-08, differing by ~11 KB and by every hash — and installing the other one fails the suite's identity check silently.
- [ ] Keep the compare-before-install path, so an unchanged helper and profile cost no root prompt.
- [ ] Replace `--restore` with a removal: take the local helper and its profile away, leaving a packaged installation untouched because it never was touched. Drop `--package`, which existed only to resolve a conflict this plan removes.
- [ ] Drop the packaged-install warning, which described a displacement that no longer happens.

### 5. The suite

- [ ] `helper()` in `kernel_isolation.rs` compares against the local path rather than the packaged one, keeping the identity check unchanged: identical bytes are the artifact under test at a path a profile can attach to, a differing copy is stale and refused with a line naming the script, and absence is today's behaviour, which is what CI gets.

### 6. Documentation

- [ ] `docs/packaging-and-host-integration.md`: the two paths, the resolution order, why the local one precedes the packaged one, that its profile is derived, and that it is removed rather than restored-from.
- [ ] Say plainly that this does not make local runs a substitute for CI: the suite is the same measurement on a host that reaches it by the other route, and CI's route — relaxing the sysctl — remains wrong on a workstation.

### 7. Validation

- [ ] `scripts/check.sh` in full.
- [ ] `scripts/portable-check.sh`, separately: it is not part of `check.sh`, prints no verdict line, and its exit code must be captured.
- [ ] `scripts/dylint.sh`, separately.
- [ ] `cargo test` in `lints/giwri_lints`, which no repository gate reaches.
- [ ] **A manual step, because it needs root and cannot be automated in the gate:** install, then run the kernel-isolation suite with `--nocapture` and observe *no* `SKIPPED` lines. Record the observation in the pull request. Until that is done the plan's central claim is unverified — the identity check's success path has never been observed choosing an installed helper, only its two failure paths.
- [ ] Then remove, and observe the suite skipping again with a packaged installation still working.

## Review history

_(No review rounds yet.)_

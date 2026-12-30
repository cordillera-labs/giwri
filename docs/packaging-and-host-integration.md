# Packaging and host integration

GIWRI's sandbox is the mechanism by which its execution-view, effect-authority,
and storage-integrity contracts become operating-system truth rather than
documentation. On an Ubuntu-family host that mechanism does not work by default,
and the reason it does not is a policy decision about one executable path. That
makes packaging a correctness concern for this project rather than a convenience:
**where the helper is installed determines whether it can be confined at all.**

This document states the install layout, why the AppArmor profile is shaped the
way it is, how the engine finds the helper, and exactly what an operator runs.

## The install layout

| Path | What it is |
| --- | --- |
| `/usr/bin/giwri` | The command. |
| `/usr/lib/giwri/giwri-sandbox-helper` | The stage-1 sandbox helper the engine spawns. Not on `PATH`: it is spawned by the engine, never by a person. |
| `/etc/apparmor.d/giwri-sandbox-helper` | The AppArmor profile, attached to the helper's path above. A dpkg conffile. |
| `/usr/share/doc/giwri/` | This document and the generated copyright. |

Three files name that helper path, and all three must agree: the profile's
attachment line, `PACKAGED_HELPER_PATH` in
`crates/giwri-sandbox/src/installation.rs`, and the `assets` entry in
`crates/giwri-cli/Cargo.toml`.

The path is fixed and non-user-writable because **AppArmor attaches profiles by
executable path**. A helper reached out of a build directory, a `~/.cargo/bin`
installation, or anywhere else a user can write is a helper no profile can
confine — and, worse, a writable path under a capability-granting profile would
be a privilege-escalation primitive rather than a sandbox.

## Why the profile exists

The S11 spike measured the failure precisely
(`agent-plans/2026-08-27-m2-sandbox-spike-report.md` §3). On Ubuntu 24.04 and
later, with `kernel.apparmor_restrict_unprivileged_userns=1`:

1. `unshare(CLONE_NEWUSER)` **succeeds**. The syscall does not fail.
2. AppArmor transitions the calling process into the stock `unprivileged_userns`
   profile, whose first rule is `audit deny capability`.
3. The process holds no capabilities in the namespace it just created, so
   writing `/proc/self/uid_map` fails with `EPERM` — and `mount` and
   `pivot_root` would fail the same way.

`bwrap` works on such a host only because Ubuntu ships
`/etc/apparmor.d/bwrap-userns-restrict`, a profile attached to `/usr/bin/bwrap`.
It is not a kernel difference. It is a policy exemption granted to one binary by
path, and it is deliberately **non-transitive**: bwrap's own children are stacked
into a capability-stripped subprofile so that bwrap cannot be used to bypass the
restriction generally.

`packaging/apparmor/giwri-sandbox-helper` is the same idea, attached to GIWRI's
helper.

### The `ix`-on-self subtlety

This is the one thing in the profile that is easy to get wrong and produces a
completely misleading failure when it is.

GIWRI's helper runs in two stages, because `unshare(CLONE_NEWPID)` affects the
caller's *subsequent children* rather than the caller. Stage 1 creates the
namespaces and then **re-executes the same binary** as stage 2, which is PID 1 of
the new PID namespace and is the process that mounts, pivots, and acts as the
init whose death collapses the namespace.

That re-exec must **inherit** the profile:

```text
allow ix /usr/lib/giwri/giwri-sandbox-helper,
```

A bwrap-style `allow pix /** -> &stripped` applied to the helper's own path would
stack stage 2 into the capability-stripped subprofile, and stage 2 would then
lose `CAP_SYS_ADMIN` in the very user namespace stage 1 had just created. Every
mount would fail, and the report would say `mount-denied` at the first mount of
the root tmpfs — a truthful errno with an entirely misleading cause.

The difference from bwrap is structural, not stylistic: **bwrap executes a
different program; GIWRI executes itself.** An exact path rule dominates the
`/**` rule, so this works by match specificity rather than by ordering in the
file.

### What the payload gets

The payload is stacked into the `giwri_payload` profile, which denies
`capability` and `change_profile` and is otherwise permissive — matching the
stock `unprivileged_userns` profile.

The transition names that profile in full:

```text
allow px /** -> giwri-sandbox-helper//&giwri_payload,
```

`giwri_payload` is a peer profile in the same file rather than a child of the
helper's, so the unqualified `&giwri_payload` this rule first carried resolved
against an empty set of children. The kernel then refused the payload's `exec`
with `EACCES` and `info="profile transition not found"`, and the engine reported
an image that could not be started — truthful, and with no hint that policy was
the cause. Ubuntu's own bwrap profile spells the same transition
`bwrap//&unpriv_bwrap`.

An installation whose `/etc/apparmor.d/giwri-sandbox-helper` predates this
correction isolates correctly and starts no payload. Refresh and reload it:

```sh
sudo install -m 644 packaging/apparmor/giwri-sandbox-helper \
    /etc/apparmor.d/giwri-sandbox-helper
sudo apparmor_parser -r /etc/apparmor.d/giwri-sandbox-helper
```

### Working on the sandbox from a development tree

A helper in `target/debug` is at a path no profile names, so on a workstation
with `kernel.apparmor_restrict_unprivileged_userns=1` it hits the denial above
and every sandbox conformance test skips. `scripts/install-dev-helper.sh` builds
the helper and installs it, root-owned, to the packaged path with the profile
beside it, which is what makes a development `invoke` reach a real sandbox. It builds the helper
the way the suite builds it — `cargo test --test kernel_isolation --no-run`,
not `cargo build --bin`, because the test target's feature unification produces
a different binary and installing the other one fails the comparison silently.
It compares before it installs and exits without asking for root when the
installed helper and the profile already match the tree, so it is a no-op in every loop
that does not touch the helper. Root cannot be avoided for the install itself:
a capability-granting profile attached to a path its own user can write would be
a privilege-escalation primitive rather than a sandbox.

### The cheapest route on a dedicated development VM

If the machine is a VM whose only job is GIWRI, relax the restriction and run the
suite against the build-tree helper directly:

```sh
echo 'kernel.apparmor_restrict_unprivileged_userns = 0' |
    sudo tee /etc/sysctl.d/99-giwri-dev.conf
sudo sysctl --system
```

Measured on 2026-09-08: the kernel-isolation suite went from twenty-seven
criteria skipped to **twenty-seven passed in 1.71 s**, with no install, no second
binary carrying the capability grant, and no repository change at all.

This is the same route CI takes, and the profile's own header states its
condition: it is a host-wide relaxation affecting every process on the machine,
"acceptable on an ephemeral CI runner and wrong on a workstation". A dedicated
development VM is the first case, because the isolation boundary is the VM. A
machine you also live on is the second, and the install below is for it.

### A skipped criterion is not a passing one

Both sandbox suites skip by early return, which `cargo test` reports as a pass.
A suite that has silently stopped measuring anything is therefore
indistinguishable, in a log, from one measuring everything — which is why these
criteria skipped on every development machine for as long as they existed and
nobody noticed.

`GIWRI_REQUIRE_SANDBOX` closes that. Where it is set, an unavailable sandbox
fails the run and names what refused; where it is not, the skip stands, because a
contributor's machine legitimately may not sandbox and a suite that refused to
run there would simply be turned off. CI sets it on the jobs that run these
suites.

`--package` is the other half of the same script: it regenerates the attribution
bundle, builds the workspace in release, packages with `cargo-deb` and installs
the result, so the engine and the helper both come from this tree and cannot
disagree at the handshake. `--restore` puts the archive's package back.

The three modes are not interchangeable, and the tension is inherent rather than
an oversight. A packaged helper is a **release** build; the suite compares
against the helper it was built beside, which is a **debug** build. So a
coherent packaged installation and a runnable kernel-isolation suite cannot both
be true of one host at one moment. Install the suite's helper to measure the
sandbox; install the package to run workflows against a packaged GIWRI; switch
by re-running the script.

On a host that also has the package installed, the default mode replaces half of it. The
packaged `/usr/bin/giwri` then speaks to a helper from the development tree, and
the two handshake on `PROTOCOL_VERSION` and a build fingerprint — so a
disagreement is refused at the handshake rather than misunderstood, but the
packaged engine stops starting Wakings until `apt-get install --reinstall giwri`
puts its own helper back. The script says so before it asks for root. Workflows
run from the development tree are unaffected, because engine and helper both
come from it.

CI takes the other route this profile's own header names — relaxing the sysctl,
which is acceptable on an ephemeral runner and wrong on a workstation. The
consequence is that the kernel-isolation suite is a CI-only measurement by
default, and a regression in the helper's namespace setup is invisible until it
gets there. One was, on 2026-09-08: a process-group call added to the stage-2
re-exec, which cannot succeed inside a fresh PID namespace, passed every local
gate and failed CI.

The suite probes the installed helper when its bytes are identical to the one
the test binary was built beside, and the build-tree helper otherwise. Identical
bytes are the same artifact, so nothing is substituted by preferring the path
that can run it; an installed copy that differs is a *stale* artifact, and the
suite refuses it with a line naming this script rather than skipping silently.

That closes the local gap but does not replace CI, which measures the same
criteria on a host that reaches them by the other route.

That permissiveness is deliberate. AppArmor is not the payload's confinement
mechanism. What actually constrains a Waking is per-Waking and derived from its
declared specification: the mount topology it sees (a pivoted private root over a
tmpfs with only its declared scopes bound in), the enforced Landlock ruleset, and
the empty network namespace when network authority was not granted. An AppArmor
profile is per-path and identical for every Waking, so it cannot express a
Waking's execution view and should not pretend to. Its one job is to strip the
capability grant, so that the helper cannot become a general
user-namespace-restriction bypass.

The result is the honest statement of what installing this package changes: a
payload ends up with exactly the authority the host already extends to any
unconfined process, and the helper — and only the helper — gains the ability to
hold capabilities inside a namespace it created.

The stacking form (`&`) is required rather than preferred. By the time the
payload is spawned, stage 2 has applied its Landlock ruleset, and Landlock's
`restrict_self` requires `PR_SET_NO_NEW_PRIVS`. Under no-new-privs the kernel
will not perform a domain transition that could gain privilege; stacking only
removes privilege and is therefore permitted.

## Machine-local Capture policy

The optional local configuration file is `$XDG_CONFIG_HOME/giwri/config.toml`,
or `$HOME/.config/giwri/config.toml` when `XDG_CONFIG_HOME` is unset. Set
`GIWRI_CONFIG` to a file path to override that search; a missing override is
an error, while an absent default file means the default policy. The file
declares `giwri_local_schema = "0.1.0"` and may contain a `[capture]` table
with `unmapped = "warn"` or `unmapped = "refuse"`. Unknown keys and versions
are refused with the file path in the error. Its policy combines with the
tracked project's policy by OR: either `"refuse"` stops admission when the
grant leaves a root node unmapped. The local file never changes the Capture
boundary or enters project history; see
[`boundary-summon-semantics.md`](boundary-summon-semantics.md) §2.

## How the engine finds the helper

`crates/giwri-sandbox/src/installation.rs` resolves the helper in three layers,
in order:

1. **`GIWRI_SANDBOX_HELPER`**, an absolute path. An operator who sets this has
   said where the helper is.
2. **`/usr/lib/giwri/giwri-sandbox-helper`**, the packaged path — the only layer
   an AppArmor profile can attach to.
3. **The build layout**: the helper beside the running binary, and — because
   Cargo puts test and example binaries one level deeper — beside its parent
   directory too. This is what makes `cargo run` work without an installation.

Only layers 2 and 3 fall through, and only on absence. A `GIWRI_SANDBOX_HELPER`
that is relative, or absolute but naming no file, is a typed configuration error
and **never** a fall-through to a later layer. Silently sandboxing Wakings with a
different binary than the operator named would make the sandbox's provenance a
guess, and provenance is the thing GIWRI records.

Every availability refusal names the helper that was probed. That is what makes
the diagnosis actionable: `userns-denied` against
`/usr/lib/giwri/giwri-sandbox-helper` means the profile is missing or not
loaded, while the same classification against a path in a build tree means no
profile could ever have attached.

### A helper the host will not confine is refused, never used

Resolution says where the helper is; it does not say the host will confine what
is there. Before any probe runs, the helper file is inspected — it must be a
regular, non-symlink file owned by root and writable by no unprivileged user —
and a file failing that inspection ends the invocation. It is never warned about
and used: launching a payload through it would record a kernel-confined sandbox
kind for an attempt that had no kernel boundary, and evidence that says the
wrong thing is worse than a refusal. Which refusal depends on the layer the
helper came from, because the two are acted on differently:

| Layer | Refusal | What it means |
| --- | --- | --- |
| Packaged | `sandbox_helper_unauthenticated`, located at the helper | A tamper indicator. This path is supposed to be root-owned and unwritable; refresh or reinstall the package. |
| `GIWRI_SANDBOX_HELPER` override, or the build layout | `sandbox_helper_unconfined`, located at `--unsandboxed` | Not tamper. No profile attaches to either path, so this is the ordinary state of a helper outside a package. |

The inspection and the launch reach the file by name rather than through one
held descriptor: the trust check is a `symlink_metadata` of the helper's path,
and the launch is a `Command::new` of the same path, which the kernel resolves
again at exec. So this is not the descriptor-anchored discipline §5.1 of the
boundary semantics states for Capture and Publish, and it is not claimed to be.
It is accepted for the one origin the inspection is a boundary for: the packaged
helper lives in a root-owned directory, so a party who could exchange the file
between the two lookups could equally replace it at rest, and the check would
have been answering about the wrong file either way. The override and
build-layout origins are never confinable, so nothing rests on the inspection
for them.

The second refusal names the origin, the path, and the inspection's diagnosis,
and its locus is the remedy rather than a recommendation: install the packaged
helper under its profile, or select the weak, unsandboxed bootstrap Runtime
realization on purpose, so the Waking records that it ran without a boundary.
This deliberately costs the from-source workflow an extra flag on any host that
will not confine a build-tree helper.

### The packaged helper can shadow a fresher build

Layer 2 is checked before layer 3 unconditionally, which is a trap for a
contributor with both a package installed and a freshly rebuilt helper in
their build tree: `invoke` runs the packaged binary, not the one they just
built, and says nothing by default. When resolution chooses the packaged
helper while a build-layout helper also exists, `invoke` reports a
`sandbox_helper_shadowed` warning naming both paths — a `warning:` line on
stderr in human mode, and a `MachineWarning` in the `--json`
envelope's `warnings` array otherwise. It changes nothing about which helper
runs or how the command exits; it only says so. The warning never fires for
an override (`GIWRI_SANDBOX_HELPER` is an explicit choice) or for a
development-layout resolution (nothing was shadowed to reach it). The two
escapes it names are the same two options above: set `GIWRI_SANDBOX_HELPER` to
run the development build instead, or reinstall the package to refresh the
one that actually runs.

### A packaged helper and the engine must speak the same protocol

The engine and the helper are one binary pair split across a process boundary,
and the boundary is versioned. Every request carries a header line naming the
protocol version and the build fingerprint of the crate that wrote it, and the
far end refuses anything else: a version it does not speak, or a fingerprint from
a different build. Both refusals classify as `helper_protocol_mismatch` and reach
the operator as an ordinary `sandbox_unavailable` at startup, with the helper path
that was probed named in the diagnosis. No Waking is created, and nothing is
silently downgraded — a version-skewed helper is refused by exactly the same law
that refuses a host without user namespaces.

Milestone 2 made this operationally visible twice, and the protocol now stands at
version 8 (see the end of this section). Version 1 handed the request to stage 1 as `argv[1]`, which
`/proc/<pid>/cmdline` publishes host-wide; once a request could carry ephemeral
secret delivery, that became a credential published to every process on the
machine, so version 2 writes the whole request to standard input instead
([`execution-sandbox-isolation.md`](execution-sandbox-isolation.md)). Version 3
then added the payload-started marker between the request and the report, so a
helper that dies during setup is distinguishable from one that died after the
payload began — a distinction the engine cannot make honestly without it. Neither
change is backward compatible, and deliberately so: a compatibility shim for the
first would have to keep the `argv` path reachable, and one for the second would
have to guess the fact the marker exists to state.

Milestone 2.2 added the `runtime` request field, which names the resolved Runtime
realization's userspace, and deliberately did **not** move to version 3. Nothing
about the transport, the header, or the escaping changed; a request from a Waking
whose realization projects no userspace is byte-identical to what version 2 already
carried; and the decoder's field vocabulary is closed, so a helper that predates the
field refuses the whole request at the `protocol-decode` step rather than running a
payload without the base userspace it was authorized to have. The operator-visible
outcome is the same `helper_protocol_mismatch` refusal a version bump would have
produced, reached by the mechanism that was already there. Note the practical
consequence: the build fingerprint, not the version number, is what catches a
package built from a pre-2.2 tree at the same crate version.

The fixed payload-identity boundary then moved it to version 4, because the
semantics of the payload the helper launches changed rather than the transport. Stage 2 keeps the helper profile
while it constructs the root, then enters the nested payload user namespace,
maps the default `1000:1000` identity and clears the payload's permitted,
effective, inheritable, ambient and bounding capability sets. A command Summon
that declares `identity = "root"` instead maps `0:0` and retains capabilities
inside the nested user namespace. Neither choice grants host root. A helper
built before that boundary and an engine
built after it would disagree about what a payload is, and the build
fingerprint alone cannot tell them apart within one crate version, so the
protocol version does. The payload profile transition still applies at the
execution boundary: the helper's construction grant is not inherited by the
payload.

The one-way STDIO boundary then moved it to version 5, and again the reason is a
change in what the helper is asked to do rather than in how it is asked. A request
may now route a payload stream to an engine-created FIFO rather than to a host file
or to `/dev/null`, and it may name an ephemeral file the payload is to receive on
its standard input — where version 4 always gave the payload a null standard input,
because stage 2's own standard input is the protocol request. Both are opened by
the helper before the pivot, at the same place and for the same reason the file
routing already was: the path is resolved outside the sandbox, and the payload
inherits a descriptor onto something it can no longer name. A version-4 helper
handed a version-5 request would refuse it at the `protocol-decode` step — the
field vocabulary is closed — but the version bump states the disagreement rather
than leaving it to a decoder, because a helper that silently gave a payload a null
standard input where a value was declared would produce a Waking that ran with the
wrong inputs and recorded that it had the right ones.

The bounded writable-scratch surface then moved it to version 6, on the same
criterion the two moves before it were decided by: what the payload gets changed.
A request now carries `scratch-bytes` and `scratch-entries` — their own fields
rather than a smuggled `rlimit`, because a tmpfs bound is a property of the mount
every process of the Waking writes through and not of any one process — and the
helper mounts the payload's `/tmp` under them, verifies that the kernel took
them, and refuses at its own `scratch-bound` setup step when it did not. The same
move narrows the Landlock grant under `/dev` from the directory to one rule per
bound device node, so the payload can no longer create entries beside the nodes
and grow the sandbox root through them. A version-5 helper handed a version-6
request would refuse it at `protocol-decode`, since the field vocabulary is
closed; a version-6 helper handed a version-5 request would find no bound to
mount at all, which is the disagreement the version number exists to state — the
Waking's envelope records the footprint as enforced, and a helper that mounted an
unbounded `/tmp` would make that record false.

The AppArmor profile needs no change for any of this. Its file rule already admits
the whole filesystem for the helper's own construction work, and a FIFO the engine
created is an ordinary path the helper opens for writing like any other; the
profile does not distinguish node kinds, and there is no new region of the
filesystem involved — the engine's own workspace was already reachable. The
version-6 mount options need none either: the profile grants `mount` and
`umount` unqualified, and `size=`/`nr_inodes=` are options on a mount it already
permits.

The home and `/etc` facilities then moved it to version 8 (version 7 is the
stop-control framing's own number, which wraps a request of the current
revision). What the payload gets changed again: every payload has a home at
`/home/giwri`, staged with `/tmp` from one scratch surface, and GIWRI writes its
own generated `/etc` from a fixed template the helper itself holds. A request
carries one new line, `name-service realization`, only when the Runtime chose
the realization's own name-service files; the template is the default and
crosses as nothing. A version-6 helper handed that line refuses it at
`protocol-decode`. The profile again needs no change: the staging
mount is a tmpfs, its two exposures are binds, and its detach is an `umount`,
all already permitted.

The disk-backed scratch surface then moved it to version 9 (2026-12-03). The
request no longer carries `scratch-bytes` and `scratch-entries`: it carries one
`scratch` line naming the per-Waking directory the engine created beneath its
state directory, and the helper binds that directory at its staging point
instead of mounting a bounded tmpfs. The bound moved to the engine's watchdog,
so the `scratch-bound` setup step is retired. A version-8 helper handed a
version-9 request would mount a bounded tmpfs where the engine is watching a
directory, which is the disagreement a version number states; the header says so
at the first line. The profile again needs no change: the staging mount is now a
bind of an ordinary path, which `mount` already permits, and the directory is
beneath the engine's own state directory, which the file rule already admits.

The consequence for anyone with the package installed is therefore concrete: a
`.deb`-installed helper built before either change speaks an older version than
the engine, so the packaged helper at `/usr/lib/giwri/giwri-sandbox-helper`
is refused rather than run. Because layer 2 is checked before layer 3, this
happens even on a machine whose build tree holds a perfectly current helper — the
same shadowing trap as above, now with a hard refusal rather than a warning as
its symptom, and the `sandbox_helper_shadowed` warning fires beside it naming both
paths.

The remedy is the ordinary one: rebuild and reinstall the package so the helper on
the packaged path matches the engine, or set `GIWRI_SANDBOX_HELPER` to the
development build for as long as the package is stale. Nothing needs to be
diagnosed by hand, and the refusal is never mistaken for a host misconfiguration:
`helper_protocol_mismatch` says the helper is the wrong one, not that the kernel
refused something.

## Operator commands

### Install

```sh
sudo apt install ./giwri_*_amd64.deb
```

The package's `postinst` loads the profile on configure, when AppArmor is
present and enabled:

```sh
apparmor_parser -r -T -W /etc/apparmor.d/giwri-sandbox-helper
```

Every external tool is guarded, so a host with no AppArmor installs quietly and
does nothing — which is correct, because such a host generally needs no profile.
A profile that cannot be loaded never fails the installation: `giwri` still
installs, and its probe refuses to run Wakings with a diagnosis naming the helper
it probed, which is a better report than a package that would not install.

Verify:

```sh
sudo aa-status | grep giwri
giwri invoke <ritual>          # a refusal here names the helper it probed
```

### Uninstall

```sh
sudo apt remove giwri     # prerm unloads the profile; the conffile is kept
sudo apt purge giwri      # also removes the conffile and the parser cache entry
```

The profile is unloaded in `prerm` rather than `postrm` because
`apparmor_parser -R` needs the profile file it is removing, and by `postrm` time
the conffile may already be gone. On an *upgrade* the profile is deliberately
left loaded and the incoming `postinst` replaces it, so confinement is never
dropped in the window between two versions.

### Remedy A — the sysctl, for development machines only

Where installing a package is the wrong shape — a contributor's checkout, a
throwaway container — the restriction can be lifted instead:

```sh
sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0     # not persistent
echo 'kernel.apparmor_restrict_unprivileged_userns=0' | sudo tee /etc/sysctl.d/60-giwri-userns.conf
```

This is a **host-wide** security relaxation affecting every process on the
machine in order to benefit one binary. It is reasonable for an ephemeral CI
runner image and wrong for a workstation or a shared build host. The profile
exists so that this is not the only option.

Hosts outside the Ubuntu family — Fedora, Arch, Debian without the Ubuntu patch —
generally permit unprivileged user namespaces and need neither remedy; check
`/proc/sys/user/max_user_namespaces > 0`.

### Reclaiming provider cache residency

Every Waking that resolves a Nix or OCI Runtime leaves realization content
behind on the host: a garbage-collection root holding a store output and its
whole closure, or a materialized root filesystem beneath the project's
engine-private cache. Both are deliberate — an unrooted realization is one the
host may collect out from under a running Waking — and neither is released on a
timer, by a daemon, or by any configuration key. An operator asks:

```sh
giwri reclaim runtime-cache plan --project /srv/project
giwri reclaim runtime-cache apply --project /srv/project --idle-days 30
```

`plan` reports and changes nothing. `apply` recomputes from scratch — whatever
an earlier plan printed is advisory, and content a Waking started using in
between stays — and releases what is left. Both take the project's exclusive
record registry, so neither runs while a Waking is executing in that project;
the refusal says so (`reclaim_registry_busy`) and does not retry.

Releasing a Nix root does not free disk by itself. It stops GIWRI asking the
host to keep that output, and the host's own collection reclaims the bytes on
its own schedule:

```sh
nix-store --gc --print-roots | grep /srv/project/.giwri   # before and after
nix-collect-garbage                                       # when the host chooses
```

Releasing an OCI materialization does free disk immediately, and leaves
`blobs/` untouched, so the next Waking rebuilds the tree from bytes already
verified locally rather than re-pulling them.

### Reclaiming unreachable local CAS objects

The separate object collector walks every admitted record and every typed CAS
reference, then traverses referenced trees. It never deletes records or
selects a current lineage; unknown record families, corrupt or missing values,
and incomplete local layouts make the operation refuse rather than guess.

```sh
giwri reclaim objects plan --project /srv/project
giwri reclaim objects apply --project /srv/project
```

`plan` is read-only and does not create absent project state. `apply` recomputes
the reachability walk under the exclusive project registry handle and removes
only its fresh candidate set. Its byte count is stored payload length, not
filesystem allocation or physical I/O. This is local residency collection,
not history deletion, retention policy, Interment, or Release.

**Choosing `--idle-days` per host.** The threshold is the operator's judgement
about how long an environment is likely to be wanted again, and the right answer
differs by what the host is:

| Host | Suggested | Why |
|---|---|---|
| Ephemeral CI runner | not worth running | the whole machine goes away; releasing first buys nothing |
| Persistent CI runner | 3–7 | environments churn with dependency updates, and a re-realization is a cache hit far more often than a rebuild |
| Shared build host | 7–14 | one project's roots hold store space another project's work needs, but a re-realization costs everyone |
| Developer workstation | 30–90 | disk is usually the cheaper resource, and re-realizing a large environment on a laptop is not |
| Air-gapped or slow-network host | as long as tolerable | a released reference may be unobtainable; the report's `reconstruction` column says which entries are digest-pinned and which are not |

**Two different risks live behind `reconstruction: reference`, and only one of
them is about the network.** A released entry whose authored reference is not
digest-pinned may be *unobtainable* when it is next wanted — the row above — and
it may also **re-realize to different content than before**, because a mutable
reference such as an OCI tag or an unlocked Nix input is a name for whatever it
resolves to *now*. That is not something reclamation introduces: a mutable
source resolving to a different realization on a later Waking is already
[`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md)'s
documented behaviour, and cache loss and executor migration already trigger it.
What an idle threshold changes is how often: it makes re-resolution a routine,
operator-scheduled event rather than an occasional one. The mitigation is the
one that document already gives — pin an immutable digest (`@sha256:…`) or lock
the Nix inputs — and the `reconstruction` column exists to say which entries
have taken it. Operators who need exact runtime constancy should pin first and
choose a threshold second.

`0` is refused. Releasing content the moment nothing is using it is automatic
reclamation, which is exactly what this surface exists not to perform.

An entry the report holds is telling you something. `waking_unreported` means a
Waking never recorded a terminal fact and a payload may still be running;
`no_record` means nothing in this project's history explains that entry, which
is worth looking at rather than working around; `evidence_undecodable` means a
durable record would not decode and the verb has correctly gone quiet until
somebody looks.

## Building the package

### Linux libc and Rust target policy

Supported GIWRI Linux packages use Rust's ordinary GNU targets and **glibc**.
This is a deliberate conservative compatibility choice, not merely the current
Cargo default. For the architectures GIWRI packages, the intended target shape
is therefore the corresponding `*-unknown-linux-gnu` target, for example
`x86_64-unknown-linux-gnu` or `aarch64-unknown-linux-gnu`.

The target triple selects the GNU ABI family; it does **not** by itself pin a
minimum glibc version. A dynamically linked binary may use symbols provided by
the userspace on which the package is built. The initial `.deb` binary-build
baseline is therefore explicit: **x86-64, `x86_64-unknown-linux-gnu`, built on an
Ubuntu 24.04 userspace.** GIWRI does not claim that such a package runs on an
older glibc userspace until that compatibility has been tested and promoted to a
supported floor. This is a binary-package build/compatibility baseline, not a
claim that GIWRI source builds or the Linux sandbox architecture are
Ubuntu-only; other GNU/Linux hosts remain valid targets when their required
kernel and integration contracts are satisfied.

GIWRI does not reject musl in principle, but musl is **not a supported packaging
target by default** and static-libc packaging is not itself sufficient reason to
adopt it. Moving a supported package away from glibc requires a concrete
deployment or operational benefit and GIWRI-specific evidence that the change is
acceptable. At minimum that evidence must cover:

- performance on representative GIWRI work such as CAS/hash/copy paths, tree
  traversal and materialization, Capture/Publish, and OCI realization;
- sandbox/helper behavior, process and credential semantics, Landlock and host
  integration;
- DNS/TLS and other libc-adjacent runtime behavior used by the engine/provider
  stack; and
- packaging/install conformance on the supported hosts.

Until such evidence establishes a reason to change, the boring battle-tested GNU
/glibc target is the supported Linux packaging baseline. Experimental musl builds
may exist for measurement, but they do not acquire support status or redefine the
packaging contract merely because they compile.

Packaging automation should name the GNU target explicitly rather than rely
forever on whatever native target a runner happens to use.

```sh
cargo build --release --workspace --target x86_64-unknown-linux-gnu
cargo deb -p giwri-cli --no-build --target x86_64-unknown-linux-gnu
```

`--no-build` is used because the workspace build above produces both binaries,
and cargo-deb's own build step would only produce the one belonging to the crate
it is packaging. `--target` is passed to both commands: the explicit triple puts
the binaries under `target/x86_64-unknown-linux-gnu/release/`, and cargo-deb
rewrites the `target/release/` asset paths declared in `crates/giwri-cli/Cargo.toml`
to that directory when it is given the same `--target`. Omitting it from either
command leaves the two looking in different places.

Package **construction** is ordinary unprivileged build work. It may run on
any machine that provides the declared build baseline, as long as the job does not install the resulting package, load kernel
policy, or modify host-wide security configuration. The runner choice for this
archive-construction step is operational, not part of GIWRI's execution
semantics.

### Construction runs on main and release refs, not on every change

The `package-deb` job builds the `.deb` for the refs below and publishes it to
a GitHub Release. Pull requests run the quality and coverage gates alone.

| Ref | Release | Replaced by |
|---|---|---|
| push to `main` | `continuous`, a prerelease | the next `main` build |
| push to `release/<line>` | `release-<line>`, marked latest | the next build of that line |
| `v<version>` tag | the tag's own | nothing: a published version is refused |

`continuous` is for trying what is on `main`. The `release/**` branches are the
ones intended for distribution, and a new line needs no workflow change. A
rolling release's tag moves to the revision its package was built from, and
rerunning an older build does not put an older package back.

To release a version, set `version` in `Cargo.toml` (and the desktop crate's
two), describe it under `## <version>` in `CHANGELOG.md`, merge that, and push
the tag `v<version>`. The section becomes the release's notes. A tag whose
package has another version, or that has no section, publishes nothing.

The job requires the quality, test and coverage gates to pass on the same
revision. A packaging defect therefore surfaces on `main`, one merge after the
change that introduced it. To package another ref, dispatch the workflow by
hand; that package is an Actions artifact kept for seven days.

Packages are release files because Actions artifacts share one storage quota
across every repository on the account, and a full quota fails their uploads.

### Privileged package validation requires a disposable clean host

Package installation and host-integration validation are different from package
construction. Installing the `.deb` executes maintainer scripts; validating the
AppArmor path/profile requires loading kernel policy; the development fallback
may deliberately change `kernel.apparmor_restrict_unprivileged_userns`. Those
operations **must run on a disposable clean host or VM, never on a persistent
self-hosted runner shared across jobs.** An ephemeral validation host is destroyed
after the job, so package-manager state, loaded policy, and sysctl changes cannot
leak into later work.

The clean-host validation should exercise the exact package produced by the
ordinary build step rather than rebuilding it under a second, privileged path.
That keeps binary construction reproducible and makes the privileged job a test
of installation and kernel integration only.

## What is still unvalidated

The profile has been statically validated as far as unprivileged tooling allows.
`apparmor_parser` parses it, compiles it, and emits **zero** diagnostics under
`--warn=all` — including `rule-not-enforced`, `rule-downgraded`, `override`,
`dangerous`, and `deprecated` — and the parse tree confirms the two exec rules
survive as distinct entries, with `ix` on the exact helper path and the stacked
`px` on `/**`. The parser does not require the attachment path to exist, so this
was validated against the real path rather than an adjusted copy.

None of that is evidence about the kernel. Static validation proves the policy is
well-formed and says what it was meant to say; it cannot prove that a confined
stage 1 can actually write `uid_map`, that stage 2 actually inherits the profile
across the re-exec, that its mounts actually succeed, or that the payload is
actually stacked into the stripped subprofile. Those are kernel behaviours and
require loading the profile as root on a clean host.

That validation remains the outstanding half of the `DEFERRED.md` entry
"Clean-host validation of the GIWRI AppArmor profile", and belongs to the fresh-VM
workflow.

Milestone 2.2 did not add to what is unvalidated here. Projecting a Runtime
realization is more bind mounts and more read-only remounts of the same kind the
profile already permits — it grants `mount` and `umount` unqualified rather than
enumerating targets — so no new rule was needed and none was added. A projected
bind the kernel refuses is reported at the same `bind` and `read-only-remount`
steps as every other mount in the root-building sequence, and classifies as
`mount_denied` identically. The separate `runtime-projection` step covers reading
the realization's own tree rather than mounting anything, so a failure there is a
realization problem rather than a host-policy one.

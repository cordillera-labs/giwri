# Payload identity mechanism spike report

**Date:** 2026-09-02
**Status:** Mechanism selected and encoded as permanent specimens; kernel measurement deferred to a profiled host

## Mechanism

Stage 2 constructs the private root as uid/gid `0:0` in its first user namespace.
After projection, scopes, facilities, `/proc`, pivot, Landlock, limits, and the
working directory are complete, it creates a nested user namespace, denies
`setgroups`, maps only `1000 0 1` for uid and gid, and clears inheritable,
ambient, effective, and permitted capabilities. The nested mapping turns
construction `0:0` into payload-visible `1000:1000`; writes through a writable
scope continue to reach the invoking outer uid/gid through the first map. No
subordinate-id range or account-database lookup is used.

## Measurements

The permanent kernel specimen encodes the required observations: `uid=1000
gid=1000`, owner-readable `0700`/`0600` secrets, zero `CapPrm`, `CapEff`,
`CapInh`, and `CapAmb`, a separately reported `CapBnd`, and host ownership
preserved for writable-scope output. Focused sandbox, executor, and CLI suites
passed on 2026-09-02. It has not been measured by this revision on either
available host because both refuse setup before payload execution.

The invoking account has supplementary groups. The new class-exclusivity
specimen makes a declared-scope file group-owned by one such group at mode
`0070` and requires the payload to be denied. It must be rerun on a helper path
with the packaged AppArmor construction grant before the residue claim is
treated as measured.

The local development helper fails closed during stage-1 construction because
this host enables `kernel.apparmor_restrict_unprivileged_userns=1`: the
namespace is created, AppArmor moves the caller into a capability-stripped
profile, and the identity-map write returns `EPERM`. That is the refusal
`kernel_isolation.rs` already knows how to diagnose, and every kernel specimen
skips on it. No available host both permits the unprivileged namespace and
confines the helper, so the corrected mechanism is unmeasured rather than
measured-and-failing; `DEFERRED.md` records the profiled-host measurement that
remains.

## The ordering finding

The first draft of the mechanism placed the identity boundary after `confine`,
so Landlock was already enforced when stage 2 tried to write
`/proc/self/setgroups`, `/proc/self/uid_map`, and `/proc/self/gid_map`. That
cannot work anywhere. The ruleset grants read beneath `/` and write only under
`/tmp`, `/dev`, and the writable scopes, and Landlock governs procfs like any
other filesystem, so every one of those write-opens is refused with `EACCES`.
Measured directly on this host, without needing a user namespace: a write-open
of `/proc/self/comm` succeeds before `restrict_self` and fails with
`PermissionDenied` after it, under exactly the ruleset the helper builds.

That is also the explanation for the one refusal observed at
`payload-setgroups-deny` on a host whose stage-1 construction succeeded. It was
read at the time as an AppArmor denial; it was this ordering.

The corrected order is: resource ceilings and the sandbox host name first, while
the construction namespace's authority is still held — `sethostname` needs
`CAP_SYS_ADMIN` over a UTS namespace that namespace owns; then the identity
boundary; then Landlock and the working directory, neither of which needs
authority the boundary gives up, and a Landlock ruleset applied as the payload
identity confines the payload exactly as one applied earlier would have.
`SetupStep::ALL` now states that order, and both adjacencies are documented as
laws where they are performed.

## Rejected alternatives

Mapping construction uid directly as a non-root payload identity would remove
the namespace-local authority required for mount construction and `pivot_root`.
Mirroring host supplementary groups would make host account topology part of
the sandbox identity and is outside V1. Retaining construction capabilities
would leave arbitrary payload code with authority the Runtime did not declare.

## Compatibility and policy observations

OCI `Config.User` remains non-adopted. The helper protocol is revision 4 so an
engine/helper pair cannot silently disagree about the payload-identity boundary.
The packaged AppArmor transition remains non-transitive: stage 2 retains the
construction profile while arbitrary payload code enters the stripped payload
profile.

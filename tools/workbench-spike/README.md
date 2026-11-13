# Workbench S0 — executable Linux mechanism probes

**Status: first spike implementation, not a production sandbox, not a GO decision.**

This directory implements a deliberately narrow first part of
[the S0 spike plan](../../agent-plans/2026-11-12-workbench-sandbox-mechanism-spike.md).
It collects host capability evidence without changing system policy, then runs
isolated *test fixtures* for selected mechanisms. It does **not** launch a GIWRI
Ritual, prove hostile-code confinement, create a Workbench session supervisor,
or supply a privileged Senashul adapter.

The probes are **Python 3.11+ standard library only**, independent of the Cargo
workspace and Tauri. Test rigs must be runnable on the target workstation and
a clean disposable VM, not only inside a development container.

## Commands

From the repository root, as the intended **unprivileged** user:

\`\`\`sh
python3 tools/workbench-spike/s0.py inventory --output /tmp/giwri-s0-inventory.json
python3 -m unittest discover -s tools/workbench-spike -p 'test_*.py' -v
python3 tools/workbench-spike/s0.py exercise --output /tmp/giwri-s0-exercise.json
\`\`\`

The first command is passive: no child workloads, kernel writes, mounts, or
service changes. The second uses mocks and temporary files to test the
collector's behavior; it is **not kernel conformance**. The third runs a
short-lived util-linux user/mount namespace probe, a **non-sandboxed** PTY child
with Ctrl-C and resize, and a reflink/ordinary-copy correctness specimen.
These use temporary directories and clean up their own children/files.

With an expressly delegated, writable cgroup v2 subtree, also run:

\`\`\`sh
python3 tools/workbench-spike/s0.py exercise \
  --active-cgroup \
  --output /tmp/giwri-s0-cgroup.json
\`\`\`

This additional test creates a uniquely named child **under the caller's own
current cgroup**, limits \`pids.max=1\`, migrates a blocked test child into it,
tries spawning another child, inspects \`pids.events\`, and reclaims the owned
cgroup. It **refuses to run as UID 0** and does not change parent cgroup limits.
It is opt-in because the writable/delegated hierarchy must be an explicit host
configuration decision. Do not run it against a production service cgroup.
Never run these commands under \`sudo\` to manufacture successful evidence.

## Scope and truthfulness

| Specimen | What it observes | What it does **not** establish |
| --- | --- | --- |
| Passive inventory | kernel, userns policy, visible LSM, self cgroup-v2 controllers and limits | kernel-enforced isolation / delegation capability |
| S0-01 | whether util-linux can start a marked payload in a new user/mount namespace; whether denial prevents payload | GIWRI's packaged AppArmor helper, pivot root, Landlock, fixed UID or all sandbox layers |
| S0-02 | PTY creation, resize and signal-driven child termination | resource-limited/isolated session, detached service ownership |
| S0-09 | immutable source retained when reflink works or copy fallback is used | tree-level consistent concurrent snapshot, CAS preservation, quota |
| S0-16 (opt-in) | can unprivileged caller create its **own** cgroup and enforce a child-process PID ceiling | CPU/memory/disk quotas, full descendant cleanup, Senashul operations, systemd setup |

The output intentionally uses \`observed\`, \`refused\`, \`not_available\`, or
\`fail\`; **never \`passed\` for the product**. A refusal can be valuable
negative evidence. \`fail\` means the mechanism probe's own assertion broke.
Exit code 0 indicates no probe assertion failure, **not** a qualified host.

Evidence contains configuration/installation information. \`--output\` writes a
private mode-\`0600\` JSON file (and refuses symlink output paths). Review and
redact host-specific details before sharing. No report is uploaded
automatically and no machine-specific example is committed here.

## Host coverage to finish

Run on at least the three host classes in the plan: actual workstation (A),
clean systemd-based VM with documented delegation (B), and deliberately denied
namespace/controller host (C). Record the command, exact configuration,
timestamps, all repetitions, and real errors. Do not treat container
observations as a substitute for unprivileged workstation success.

Remaining *unimplemented* spike cases include: an actual GIWRI sandbox-helper
setup probe and cross-session filesystem attacks; whole-descendant cgroup
containment, memory and CPU pressure, persistent directory bytes/inode quota;
consistent snapshot cuts while a writer is active; interruption/recovery
faults; preview relay and network authority; privileged Senashul adapter
comparisons; and the real Ritual integration specimen (S0-15). Each needs
specimens with their own cleanup and measured enforcement before any GO
decision. See the plan's full S0-01 through S0-20 matrix.

## Design constraints for later probes

- A PTY or a namespace existing is **not** evidence of an isolated Workbench.
- A cgroup limit that applies only to one process is **not** a session-wide
  resource guarantee. Validate descendants, cgroup membership, cleanup, and
  observations of actual limit enforcement.
- Snapshot correctness requires a quiescent, complete writer set or a
  filesystem mechanism proving an atomic cut. A bare reflink says nothing
  about a concurrent tree snapshot.
- Senashul is a *candidate* typed privileged-resource broker, not an existing
  GIWRI sandbox operation. No general privileged shell, arbitrary PID, unit,
  cgroup path or command surfaces are acceptable.
- The unprivileged host must refuse unavailable required mechanisms.
  The disposable Workbench sandbox must never see live CAS/registry authority.

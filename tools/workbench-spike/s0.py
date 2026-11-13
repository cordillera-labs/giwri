#!/usr/bin/env python3
"""S0 Linux Workbench mechanism evidence; not a security or product sandbox.

Pure standard-library probing. Only --exercise runs subprocesses or creates
throwaway private test files. --active-cgroup additionally tests a new *owned*
cgroup and is never implied by --exercise.
"""
from __future__ import annotations

import argparse
import datetime as dt
import errno
import fcntl
import hashlib
import json
import os
import pathlib
import pty
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
from typing import Any

CLONE = 0x40049409  # Linux FICLONE; ioctl clones file contents by CoW.
TIOCSWINSZ = 0x5414


def read(path: pathlib.Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8").strip()
    except (OSError, UnicodeError):
        return None


def cgroup_location() -> tuple[pathlib.Path | None, str | None]:
    """Get our cgroup v2 path; do not mistake a v1 mount for v2."""
    membership = read(pathlib.Path("/proc/self/cgroup"))
    if membership is None:
        return None, "no /proc/self/cgroup"
    relative = next((line[3:] for line in membership.splitlines() if line.startswith("0::/")), None)
    if relative is None:
        return None, "no unified cgroup v2 membership"
    mountinfo = read(pathlib.Path("/proc/self/mountinfo"))
    if mountinfo is None:
        return None, "no /proc/self/mountinfo"
    mounts = []
    for line in mountinfo.splitlines():
        left, sep, right = line.partition(" - ")
        if not sep:
            continue
        fields = right.split()
        if fields and fields[0] == "cgroup2":
            before = left.split()
            if len(before) >= 5:
                mounts.append((before[3], before[4]))
    for mount_root, mountpoint in sorted(mounts, key=lambda item: len(item[0]), reverse=True):
        if relative == mount_root:
            suffix = ""
        elif mount_root == "/":
            suffix = relative.lstrip("/")
        elif relative.startswith(mount_root.rstrip("/") + "/"):
            suffix = relative[len(mount_root):].lstrip("/")
        else:
            continue
        # Never use this path for unvalidated arbitrary writes. Active probes
        # may create only a unique child under this inspected hierarchy.
        return pathlib.Path(mountpoint) / suffix, None
    return None, "no matching visible cgroup2 mount"


def inventory() -> dict[str, Any]:
    cg, reason = cgroup_location()
    path = pathlib.Path
    return {
        "os": sys.platform,
        "kernel": os.uname().release if hasattr(os, "uname") else None,
        "python": sys.version.split()[0],
        "timestamp_utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "effective_uid": os.geteuid() if hasattr(os, "geteuid") else None,
        "userns_restriction": read(path("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")),
        "max_user_namespaces": read(path("/proc/sys/user/max_user_namespaces")),
        "unprivileged_userns_clone": read(path("/proc/sys/kernel/unprivileged_userns_clone")),
        "lsm": read(path("/sys/kernel/security/lsm")),
        "landlock_abi": None,  # Kernel syscall probe is a separate S0 specimen.
        "cgroup": {
            "self_path": str(cg) if cg is not None else None,
            "location_error": reason,
            "controllers": read(cg / "cgroup.controllers") if cg else None,
            "subtree_control": read(cg / "cgroup.subtree_control") if cg else None,
            "cpu_max": read(cg / "cpu.max") if cg else None,
            "memory_max": read(cg / "memory.max") if cg else None,
            "pids_max": read(cg / "pids.max") if cg else None,
            "cgroup_type": read(cg / "cgroup.type") if cg else None,
            "cgroup_events": read(cg / "cgroup.events") if cg else None,
        },
        "tools": {name: shutil.which(name) is not None for name in ("unshare", "systemctl", "getfattr", "setquota")},
    }


def result(identifier: str, status: str, **evidence: Any) -> dict[str, Any]:
    return {"case": identifier, "status": status, "evidence": evidence}


def namespace_probe() -> dict[str, Any]:
    tool = shutil.which("unshare")
    if not tool:
        return result("S0-01", "not_available", reason="util-linux unshare not installed")
    with tempfile.TemporaryDirectory(prefix="giwri-s0-ns-") as d:
        marker = pathlib.Path(d) / "payload_ran"
        argv = [tool, "--user", "--map-root-user", "--mount", "--fork", "--", "/bin/sh", "-c", 'printf ok > "$1"', "sh", str(marker)]
        try:
            proc = subprocess.run(argv, capture_output=True, timeout=8, check=False)
        except subprocess.TimeoutExpired:
            return result("S0-01", "fail", reason="namespace probe timed out")
        ran = marker.exists()
        stderr = proc.stderr.decode("utf-8", "replace")[-900:]
        if proc.returncode == 0 and ran:
            # This only verifies namespace creation with util-linux, NOT the
            # real packaged GIWRI helper or mount/LSM enforcement.
            return result("S0-01", "observed", user_mount_namespaces="available", payload_ran=True, mechanism="util-linux unshare")
        if proc.returncode != 0 and not ran:
            return result("S0-01", "refused", user_mount_namespaces="refused", payload_ran=False, exit_code=proc.returncode, stderr=stderr)
        return result("S0-01", "fail", payload_ran=ran, exit_code=proc.returncode, stderr=stderr)


def pty_probe() -> dict[str, Any]:
    """Exercise PTY control, resize, SIGINT, and child collection (no sandbox)."""
    pid, master = pty.fork()
    if pid == 0:
        os.execl(sys.executable, sys.executable, "-c", "import time; print('S0_READY', flush=True); time.sleep(30)")
    output = bytearray()
    status: int | None = None
    ready = False
    try:
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline and not ready:
            readable, _, _ = select.select([master], [], [], 0.2)
            if readable:
                try:
                    data = os.read(master, 4096)
                except OSError as error:
                    if error.errno == errno.EIO:
                        break
                    raise
                output.extend(data)
                ready = b"S0_READY" in output
        if not ready:
            return result("S0-02", "fail", reason="PTY child did not reach ready marker", output=output.decode("utf-8", "replace")[-300:])
        fcntl.ioctl(master, TIOCSWINSZ, struct.pack("HHHH", 37, 91, 0, 0))
        os.write(master, b"\x03")  # VINTR on an actual controlling PTY.
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            reaped, candidate = os.waitpid(pid, os.WNOHANG)
            if reaped:
                status = candidate
                break
            time.sleep(0.05)
        if status is None:
            return result("S0-02", "fail", reason="Ctrl-C did not terminate PTY child")
        signaled = os.WIFSIGNALED(status) and os.WTERMSIG(status) == signal.SIGINT
        # A Python process may translate SIGINT to KeyboardInterrupt exit 130.
        interrupted = signaled or (os.WIFEXITED(status) and os.WEXITSTATUS(status) in (1, 130))
        return result("S0-02", "observed" if interrupted else "fail", controlling_tty=True, resized_to=[37, 91], interrupt_observed=interrupted, wait_status=status)
    finally:
        try:
            os.close(master)
        except OSError:
            pass
        if status is None:
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            try:
                os.waitpid(pid, 0)
            except ChildProcessError:
                pass


def digest(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def cow_probe() -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="giwri-s0-cow-") as d:
        root = pathlib.Path(d)
        original = root / "original"
        reflink = root / "clone"
        fallback = root / "copy"
        original.write_bytes(b"S0 snapshot immutable input\n" * 128)
        before = digest(original)
        reflink_available = False
        clone_errno = None
        try:
            with original.open("rb") as src, reflink.open("wb") as dst:
                fcntl.ioctl(dst.fileno(), CLONE, src.fileno())
            reflink_available = True
        except OSError as error:
            clone_errno = error.errno
            shutil.copyfile(original, reflink)
        shutil.copyfile(original, fallback)
        equal = digest(reflink) == digest(fallback) == before
        reflink.write_bytes(b"new mutable descendant\n")
        preserved = digest(original) == before and digest(fallback) == before
        return result("S0-09", "observed" if equal and preserved else "fail", reflink_available=reflink_available, clone_errno=clone_errno, equal_initial_bytes=equal, immutable_source_unchanged=preserved, fallback="ordinary-copy")


def cgroup_probe_active() -> dict[str, Any]:
    """Explicit opt-in. Only create/remove our own cgroup under current v2 node."""
    parent, reason = cgroup_location()
    if parent is None:
        return result("S0-16", "not_available", reason=reason)
    if os.geteuid() == 0:
        return result("S0-16", "refused", reason="active cgroup experiment must be run as an unprivileged user")
    if "pids" not in (read(parent / "cgroup.controllers") or "").split():
        return result("S0-16", "not_available", reason="pids controller not offered at this level")
    if "pids" not in (read(parent / "cgroup.subtree_control") or "").split():
        return result("S0-16", "not_available", reason="pids controller is not delegated to child cgroups")
    import secrets
    child = parent / f"giwri-s0-{os.getpid()}-{secrets.token_hex(5)}"
    try:
        child.mkdir(mode=0o700)
    except OSError as error:
        return result("S0-16", "refused", action="create_child_cgroup", errno=error.errno, detail=str(error))
    worker: subprocess.Popen[str] | None = None
    r, w = os.pipe()
    outcome: dict[str, Any] = {"case": "S0-16", "status": "fail", "evidence": {}}
    try:
        (child / "pids.max").write_text("1\n", encoding="ascii")
        script = "import os,subprocess,sys; os.read(int(sys.argv[1]),1); " \
                 "exec('try:\\n subprocess.run([\"/bin/true\"], check=True)\\n print(\"UNBOUNDED\", flush=True)\\nexcept OSError as e:\\n print(\"REFUSED:%s\" % e.errno,flush=True)')"
        worker = subprocess.Popen([sys.executable, "-c", script, str(r)], pass_fds=(r,), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        (child / "cgroup.procs").write_text(f"{worker.pid}\n", encoding="ascii")
        assert read(child / "pids.current") == "1", "worker not accounted as one cgroup task"
        os.write(w, b"1")
        stdout, stderr = worker.communicate(timeout=5)
        events = read(child / "pids.events")
        blocked = "REFUSED:11" in stdout and "UNBOUNDED" not in stdout
        outcome = result("S0-16", "observed" if blocked else "fail", limit=1, blocked_fork=blocked, stdout=stdout.strip(), stderr=stderr.strip()[-250:], pids_events=events, worker_exit=worker.returncode)
    except (OSError, AssertionError, subprocess.TimeoutExpired) as error:
        outcome = result("S0-16", "refused" if isinstance(error, OSError) and error.errno in (errno.EPERM, errno.EACCES, errno.EROFS, errno.EBUSY) else "fail", reason=str(error))
    finally:
        os.close(r)
        os.close(w)
        if worker is not None and worker.poll() is None:
            worker.kill()
            worker.wait(timeout=5)
        # The cgroup is ours, and only ours: kill any unexpected child tasks
        # before removing it; NEVER write cgroup.kill for the parent cgroup.
        tasks = read(child / "cgroup.procs")
        if tasks and tasks.strip():
            try:
                (child / "cgroup.kill").write_text("1\n", encoding="ascii")
            except OSError as error:
                outcome = result("S0-16", "fail", reason="cannot safely kill remaining owned tasks", detail=str(error))
        try:
            child.rmdir()
        except OSError as error:
            outcome = result("S0-16", "fail", reason="owned cgroup was not reclaimed", detail=str(error))
    return outcome


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["inventory", "exercise"], help="inventory never starts workloads or writes kernel controls")
    parser.add_argument("--active-cgroup", action="store_true", help="exercise only: create/limit/kill an owned cgroup (explicit opt-in)")
    parser.add_argument("--output", type=pathlib.Path, help="write JSON report locally; never upload or assert a host qualification")
    args = parser.parse_args()
    if sys.platform != "linux":
        parser.error("Linux only; no portability claim")
    if args.active_cgroup and args.command != "exercise":
        parser.error("--active-cgroup requires exercise")
    evidence: dict[str, Any] = {"schema": "giwri-s0-spike-1", "scope": "mechanism_evidence_only", "inventory": inventory(), "cases": []}
    if args.command == "exercise":
        evidence["cases"] = [namespace_probe(), pty_probe(), cow_probe()]
        if args.active_cgroup:
            evidence["cases"].append(cgroup_probe_active())
    rendered = json.dumps(evidence, indent=2, sort_keys=True) + "\n"
    if args.output:
        # Host capability evidence may identify local installation details.
        # Refuse symlink targets and force private permissions on existing files.
        fd = os.open(args.output, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_NOFOLLOW, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as destination:
            os.fchmod(destination.fileno(), 0o600)
            destination.write(rendered)
    print(rendered, end="")
    # Do not treat unavailable/refused kernel facilities as a passed product
    # gate. Failure here is a broken *probe*, not a product qualification.
    return 1 if any(c["status"] == "fail" for c in evidence["cases"]) else 0


if __name__ == "__main__":
    raise SystemExit(main())

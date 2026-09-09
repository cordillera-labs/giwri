// The `nix` entry points into the short process lifecycle, named once.
//
// This file is not a module of anything. It is `include!`d by two crates that
// do not otherwise share a workspace, and it is the only place the set is
// written down:
//
// - `lints/giwri_lints/src/lib.rs` expands it into the match that
//   `raw_process_syscall_outside_threshold` uses to recognize a crossing, by
//   the definition-path string of the resolved callee.
// - `crates/giwri-threshold/src/process.rs` expands the same entries into
//   imports, in a test that exists only to be compiled.
//
// # Why two consumers rather than one
//
// The lint matches a path *as text*, and its ui fixtures resolve `nix` from
// the pinned nightly's sysroot rather than from the workspace's own pin — the
// two have already drifted, 0.30 against 0.31. So a `nix` upgrade that moved
// one of these definitions would stop the rule matching production code while
// every fixture went on passing, and nothing in the repository would say so.
//
// The second consumer is what closes that. It compiles the same entries as
// `use` items against the workspace's `nix`, so a definition that moved or was
// removed is a build failure in the ordinary test run, naming the path that
// moved. What it cannot catch is an *addition* — a lifecycle entry point `nix`
// grows that nobody adds here — and no mechanism can; that stays a reading.
//
// # The shape
//
// Each group is an identifier and each entry a path written out in `ident`
// segments rather than as a `path` fragment, because `stringify!` on a parsed
// path inserts spaces around `::` and the lint compares against a definition
// path that has none. A consumer defines `giwri_process_lifecycle_syscalls!`
// and takes what it needs: the lint uses the group name as the constant
// holding that group's guidance, and the witness ignores it.

giwri_process_lifecycle_syscalls! {
    // Signalling. A group kill cannot be told from any other signal by shape,
    // so `kill` is matched bluntly; `killpg` is a group signal by name.
    END_A_GROUP {
        nix::sys::signal::kill,
        nix::sys::signal::killpg,
    }
    // Asking. The non-reaping question the boundary crate wraps.
    ASK_WHETHER_A_CHILD_ENDED {
        nix::sys::wait::waitid,
    }
    // Collecting. Reaping is the step that makes an identifier reusable, which
    // is the whole of the hazard behind this rule.
    COLLECT_A_CHILD {
        nix::sys::wait::waitpid,
        nix::sys::wait::wait,
    }
    // Replacing this process's image: the same crossing
    // `command_started_outside_threshold` refuses as `CommandExt::exec`,
    // spelled through `nix`.
    REPLACE_THIS_IMAGE {
        nix::unistd::execv,
        nix::unistd::execve,
        nix::unistd::execvp,
        nix::unistd::execvpe,
        nix::unistd::fexecve,
        nix::unistd::execveat,
    }
}

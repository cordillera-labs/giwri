from pathlib import Path

src = Path("crates/giwri-cli/src")
stage = Path("/tmp/giwri-diff-stage")
def edit(path, old, new):
    file = Path(path)
    original = file.read_text()
    assert original.count(old) == 1, (path, old)
    file.write_text(original.replace(old, new))

(src / "diff_command").mkdir(exist_ok=True)
(src / "diff_command.rs").write_text((stage / "diff_command.rs").read_text() + "\n#[cfg(test)]\nmod tests;\n")
(src / "diff_command/text_diff.rs").write_text((stage / "text_diff.rs").read_text())
edit(src / "cli.rs",
     '/// depend on it). For `status`, `ritual`, `invoke`, `capture`, `publish`,',
     '/// depend on it). For `status`, `ritual`, `invoke`, `capture`, `diff`, `publish`,')
edit(src / "cli.rs", "    Capture,\n", """    Capture,
    /// Compare two retained trees and report changed paths and file contents.
    Diff {
        /// Baseline tree, as a bare 64-hex tree id or a canonical tree digest.
        before: String,
        /// Comparison tree, as a bare 64-hex tree id or a canonical tree digest.
        after: String,
    },
""")
edit(src / "cli.rs", '            Command::Capture => "capture".to_owned(),',
     '            Command::Capture => "capture".to_owned(),\n            Command::Diff { .. } => "diff".to_owned(),')
edit(src / "lib.rs", "mod capture_warning_report;", "mod capture_warning_report;\nmod diff_command;")
edit(src / "lib.rs", "//! - `giwri store stats`", """//! - `giwri diff <before> <after>` — compare two retained tree IDs, including
//!   Captures, and report changed paths with bounded file and symlink detail.
//! - `giwri store stats`""")
edit(src / "lib.rs", '//! state or report project state — `status`, `invoke`, `capture`, `publish`,',
     '//! state or report project state — `status`, `invoke`, `capture`, `diff`, `publish`,')
edit(src / "execute.rs", "        Command::Capture => return dispatch_capture(&cli, out, err),",
     """        Command::Capture => return dispatch_capture(&cli, out, err),
        Command::Diff { before, after } => {
            return dispatch_diff(&cli, before, after, out, err);
        }""")
edit(src / "execute.rs", """/// Inspects the current local CAS inventory without opening or creating any
/// other engine state.
fn dispatch_store_stats(""", """fn dispatch_diff(
    cli: &Cli,
    before: &str,
    after: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let rendered = crate::project_resolution::resolve_anchored_project(cli.project.as_deref())
        .and_then(|anchored| crate::diff_command::run_anchored(cli.json, &anchored, before, after));
    report_rendered(rendered, cli.json, out, err)
}

/// Inspects the current local CAS inventory without opening or creating any
/// other engine state.
fn dispatch_store_stats(""")
edit(src / "exec_error.rs", """    /// A `publish` operand — the positional `<content-ref>` or the `--base`
    /// flag — is neither a bare 64-hex content id nor a canonical digest.
    ///
    /// Both operands are parsed by the same closure, and a message that always
    /// named `<content-ref>` was the closure's own shape leaking into the
    /// answer: a reader who typed a bad `--base` would be told the wrong
    /// argument was at fault. `operand` is the flag name as the operator wrote
    /// it, so the message names what they actually got wrong.""",
     """    /// A content reference operand is neither a bare 64-hex content id nor
    /// a canonical digest.""")
edit(src / "exec_error.rs", '        /// `"<content-ref>"` or `"--base"`.\n',
     '        /// The argument or flag name as the operator sees it.\n')
edit("README.md", "## Design laws", (stage / "README-section").read_text() + "## Design laws")

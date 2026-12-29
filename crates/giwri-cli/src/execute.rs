//! Ties argument parsing to the command library functions and decides exit
//! codes and where output goes.
//!
//! Success: exit 0, a human-readable report on stdout, or with `--json` a
//! [`MachineEnvelope`] payload on stdout. Failure: exit nonzero, the located
//! error message on stderr, or with `--json` a [`MachineErrorEnvelope`] on
//! stdout carrying a stable machine code. That `--json` envelope contract
//! covers command *execution* errors only; a usage/argument-parse failure —
//! clap rejecting the invocation, [`run`] rejecting a non-UTF-8 argument
//! before clap ever sees it, or the one Ritual document being named neither
//! or both ways — is always an exit-2 stderr diagnostic, `--json` or not,
//! matching how clap itself reports a bad flag.
//!
//! `giwri ritual verify` and bare `giwri status` are the report commands whose
//! *answer* can fail them. An audit that walks a broken store has done its
//! job; a classification that finds unmapped roots under `refuse` has too.
//! Each full report goes to stdout in either mode, in the ordinary success
//! envelope under `--json`, and the exit code alone carries the verdict:
//! `verify` returns 1 for store problems, `status` for unmapped roots under
//! the effective `refuse` policy. Every other command's exit-1 failure is an
//! error envelope as described above.
//!
//! A `--project` configuration can also be valid and still carry a Capture
//! boundary entry that has no effect. That is a warning, never a failure:
//! those authored warnings do not affect the identity or independently fail
//! the command. Human mode prints a `warning:` line per inert entry on stderr
//! ahead of the report, and `--json` carries them in the envelope's `warnings`
//! array — the *error* envelope's as much as the success envelope's — so a
//! warning about the invocation stays visible however the command turns out.

// The rendering convention this module owns: reports and diagnostics written
// to stdout/stderr tolerate a closed pipe — `giwri ... | head` must not turn a
// completed command into a failure — so their write results are deliberately
// discarded.
#![cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]

use crate::capture_warning_report::{capture_warnings, warning_line};
use crate::cli::{Cli, Command, LocalObjectsForm, StoreCommand, WhyTarget};
use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::document_loading::load_project;
use crate::error_code;
use crate::ritual_command;
use crate::validate_command::{summary_line, validate_payload};
use clap::Parser;
use giwri_protocol::{
    MachineEnvelope, MachineError, MachineErrorEnvelope, MachineWarning, ProjectContext,
};
use serde::Serialize;
use std::ffi::OsString;
use std::fmt::Write as FmtWrite;
use std::io::{BufRead, IsTerminal as _, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

thread_local! {
    static PROJECT_CONTEXT: std::cell::RefCell<Option<ProjectContext>> = const { std::cell::RefCell::new(None) };
    static PRESENTATION: std::cell::Cell<PresentationPolicy> = const { std::cell::Cell::new(PresentationPolicy::PLAIN) };
}

struct ClearProjectContext;

impl Drop for ClearProjectContext {
    fn drop(&mut self) {
        PROJECT_CONTEXT.with(|context| *context.borrow_mut() = None);
    }
}

/// What the terminal in front of a human report can show.
#[derive(Clone, Copy)]
pub(crate) struct PresentationPolicy {
    color: bool,
    unicode: bool,
}

#[derive(Clone, Copy)]
#[allow(clippy::struct_excessive_bools)] // These are independent terminal capabilities and opt-outs.
struct TerminalCapabilities {
    interactive: bool,
    no_color: bool,
    term_dumb: bool,
    utf8: bool,
}

impl PresentationPolicy {
    pub(crate) const PLAIN: Self = Self::styled(false, false);

    pub(crate) const fn styled(color: bool, unicode: bool) -> Self {
        Self { color, unicode }
    }

    /// `text` in `color`, or as it is where color is off.
    pub(crate) fn paint(self, color: &str, text: &str) -> String {
        if self.color {
            format!("{color}{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    /// The spelling of one symbol this terminal can show.
    pub(crate) const fn symbol<'a>(self, unicode: &'a str, ascii: &'a str) -> &'a str {
        if self.unicode { unicode } else { ascii }
    }

    fn process_stdout() -> Self {
        Self::from_environment(std::io::stdout().is_terminal(), &|name| {
            std::env::var_os(name)
        })
    }

    /// The policy `variable` describes, looked up by name so that a test can
    /// state an environment instead of inheriting its host's.
    fn from_environment(interactive: bool, variable: &dyn Fn(&str) -> Option<OsString>) -> Self {
        Self::for_terminal(TerminalCapabilities {
            interactive,
            no_color: variable("NO_COLOR").is_some(),
            term_dumb: !variable("TERM").is_some_and(|term| !term.is_empty() && term != "dumb"),
            utf8: ["LC_ALL", "LC_CTYPE", "LANG"]
                .into_iter()
                .filter_map(variable)
                .map(|value| value.to_string_lossy().to_ascii_lowercase())
                .any(|value| value.contains("utf-8") || value.contains("utf8")),
        })
    }

    const fn for_terminal(capabilities: TerminalCapabilities) -> Self {
        Self::styled(
            capabilities.interactive && !capabilities.no_color && !capabilities.term_dumb,
            capabilities.interactive && !capabilities.term_dumb && capabilities.utf8,
        )
    }
}

fn present_human(text: &str) -> String {
    let project_label = project_context().map_or_else(String::new, |project| {
        format!("Project: {} ({})\n", project.root, project.resolution)
    });
    restyle(&format!("{project_label}{text}"))
}

/// Styles a human report's lines by their words.
fn restyle(text: &str) -> String {
    let policy = PRESENTATION.with(std::cell::Cell::get);
    if !policy.color && !policy.unicode {
        return text.to_owned();
    }
    let mut rendered = String::with_capacity(text.len() + 64);
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        let marker = if trimmed.starts_with("Health:") && trimmed.contains("refusals") {
            Some(("✓ ", "[ok] ", "\x1b[32m"))
        } else if trimmed.starts_with("error:")
            || trimmed.starts_with("refused:")
            || trimmed.contains("execution_failed")
            || [
                "ritual failed: ",
                "ritual partly succeeded: ",
                "ritual finished: ",
            ]
            .iter()
            .any(|verdict| trimmed.contains(verdict))
        {
            Some(("× ", "[x] ", "\x1b[31m"))
        } else if trimmed.starts_with("warning:")
            || trimmed.contains("mismatch")
            || trimmed.contains("unmapped")
        {
            Some(("! ", "[!] ", "\x1b[33m"))
        } else if trimmed.ends_with(':') && !trimmed.is_empty() {
            Some(("", "", "\x1b[1m"))
        } else {
            None
        };
        let identifier_line = [
            "GraphInstance:",
            "graph_instance:",
            "activation:",
            "waking:",
            "ritual_revision:",
            "grimoire:",
            "bloodline:",
            "execution_continuation:",
        ]
        .iter()
        .any(|family| trimmed.contains(family));
        let style = marker
            .map(|(unicode, ascii, color)| (if policy.unicode { unicode } else { ascii }, color))
            .or(identifier_line.then_some(("", "\x1b[36m")));
        if let Some((prefix, color)) = style {
            if policy.color {
                rendered.push_str(color);
            }
            rendered.push_str(prefix);
            let (line_body, newline) = line
                .strip_suffix('\n')
                .map_or((line, ""), |body| (body, "\n"));
            rendered.push_str(line_body);
            if policy.color {
                rendered.push_str("\x1b[0m");
            }
            rendered.push_str(newline);
        } else {
            rendered.push_str(line);
        }
    }
    rendered
}

/// One recorded run's tree, then the run and the project it was read from.
///
/// Its marks and colors are chosen where each fact is known, so it never
/// passes through [`present_human`], which has only the finished words.
pub(crate) fn present_run(
    topology: &giwri_protocol::StaticTopology,
    overlay: &giwri_protocol::RuntimeOverlay,
) -> String {
    let policy = PRESENTATION.with(std::cell::Cell::get);
    let mut source = overlay.graph_instance.clone();
    if let Some(project) = project_context() {
        let _ = write!(source, "\n{} ({})", project.root, project.resolution);
    }
    let look = crate::run_tree::where_to_look(overlay)
        .map(|command| format!("\n\nSee what it produced with `{command}`"))
        .unwrap_or_default();
    format!(
        "{}{look}\n\n{}",
        crate::run_tree::render(topology, overlay, policy),
        policy.paint("\x1b[2m", &source)
    )
}

/// The human line of each run `runs` lists, read from one history for the
/// whole list. See [`crate::why_execution_command::listed_runs`].
fn run_lines(
    anchored: &giwri_engine::ProjectAnchor,
    runs: &[crate::project_overview::RunSummary],
) -> Vec<String> {
    let ids: Vec<&str> = runs.iter().map(|run| run.id.as_str()).collect();
    let policy = PRESENTATION.with(std::cell::Cell::get);
    crate::why_execution_command::listed_runs(anchored, &ids, policy)
}

pub(crate) fn set_project_context(root: &Path, explicit: bool) {
    PROJECT_CONTEXT.with(|context| {
        *context.borrow_mut() = Some(ProjectContext {
            root: root.to_string_lossy().into_owned(),
            resolution: if explicit { "explicit" } else { "discovered" }.to_owned(),
        });
    });
}

pub(crate) fn with_project_context<T>(
    root: &Path,
    explicit: bool,
    action: impl FnOnce() -> T,
) -> T {
    struct RestoreProjectContext(Option<ProjectContext>);

    impl Drop for RestoreProjectContext {
        fn drop(&mut self) {
            PROJECT_CONTEXT.with(|context| {
                *context.borrow_mut() = self.0.take();
            });
        }
    }

    let previous = PROJECT_CONTEXT.with(|context| {
        context.replace(Some(ProjectContext {
            root: root.to_string_lossy().into_owned(),
            resolution: if explicit { "explicit" } else { "discovered" }.to_owned(),
        }))
    });
    let _restore = RestoreProjectContext(previous);
    action()
}

fn project_context() -> Option<ProjectContext> {
    PROJECT_CONTEXT.with(|context| context.borrow().clone())
}

const EXIT_SUCCESS: u8 = 0;
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;
/// `check --strict` over an accepted Ritual with an unacknowledged report.
const EXIT_UNACKNOWLEDGED: u8 = 3;
/// `invoke --strict` or `resume --strict` of a run whose every end succeeded
/// and in which something went wrong.
const EXIT_ONLY_FINISHED: u8 = 3;

/// Parses the real process arguments and runs the resulting command against
/// the real process stdout and stderr.
///
/// This is the only call `main` makes: every other line of behavior lives in
/// [`execute`], which is unit-testable without touching real process I/O.
/// GIWRI paths and names are UTF-8 (the authored surface requires Unicode
/// NFC throughout), but the *shell* can still hand this process an
/// arbitrary non-UTF-8 byte string as an argument. Rather than assume that
/// never happens — `String::from_utf8` on such a byte string panics — a
/// non-UTF-8 argument is rejected gracefully here, before [`execute`] or
/// clap ever sees it: a located message on stderr and exit 2, the same
/// usage-error shape clap itself uses for a bad flag.
#[must_use = "the exit code is the process's outcome"]
pub fn run() -> ExitCode {
    run_os(
        std::env::args_os(),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
}

/// Converts OS-level process arguments to UTF-8, or runs the resulting
/// command; the thin, unit-testable seam beneath [`run`].
///
/// Splitting this out of [`run`] is what makes the non-UTF-8 rejection path
/// reachable from a test: [`run`] itself can only ever observe this test
/// binary's own real, UTF-8 arguments, but [`run_os`] accepts any
/// `OsString` iterator, including one built from arbitrary bytes.
fn run_os(
    args_os: impl Iterator<Item = OsString>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    PRESENTATION.with(|policy| policy.set(PresentationPolicy::process_stdout()));
    match convert_argv(args_os) {
        Ok(owned) => {
            let args: Vec<&str> = owned.iter().map(String::as_str).collect();
            execute_with_policy(&args, out, err)
        }
        Err(error) => {
            let _ = writeln!(err, "{error}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}

/// Converts every OS-level argument to UTF-8, or names the first one that
/// is not, located by its position in argv.
///
/// Since we can't know whether `--json` was requested when the very byte
/// that would tell us might be the broken one, this never produces a
/// `--json` envelope: the caller always reports it as a plain stderr
/// diagnostic, matching a clap usage error.
fn convert_argv(args_os: impl Iterator<Item = OsString>) -> Result<Vec<String>, CliError> {
    args_os
        .enumerate()
        .map(|(index, arg)| {
            arg.into_string()
                .map_err(|_| CliError::new(format!("argv[{index}]"), CliErrorKind::NonUtf8Argument))
        })
        .collect()
}

/// Parses `args` and runs the resulting command, writing to `out` and `err`
/// instead of the real process streams.
///
/// `args` is a plain string slice and `out`/`err` are trait objects, rather
/// than generic parameters, so that every caller — the real process
/// arguments and streams in [`run`], and the in-memory argument lists and
/// buffers this crate's own tests use — shares exactly one monomorphization
/// of every function below. A generic parameter here would give every
/// distinctly-shaped call site (every different argument-list length, in
/// particular) its own separate instantiation, most of which only a fraction
/// of this crate's tests could ever reach.
pub fn execute(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    PRESENTATION.with(|policy| policy.set(PresentationPolicy::PLAIN));
    execute_with_policy(args, out, err)
}

fn execute_with_policy(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    PROJECT_CONTEXT.with(|context| *context.borrow_mut() = None);
    let _clear_project_context = ClearProjectContext;
    let cli = match Cli::try_parse_from(args.iter().copied()) {
        Ok(cli) => cli,
        Err(parse_error) => return report_parse_error(&parse_error, out, err),
    };

    // `ritual` subcommands take one plain positional path and read the
    // `--project` flag as a store root rather than a `giwri.toml` file, so
    // they are handled entirely on their own here. Project reports and
    // execution verbs also return here; the remaining document subcommands
    // share one `FileArgs` and are narrowed to a [`DocumentCommand`], so
    // nothing downstream of this match ever has to consider `Ritual` again.
    let (file, document_command) = match &cli.command {
        Command::Ritual { action } => return dispatch_ritual(&cli, action, out, err),
        Command::Awaken { .. } => return dispatch_invoke_command(&cli, out, err),
        Command::Resume {
            continuation,
            max_in_flight,
            secret,
            retain_scratch_on_limit,
            strict: _,
        } => {
            return dispatch_resume(
                &cli,
                continuation,
                *max_in_flight,
                secret,
                *retain_scratch_on_limit,
                out,
                err,
            );
        }
        Command::Report {
            graph_instance,
            latest,
            verbose,
        } => {
            return dispatch_report(&cli, graph_instance.as_deref(), *latest, *verbose, out, err);
        }
        Command::Show(asked) => return dispatch_show(&cli, asked, out, err),
        Command::Init { grant_existing } => {
            return dispatch_init(&cli, *grant_existing, out, err);
        }
        Command::Status => {
            return dispatch_status(
                &cli,
                &crate::local_config::LocalConfigSearch::of_this_process(),
                out,
                err,
            );
        }
        Command::Capture { action } => match action {
            Some(crate::cli::CaptureCommand::Status) => {
                return dispatch_capture_status(
                    &cli,
                    &crate::local_config::LocalConfigSearch::of_this_process(),
                    out,
                    err,
                );
            }
            None => return dispatch_capture(&cli, out, err),
        },
        Command::List { target } => return dispatch_list(&cli, *target, out, err),
        Command::Diff { before, after } => {
            return dispatch_diff(&cli, before, after, out, err);
        }
        Command::Publish {
            content_ref,
            to,
            mode,
            base,
        } => {
            return dispatch_publish(&cli, content_ref, to, *mode, base.as_deref(), out, err);
        }
        Command::Reclaim {
            target: crate::cli::ReclaimTarget::RuntimeCache { form },
        } => return dispatch_reclaim(&cli, form, out, err),
        Command::Reclaim {
            target: crate::cli::ReclaimTarget::Objects { form },
        } => return dispatch_reclaim_objects(&cli, *form, out, err),
        Command::Store {
            action: StoreCommand::Stats,
        } => return dispatch_store_stats(&cli, out, err),
        Command::Cache { action } => return dispatch_cache(&cli, action, out, err),
        Command::Validate { file } => (file, DocumentCommand::Validate),
        Command::Graph { file, summon } => match file.record_id() {
            Some(recorded) => {
                return dispatch_overlay_or_refuse(&cli, recorded, summon.as_ref(), out, err);
            }
            None => (file, DocumentCommand::Graph(summon.clone())),
        },
        Command::Check { file, strict } => (file, DocumentCommand::Check { strict: *strict }),
        // Every `why` question names no Ritual document and reads
        // `--project` as the project root the engine substrate lives beneath,
        // exactly as `invoke`/`capture`/`publish` do.
        Command::Why { question } => return dispatch_why(&cli, question, out, err),
    };

    dispatch_document_command(&cli, file, &document_command, out, err)
}

fn dispatch_invoke_command(cli: &Cli, out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let Command::Awaken {
        path,
        entry,
        argument,
        max_in_flight,
        unsandboxed,
        retain_scratch_on_limit,
        secret,
        history_revision,
        unlinked,
        strict,
    } = &cli.command
    else {
        unreachable!("invoke dispatch is selected only for the invoke command")
    };
    let Some(path) = path else {
        if !entry.is_empty()
            || !argument.is_empty()
            || *max_in_flight != 2
            || *unsandboxed
            || *retain_scratch_on_limit
            || !secret.is_empty()
            || history_revision.is_some()
            || *unlinked
            || *strict
        {
            let _ = writeln!(
                err,
                "error: invoke options that configure execution require a Ritual path"
            );
            return ExitCode::from(EXIT_USAGE);
        }
        return dispatch_list(cli, crate::cli::ListTarget::Rituals, out, err);
    };
    dispatch_awaken(
        cli,
        path,
        entry,
        argument,
        *max_in_flight,
        *unsandboxed,
        *retain_scratch_on_limit,
        secret,
        history_revision.as_deref(),
        *unlinked,
        out,
        err,
    )
}
/// Resolves one document argument and runs the narrowed static command.
fn dispatch_document_command(
    cli: &Cli,
    file: &crate::document_loading::FileArgs,
    command: &DocumentCommand,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let path = match file.resolve() {
        Ok(path) => path,
        Err(usage_error) => {
            let _ = writeln!(err, "{usage_error}");
            return ExitCode::from(EXIT_USAGE);
        }
    };

    let mut warnings = Vec::new();
    let mut config = None;
    if let Some(project_path) = &cli.project {
        match load_project(project_path) {
            Ok(loaded) => {
                warnings = capture_warnings(&loaded);
                config = Some(loaded);
            }
            Err(error) => return report_error(&error, cli.json, Vec::new(), out, err),
        }
        if !cli.json {
            for warning in &warnings {
                let _ = writeln!(err, "{}", warning_line(warning));
            }
        }
    }
    // `--project` names the `giwri.toml` here, so the project is its
    // directory: a parent's fills are resolved against its bindings.
    let root = cli.project.as_deref().map(|manifest| {
        let parent = manifest
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        parent.unwrap_or(Path::new("."))
    });
    let project = root
        .zip(config.as_ref())
        .map(|(root, config)| crate::document_loading::LiveProject { root, config });
    let hint = match (command, &project) {
        (DocumentCommand::Check { .. }, Some(project)) => {
            crate::history_association::untracked_hint(project.root, &path, project.config)
        }
        _ => None,
    };
    if let Some(hint) = hint {
        if !cli.json {
            let _ = writeln!(err, "{}", warning_line(&hint));
        }
        warnings.push(hint);
    }

    match run_command(command, cli.json, &path, project, warnings.clone()) {
        Ok((report, sound)) => {
            let _ = writeln!(out, "{report}");
            ExitCode::from(if sound {
                EXIT_SUCCESS
            } else {
                EXIT_UNACKNOWLEDGED
            })
        }
        Err(error) => report_error(&error, cli.json, warnings, out, err),
    }
}

/// The document-analysis subcommands, narrowed away from
/// [`Command::Ritual`] the moment it has been handled and returned from —
/// downstream code that only ever runs once we already know it is not
/// `Ritual` should not have to match it again.
enum DocumentCommand {
    Validate,
    /// With `--summon`, one Summon's neighbourhood.
    Graph(Option<String>),
    Check {
        strict: bool,
    },
}

/// Whether an execution command was given `--strict`.
const fn strict(cli: &Cli) -> bool {
    matches!(
        cli.command,
        Command::Awaken { strict: true, .. } | Command::Resume { strict: true, .. }
    )
}

/// Executes a Ritual and reports it.
#[expect(
    clippy::too_many_arguments,
    reason = "this is the `invoke` invocation itself: the project root, the document, the \
              selected entries, both output modes, and the two streams it writes to. \
              Grouping them behind a struct would only give the same argument list \
              another name."
)]
fn report_awaken(
    cli: &Cli,
    anchored: &giwri_engine::ProjectAnchor,
    path: &Path,
    entry: &[String],
    argument: &[String],
    max_in_flight: u8,
    unsandboxed: bool,
    retain_scratch_on_limit: bool,
    secret: &[String],
    association_request: crate::history_association::AssociationRequest,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let mut warnings = Vec::new();
    // For the execution surface `--project` is the project root, not a
    // configuration file — and a root only reaches here after resolution by its
    // `giwri.toml` marker, so that file is read unconditionally, and one that
    // will not load fails the invocation exactly as `capture` refuses it,
    // before any execution begins.
    //
    // That read is not repeated here. [`crate::awaken_command::run`] takes it
    // as its first act, keeps the parsed configuration, and hands it to
    // admission, so the invocation runs on one reading of one file: a
    // pre-flight here would be a second read of a file that can change between
    // the two, and would leave admission free to run under an authority nobody
    // checked. It also owns the authored-narrowing warnings, seeded from that
    // same reading before anything can fail, so each is reported exactly once
    // and none is lost to a failure earlier than admission.
    let mut choose = |question: &crate::history_association::AssociationQuestion| {
        prompt_history_association(question, err)
    };
    let result = crate::awaken_command::run_anchored_with_association_and_pool(
        anchored,
        path,
        entry,
        argument,
        unsandboxed,
        secret,
        usize::from(max_in_flight),
        retain_scratch_on_limit,
        association_request,
        &mut choose,
        &mut warnings,
    );
    render_awaken_result(cli.json, strict(cli), result, warnings, out, err)
}

/// Runs one `ritual` operation against the definition-revision store and
/// reports it.
///
/// Its report can fail the invocation without being an error: `ritual verify`
/// audits a store, and what it found is the answer rather than a failure to
/// produce one.
fn dispatch_ritual(
    cli: &Cli,
    action: &crate::cli::RitualCommand,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let project_root = match crate::project_resolution::resolve_project(cli.project.as_deref()) {
        Ok(root) => root,
        Err(error) => return report_error(&error, cli.json, Vec::new(), out, err),
    };
    set_project_context(&project_root, cli.project.is_some());
    match ritual_command::run_resolved(cli.json, &project_root, action) {
        Ok(report) => {
            let _ = writeln!(out, "{}", report.rendered);
            ExitCode::from(if report.sound {
                EXIT_SUCCESS
            } else {
                EXIT_FAILURE
            })
        }
        Err(error) => report_error(&error, cli.json, Vec::new(), out, err),
    }
}

/// Establishes a project root, which is the one command whose `--project` is
/// the directory to create rather than one that must already exist.
fn dispatch_init(
    cli: &Cli,
    grant_existing: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let project_root = cli.project.clone().unwrap_or(PathBuf::from("."));
    report_rendered(
        crate::init_command::run(cli.json, &project_root, grant_existing),
        cli.json,
        out,
        err,
    )
}

/// Preserves the mutable project root and reports it.
fn dispatch_capture(cli: &Cli, out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    // The project is resolved *and held* once, here, and the anchor is what
    // every stage below receives. See
    // [`crate::project_resolution::resolve_anchored_project`].
    match resolved_project(cli, out, err) {
        Ok(anchored) => report_capture(cli.json, &anchored, out, err),
        Err(code) => code,
    }
}

///
/// Reports the project's Capture classification without opening its store.
fn dispatch_status(
    cli: &Cli,
    local_search: &crate::local_config::LocalConfigSearch,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    // One refusal path for both stages: a classification that could not be
    // made and an overview that could not be assembled are reported alike.
    let overview = match project_and_local_config(cli, local_search, out, err) {
        Ok((anchored, local)) => crate::status_command::run_anchored(false, &anchored, &local)
            .and_then(|(capture, sound)| {
                crate::project_overview::overview(anchored.path(), capture)
                    .map(|payload| (payload, sound))
            })
            .map(|(payload, sound)| {
                let lines = if cli.json {
                    Vec::new()
                } else {
                    run_lines(&anchored, &payload.recent_runs)
                        .into_iter()
                        .map(|line| format!("  {line}"))
                        .collect()
                };
                (payload, sound, lines)
            }),
        Err(reported) => return reported,
    };
    match overview {
        Ok((payload, sound, lines)) => {
            let rendered = render_success_with_runs(
                cli.json,
                payload,
                |payload| {
                    let mut report = String::new();
                    report.push_str(if sound {
                        "Health: no Capture boundary refusals\n"
                    } else {
                        "Health: Capture boundary has unmapped paths under refuse policy\n"
                    });
                    report.push_str("Recent runs (use `giwri report <graph-instance>`):\n");
                    if payload.recent_runs.is_empty() {
                        report.push_str("  none recorded\n");
                    }
                    report
                },
                &lines,
                |payload| {
                    let mut report = String::new();
                    if let Some(note) = &payload.run_history_note {
                        let _ = writeln!(report, "Run history unavailable: {note}");
                    }
                    report.push_str("Ritual documents:\n");
                    if payload.rituals.is_empty() {
                        report.push_str("  none found\n");
                    }
                    for ritual in &payload.rituals {
                        let _ = writeln!(report, "  {ritual}");
                    }
                    report.push_str("Capture mapping: `giwri capture status`\n");
                    report
                },
            );
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(if sound { EXIT_SUCCESS } else { EXIT_FAILURE })
        }
        Err(error) => report_error(&error, cli.json, Vec::new(), out, err),
    }
}

// clone-accepted: Capture status and Publish share a small report-plus-verdict
// branch, but they cross different boundaries and deserve separate command
// paths rather than a generic result renderer.
fn dispatch_capture_status(
    cli: &Cli,
    local_search: &crate::local_config::LocalConfigSearch,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let (anchored, local) = match project_and_local_config(cli, local_search, out, err) {
        Ok(read) => read,
        Err(reported) => return reported,
    };
    match crate::status_command::run_anchored(cli.json, &anchored, &local) {
        Ok((rendered, sound)) => {
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(if sound { EXIT_SUCCESS } else { EXIT_FAILURE })
        }
        Err(error) => report_error(&error, cli.json, Vec::new(), out, err),
    }
}

fn dispatch_list(
    cli: &Cli,
    target: crate::cli::ListTarget,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let anchored = match resolved_project(cli, out, err) {
        Ok(root) => root,
        Err(code) => return code,
    };
    let result = match target {
        crate::cli::ListTarget::Runs => {
            crate::project_overview::runs(anchored.path()).map(|items| {
                #[derive(Serialize)]
                struct Payload {
                    runs: Vec<crate::project_overview::RunSummary>,
                }
                let lines = if cli.json {
                    Vec::new()
                } else {
                    run_lines(&anchored, &items)
                };
                let payload = Payload { runs: items };
                render_success_with_runs(
                    cli.json,
                    payload,
                    |p| {
                        if p.runs.is_empty() {
                            "No recorded runs.\n".to_owned()
                        } else {
                            String::new()
                        }
                    },
                    &lines,
                    |_| String::new(),
                )
            })
        }
        crate::cli::ListTarget::Rituals => {
            crate::project_overview::rituals(anchored.path()).map(|items| {
                #[derive(Serialize)]
                struct Payload {
                    rituals: Vec<String>,
                }
                let payload = Payload { rituals: items };
                render_success(cli.json, Vec::<MachineWarning>::new(), payload, |p| {
                    if p.rituals.is_empty() {
                        return "No Ritual documents found.\n".to_owned();
                    }
                    p.rituals.join("\n") + "\n"
                })
            })
        }
    };
    match result {
        Ok(rendered) => {
            let _ = writeln!(out, "{rendered}");
            EXIT_SUCCESS.into()
        }
        Err(error) => report_error(&error, cli.json, Vec::new(), out, err),
    }
}

/// Answers one recorded-history `why` question, which reads `--project` as the
/// root the engine substrate lives beneath.
fn dispatch_recorded_why(
    cli: &Cli,
    recorded: crate::why_execution_command::RecordedQuestion,
    id: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let anchored = match resolved_project(cli, out, err) {
        Ok(anchored) => anchored,
        Err(reported) => return reported,
    };
    report_recorded_why(cli.json, &anchored, recorded, id, out, err)
}

/// Narrows a `why` question to the half of the family that answers it.
fn dispatch_why(
    cli: &Cli,
    question: &crate::cli::WhyQuestion,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    match question.target() {
        WhyTarget::Recorded(recorded, id) => dispatch_recorded_why(cli, recorded, id, out, err),
        WhyTarget::Workflow(workflow, id) => dispatch_workflow_why(cli, workflow, id, out, err),
        WhyTarget::Explained(question) => dispatch_explained_why(cli, question, out, err),
    }
}

/// `graph` of a recorded identity or digest renders its runtime overlay;
/// `--summon` renders one Summon of a Ritual document, so it is refused
/// with one.
fn dispatch_overlay_or_refuse(
    cli: &Cli,
    graph_instance: &str,
    summon: Option<&String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    if summon.is_some() {
        let _ = writeln!(
            err,
            "error: '--summon' renders one Summon of a Ritual document; \
             name the document, not a recorded identity or digest"
        );
        return ExitCode::from(EXIT_USAGE);
    }
    dispatch_overlay(cli, graph_instance, out, err)
}

/// Answers one execution-understanding `why` question about a recorded run.
fn dispatch_explained_why(
    cli: &Cli,
    question: crate::why_execution_command::ExplainedQuestion<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let anchored = match resolved_project(cli, out, err) {
        Ok(anchored) => anchored,
        Err(reported) => return reported,
    };
    report_rendered(
        crate::why_execution_command::run_explained_anchored(cli.json, &anchored, question),
        cli.json,
        out,
        err,
    )
}

/// Answers one immutable Ritual workflow-history `why` question.
fn dispatch_workflow_why(
    cli: &Cli,
    workflow: crate::cli::WorkflowQuestion,
    id: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let anchored = match resolved_project(cli, out, err) {
        Ok(anchored) => anchored,
        Err(reported) => return reported,
    };
    match crate::why_history_command::run_anchored(cli.json, &anchored, workflow, id) {
        Ok(rendered) => {
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(EXIT_SUCCESS)
        }
        Err(error) => report_error(&error, cli.json, Vec::new(), out, err),
    }
}

/// Resolves the project root an `invoke` invocation runs against and runs it,
/// or — given no Ritual path — lists the project's Ritual documents.
///
/// Split out of [`execute`] so the dispatch table stays a table: the two
/// mutually exclusive output modes and the project resolution are this
/// invocation's own concerns rather than the argument dispatcher's.
#[expect(
    clippy::too_many_arguments,
    reason = "these are the `invoke` invocation's own arguments, carried one step               rather than re-matched out of the parsed command; grouping them behind               a struct would only give the same argument list another name."
)]
fn dispatch_awaken(
    cli: &Cli,
    path: &Path,
    entry: &[String],
    argument: &[String],
    max_in_flight: u8,
    unsandboxed: bool,
    retain_scratch_on_limit: bool,
    secret: &[String],
    history_revision: Option<&str>,
    unlinked: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let anchored = match resolved_project(cli, out, err) {
        Ok(anchored) => anchored,
        Err(reported) => return reported,
    };
    let association_request = if let Some(revision) = history_revision {
        match revision.parse::<giwri_domain::RecordId>() {
            Ok(revision) => crate::history_association::AssociationRequest::Revision(revision),
            Err(error) => {
                let error = GiwriError::from(crate::exec_error::ExecError::new(
                    "--history-revision",
                    crate::exec_error::ExecErrorKind::RitualRevisionAssociation(format!(
                        "expected a typed RitualRevision record id: {error}"
                    )),
                ));
                return report_error(&error, cli.json, Vec::new(), out, err);
            }
        }
    } else if unlinked {
        crate::history_association::AssociationRequest::Unlinked
    } else {
        crate::history_association::AssociationRequest::Automatic
    };
    report_awaken(
        cli,
        &anchored,
        path,
        entry,
        argument,
        max_in_flight,
        unsandboxed,
        retain_scratch_on_limit,
        secret,
        association_request,
        out,
        err,
    )
}

/// Resolves the project root and resumes one explicitly selected leaf
/// continuation. Unlike `invoke`, this path has no mutable definition path or
/// entry-selection argument: both are restored from the `GraphInstance` pins.
fn dispatch_resume(
    cli: &Cli,
    continuation: &str,
    max_in_flight: u8,
    secret: &[String],
    retain_scratch_on_limit: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let continuation = match continuation.parse::<giwri_domain::RecordId>() {
        Ok(continuation)
            if continuation.kind() == giwri_domain::RecordKind::ExecutionContinuation =>
        {
            giwri_domain::ExecutionContinuationId::from_uuid(continuation.as_uuid())
                .expect("a typed record identity is a validated UUIDv7")
        }
        Ok(continuation) => {
            let error = GiwriError::from(crate::exec_error::ExecError::new(
                "continuation",
                crate::exec_error::ExecErrorKind::GraphInstanceAdmission(format!(
                    "expected an ExecutionContinuation record id, found {}",
                    continuation.kind()
                )),
            ));
            return report_error(&error, cli.json, Vec::new(), out, err);
        }
        Err(error) => {
            let error = GiwriError::from(crate::exec_error::ExecError::new(
                "continuation",
                crate::exec_error::ExecErrorKind::GraphInstanceAdmission(format!(
                    "expected a typed ExecutionContinuation record id: {error}"
                )),
            ));
            return report_error(&error, cli.json, Vec::new(), out, err);
        }
    };
    let anchored = match resolved_project(cli, out, err) {
        Ok(anchored) => anchored,
        Err(reported) => return reported,
    };
    let mut warnings = Vec::new();
    let result = crate::awaken_command::run_resume_anchored_with_scratch_policy(
        &anchored,
        continuation,
        secret,
        usize::from(max_in_flight),
        retain_scratch_on_limit,
        &mut warnings,
    );
    render_awaken_result(cli.json, strict(cli), result, warnings, out, err)
}

/// `report`: the run a typed ID names, the project's latest run, or, with
/// neither, the list of recent runs. Clap has already refused `--latest`
/// with an ID and `--verbose` without a run.
fn dispatch_report(
    cli: &Cli,
    graph_instance: Option<&str>,
    latest: bool,
    verbose: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    if graph_instance.is_none() && !latest {
        return dispatch_list(cli, crate::cli::ListTarget::Runs, out, err);
    }
    let answer = |anchored: &giwri_engine::ProjectAnchor| -> Result<String, GiwriError> {
        let id = match graph_instance {
            Some(id) => id.to_owned(),
            None => latest_run_id(anchored.path())?,
        };
        if cli.json {
            crate::why_execution_command::run_report_anchored(true, anchored, &id)
        } else {
            crate::why_execution_command::run_report_tree_anchored(anchored, &id, verbose)
        }
    };
    dispatch_recorded_instance(cli, &answer, out, err)
}

/// `giwri show`. Its one or two names are a run and a step, or with `latest`
/// a step alone.
fn dispatch_show(
    cli: &Cli,
    asked: &crate::cli::ShowArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let output = match &asked.slot {
        Some(slot) => Some(crate::why_execution_command::Output::Slot(slot.clone())),
        None if asked.stdout => Some(crate::why_execution_command::Output::Stdout),
        None if asked.stderr => Some(crate::why_execution_command::Output::Stderr),
        None => None,
    };
    let attempt = asked.attempt;
    let names = [asked.first.as_deref(), asked.second.as_deref()];
    let (run, step) = match (asked.latest, names) {
        (true, [step, None]) => (None, Ok(step)),
        (true, [Some(_), Some(step)]) => (
            None,
            Err(format!(
                "`--latest` already names the run; write `giwri show --latest {step}`, or name \
                 the run without `--latest`"
            )),
        ),
        (false, [Some(run), step]) if run.contains(':') => (Some(run), Ok(step)),
        (false, [Some(step), _]) => (
            None,
            Err(format!(
                "'{step}' is not a run; for a step of the most recent run write `giwri show \
                 --latest {step}`"
            )),
        ),
        (_, [None, _]) => return dispatch_list(cli, crate::cli::ListTarget::Runs, out, err),
    };
    let step = step.and_then(|step| {
        let refused = if step.is_none() && (output.is_some() || attempt.is_some()) {
            "name the step whose output or try this is; `giwri show` with only a run lists its steps"
        } else if cli.json && output.is_some() {
            "a selected output is its exact bytes, which are not JSON; select it without `--json`"
        } else {
            return Ok(step);
        };
        Err(refused.to_owned())
    });
    let anchored = match resolved_project(cli, out, err) {
        Ok(anchored) => anchored,
        Err(reported) => return reported,
    };
    let answer = step
        .map_err(|message| {
            GiwriError::from(CliError::new("show", CliErrorKind::ShowArguments(message)))
        })
        .and_then(|step| {
            let id = match run {
                Some(run) => run.to_owned(),
                None => latest_run_id(anchored.path())?,
            };
            let asked = crate::why_execution_command::Asked {
                graph_instance: &id,
                step,
                output,
                attempt,
            };
            crate::why_execution_command::run_show_anchored(cli.json, &anchored, &asked)
        });
    match answer {
        Ok(crate::why_execution_command::Shown::Text(text)) => {
            let _ = writeln!(out, "{text}");
        }
        Ok(crate::why_execution_command::Shown::Bytes { bytes, note }) => {
            let _ = out.write_all(&bytes);
            if let Some(note) = note {
                let _ = writeln!(err, "note: {note}");
            }
        }
        Err(error) => return report_error(&error, cli.json, Vec::new(), out, err),
    }
    ExitCode::from(EXIT_SUCCESS)
}

/// The run `list runs` lists first, from the same read it uses, or the
/// refusal for a project that has recorded none.
fn latest_run_id(root: &Path) -> Result<String, GiwriError> {
    crate::project_overview::runs(root)?
        .into_iter()
        .next()
        .map(|run| run.id)
        .ok_or_else(|| {
            GiwriError::from(CliError::new(
                root.display().to_string(),
                CliErrorKind::NoRecordedRun,
            ))
        })
}

fn dispatch_overlay(cli: &Cli, id: &str, out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let answer = |anchored: &giwri_engine::ProjectAnchor| {
        let rendered =
            crate::why_execution_command::run_graph_overlay_anchored(cli.json, anchored, id)?;
        if cli.json {
            return Ok(rendered);
        }
        let names_a_run = id
            .parse::<giwri_domain::RecordId>()
            .is_ok_and(|id| id.kind() == giwri_domain::RecordKind::GraphInstance);
        Ok(present_human(&if names_a_run {
            format!("GraphInstance: {id}\n{rendered}")
        } else {
            rendered
        }))
    };
    dispatch_recorded_instance(cli, &answer, out, err)
}

/// `report` and `graph <graph-instance>`: one question about a recorded
/// `GraphInstance`, read from the project root.
fn dispatch_recorded_instance(
    cli: &Cli,
    answer: &dyn Fn(&giwri_engine::ProjectAnchor) -> Result<String, GiwriError>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let anchored = match resolved_project(cli, out, err) {
        Ok(anchored) => anchored,
        Err(reported) => return reported,
    };
    match answer(&anchored) {
        Ok(rendered) => {
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(EXIT_SUCCESS)
        }
        Err(error) => report_error(&error, cli.json, Vec::new(), out, err),
    }
}

fn prompt_history_association(
    question: &crate::history_association::AssociationQuestion,
    err: &mut dyn Write,
) -> Result<crate::history_association::AssociationAnswer, String> {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    prompt_history_association_from(question, stdin.is_terminal(), &mut input, err)
}

fn prompt_history_association_from(
    question: &crate::history_association::AssociationQuestion,
    interactive: bool,
    input: &mut dyn BufRead,
    err: &mut dyn Write,
) -> Result<crate::history_association::AssociationAnswer, String> {
    if !interactive {
        return Ok(crate::history_association::AssociationAnswer::ChoiceRequired(
            "automatic association could not decide; pass --history-revision <RITUAL_REVISION> or --unlinked".to_owned(),
        ));
    }
    let candidates = match question {
        crate::history_association::AssociationQuestion::NoBinding => {
            writeln!(
                err,
                "No project-bound definition history applies to this source."
            )
            .map_err(|error| error.to_string())?;
            &[][..]
        }
        crate::history_association::AssociationQuestion::NoMatchingRevision { alias, grimoire } => {
            writeln!(
                err,
                "No matching RitualRevision exists in bound history '{alias}' ({grimoire})."
            )
            .map_err(|error| error.to_string())?;
            &[][..]
        }
        crate::history_association::AssociationQuestion::AmbiguousMatches {
            alias,
            grimoire,
            candidates,
        } => {
            writeln!(
                err,
                "Several matching RitualRevisions exist in bound history '{alias}' ({grimoire}):"
            )
            .map_err(|error| error.to_string())?;
            for candidate in candidates {
                writeln!(err, "  {candidate}").map_err(|error| error.to_string())?;
            }
            candidates.as_slice()
        }
    };
    loop {
        let prompt = if candidates.is_empty() {
            "Continue unlinked? Type 'unlinked' or 'cancel': "
        } else {
            "Enter an exact revision id, 'unlinked', or 'cancel': "
        };
        write!(err, "{prompt}").map_err(|error| error.to_string())?;
        err.flush().map_err(|error| error.to_string())?;
        let mut choice = String::new();
        input
            .read_line(&mut choice)
            .map_err(|error| error.to_string())?;
        let choice = choice.trim();
        if choice == "unlinked" {
            return Ok(crate::history_association::AssociationAnswer::Unlinked);
        }
        if choice == "cancel" || choice.is_empty() {
            return Ok(crate::history_association::AssociationAnswer::Cancel);
        }
        if let Some(revision) = candidates
            .iter()
            .copied()
            .find(|candidate| candidate.to_string() == choice)
        {
            return Ok(crate::history_association::AssociationAnswer::Revision(
                revision,
            ));
        }
        writeln!(err, "That is not one of the available choices.")
            .map_err(|error| error.to_string())?;
    }
}

/// Releases provider cache residency and reports it.
///
/// `--project` names a project root here, exactly as it does for the other
/// execution-surface verbs, so an uninitialized one is the existing refusal
/// rather than a new one.
fn dispatch_reclaim(
    cli: &Cli,
    form: &crate::cli::RuntimeCacheForm,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let (asked, idle_days) = form.asked();
    match resolved_project(cli, out, err) {
        Ok(anchored) => report_rendered(
            crate::reclaim_command::run_anchored(cli.json, &anchored, asked, idle_days),
            cli.json,
            out,
            err,
        ),
        Err(code) => code,
    }
}

/// Reclaims local CAS objects unreachable from any admitted history record.
fn dispatch_reclaim_objects(
    cli: &Cli,
    form: LocalObjectsForm,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let form = match form {
        LocalObjectsForm::Plan => crate::local_cas_reclamation_command::Form::Plan,
        LocalObjectsForm::Apply => crate::local_cas_reclamation_command::Form::Apply,
    };
    match resolved_project(cli, out, err) {
        Ok(anchored) => report_rendered(
            crate::local_cas_reclamation_command::run_anchored(cli.json, &anchored, form),
            cli.json,
            out,
            err,
        ),
        Err(code) => code,
    }
}

/// Lists, prunes, or clears the project's reusable caches.
fn dispatch_cache(
    cli: &Cli,
    action: &crate::cli::CacheCommand,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    match crate::project_resolution::resolve_anchored_project(cli.project.as_deref()) {
        Ok(anchored) => report_rendered(
            crate::cache_command::run(cli.json, anchored.path(), action),
            cli.json,
            out,
            err,
        ),
        Err(error) => report_error(&error, cli.json, Vec::new(), out, err),
    }
}

/// Inspects the current local CAS inventory without opening or creating any
/// other engine state.
fn dispatch_store_stats(cli: &Cli, out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    match resolved_project(cli, out, err) {
        Ok(anchored) => report_rendered(
            crate::store_stats_command::run_anchored(cli.json, &anchored),
            cli.json,
            out,
            err,
        ),
        Err(code) => code,
    }
}

/// [`report_awaken`]'s rendering half, taking the already-computed result and
/// warnings rather than performing the run itself.
///
/// Split out so this half — the invocation-warning discipline this crate shares
/// (stderr for humans, the `warnings` array either envelope for machines,
/// unconditional on success or failure) — is directly testable against
/// synthetic warnings, without a test needing a real shadowed sandbox helper
/// installed on the machine running the suite to exercise it.
fn render_awaken_result(
    render_json: bool,
    strict: bool,
    result: Result<(crate::awaken_command::AwakenPayload, bool), GiwriError>,
    warnings: Vec<MachineWarning>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    if !render_json {
        for warning in &warnings {
            let _ = writeln!(err, "{}", warning_line(warning));
        }
    }
    match result {
        Ok((payload, sound)) => {
            let only_finished = !payload.outcome.went_wrong.is_empty();
            let rendered = render_success(render_json, warnings, payload, |payload| {
                crate::awaken_command::render_summary(payload)
            });
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(match sound {
                true if strict && only_finished => EXIT_ONLY_FINISHED,
                true => EXIT_SUCCESS,
                false => EXIT_FAILURE,
            })
        }
        Err(error) => report_error(&error, render_json, warnings, out, err),
    }
}

/// Runs `giwri capture` and reports it, surfacing the invocation's
/// Capture-configuration warnings derived from the project root's
/// `giwri.toml` through the invocation-warning discipline this crate shares:
/// `warning:` lines
/// on stderr in human mode, and the envelope's `warnings` array — the error
/// envelope's as much as the success envelope's — under `--json`.
fn report_capture(
    json: bool,
    anchored: &giwri_engine::ProjectAnchor,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let mut warnings = Vec::new();
    let result = crate::capture_command::run_anchored(json, anchored, &mut warnings);
    if !json {
        for warning in &warnings {
            let _ = writeln!(err, "{}", warning_line(warning));
        }
    }
    match result {
        Ok(rendered) => {
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(EXIT_SUCCESS)
        }
        Err(error) => report_error(&error, json, warnings, out, err),
    }
}

/// Answers one recorded-history `why` question and reports it.
///
/// It carries no warnings: those come from a `giwri.toml` Capture boundary,
/// and this half of the family reads `--project` as the project root the
/// engine substrate lives beneath rather than as that file.
fn report_recorded_why(
    json: bool,
    anchored: &giwri_engine::ProjectAnchor,
    question: crate::why_execution_command::RecordedQuestion,
    id: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    match crate::why_execution_command::run_anchored(json, anchored, question, id) {
        Ok(rendered) => {
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(EXIT_SUCCESS)
        }
        Err(error) => report_error(&error, json, Vec::new(), out, err),
    }
}

fn report_parse_error(
    parse_error: &clap::Error,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    if parse_error.use_stderr() {
        let _ = write!(err, "{}", parse_error.render());
        ExitCode::from(EXIT_USAGE)
    } else {
        let _ = write!(out, "{}", parse_error.render());
        ExitCode::from(EXIT_SUCCESS)
    }
}

/// Reports a command-execution failure, carrying along any warnings already
/// collected: human mode has printed them to stderr already, and `--json`
/// carries them in the error envelope, so they stay visible either way.
fn report_error(
    error: &GiwriError,
    json: bool,
    warnings: Vec<MachineWarning>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    if json {
        let mut envelope = MachineErrorEnvelope::with_warnings(
            MachineError::new(error_code::code(error), error.to_string()).in_file(error.file()),
            warnings,
        );
        envelope.project = project_context();
        let rendered = serde_json::to_string_pretty(&envelope)
            .expect("a machine error envelope always serializes");
        let _ = writeln!(out, "{rendered}");
    } else {
        if let Some(project) = project_context() {
            let _ = writeln!(err, "Project: {} ({})", project.root, project.resolution);
        }
        let _ = writeln!(err, "{error}");
    }
    ExitCode::from(EXIT_FAILURE)
}

/// Renders a successful payload: the pretty `MachineEnvelope` JSON under
/// `--json`, or `human(&payload)` otherwise.
///
/// `warnings` rides along only in the machine envelope; the human report has
/// already had them printed to stderr, so that they are visible even when the
/// command that follows goes on to fail.
// clone-accepted: status and publish both return a completed report plus a
// soundness verdict; keeping each command's explicit exit decision avoids a
// renderer abstraction for this two-use branch.
///
/// Resolves the project and publishes the content `content_ref` names to
/// `to`, reporting as every command reports.
fn dispatch_publish(
    cli: &Cli,
    content_ref: &str,
    to: &Path,
    mode: crate::cli::PublicationModeArgument,
    base: Option<&str>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let anchored = match resolved_project(cli, out, err) {
        Ok(anchored) => anchored,
        Err(reported) => return reported,
    };
    match crate::publish_command::run_anchored(
        cli.json,
        &anchored,
        content_ref,
        to,
        mode.into(),
        base,
    ) {
        Ok((rendered, sound)) => {
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(if sound { EXIT_SUCCESS } else { EXIT_FAILURE })
        }
        Err(error) => report_error(&error, cli.json, Vec::new(), out, err),
    }
}

/// Compares two preserved trees within the resolved project's immutable store.
fn dispatch_diff(
    cli: &Cli,
    before: &str,
    after: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    match resolved_project(cli, out, err) {
        Ok(anchored) => report_rendered(
            crate::diff_command::run_anchored(cli.json, &anchored, before, after),
            cli.json,
            out,
            err,
        ),
        Err(reported) => reported,
    }
}

/// The project anchor and the machine-local configuration both status reports
/// classify under, or the exit code the first refusal was already reported as.
fn project_and_local_config(
    cli: &Cli,
    local_search: &crate::local_config::LocalConfigSearch,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<
    (
        giwri_engine::ProjectAnchor,
        crate::local_config::LocalConfig,
    ),
    ExitCode,
> {
    let anchored = resolved_project(cli, out, err)?;
    crate::local_config::LocalConfig::read(local_search)
        .map(|local| (anchored, local))
        .map_err(|error| report_error(&error, cli.json, Vec::new(), out, err))
}

/// The project anchor this invocation operates on, or the exit code its
/// refusal was already reported as.
fn resolved_project(
    cli: &Cli,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<giwri_engine::ProjectAnchor, ExitCode> {
    match crate::project_resolution::resolve_anchored_project(cli.project.as_deref()) {
        Ok(anchored) => {
            set_project_context(anchored.path(), cli.project.is_some());
            Ok(anchored)
        }
        Err(error) => Err(report_error(&error, cli.json, Vec::new(), out, err)),
    }
}

/// Reports a project command whose success is one rendered line: the
/// rendering on stdout and success, or the located error as every command
/// reports one.
fn report_rendered(
    rendered: Result<String, GiwriError>,
    json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    match rendered {
        Ok(rendered) => {
            let _ = writeln!(out, "{rendered}");
            ExitCode::from(EXIT_SUCCESS)
        }
        Err(error) => report_error(&error, json, Vec::new(), out, err),
    }
}

pub(crate) fn render_success<T: Serialize>(
    json: bool,
    warnings: Vec<MachineWarning>,
    payload: T,
    human: impl FnOnce(&T) -> String,
) -> String {
    if json {
        let mut envelope = MachineEnvelope::with_warnings(payload, warnings);
        envelope.project = project_context();
        serde_json::to_string_pretty(&envelope).expect("a machine envelope always serializes")
    } else {
        let rendered = human(&payload);
        present_human(&rendered)
    }
}

/// [`render_success`] for a report with a list of runs in its middle.
///
/// `before` and `after` are styled as any human report is. The `runs` lines
/// already carry the colors of their standing, chosen where each fact is known,
/// so they are placed as they are: styling them by their words would recolor
/// them by the Ritual's name.
fn render_success_with_runs<T: Serialize>(
    json: bool,
    payload: T,
    before: impl FnOnce(&T) -> String,
    runs: &[String],
    after: impl FnOnce(&T) -> String,
) -> String {
    if json {
        return render_success(true, Vec::<MachineWarning>::new(), payload, before);
    }
    let mut rendered = present_human(&before(&payload));
    for line in runs {
        rendered.push_str(line);
        rendered.push('\n');
    }
    rendered.push_str(&restyle(&after(&payload)));
    rendered
}

/// The command's output, and whether it succeeded: only `check --strict`
/// can render and still fail.
fn run_command(
    command: &DocumentCommand,
    json: bool,
    path: &Path,
    project: Option<crate::document_loading::LiveProject<'_>>,
    warnings: Vec<MachineWarning>,
) -> Result<(String, bool), GiwriError> {
    let loaded = crate::document_loading::load_live(path, project)?;
    let rendered = match command {
        DocumentCommand::Check { strict } => {
            return crate::graph_command::check(&loaded, json, *strict, warnings);
        }
        DocumentCommand::Validate => {
            let payload = validate_payload(&loaded);
            Ok(render_success(json, warnings, payload, summary_line))
        }
        DocumentCommand::Graph(summon) => {
            crate::graph_command::graph(&loaded, json, warnings, summon.as_deref())
        }
    };
    rendered.map(|report| (report, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::WORKED_EXAMPLE;
    use std::io::{Cursor, Error, ErrorKind, Read};

    #[test]
    fn presentation_follows_the_stated_environment_only() {
        let policy = |variables: &[(&str, &str)]| {
            let policy = PresentationPolicy::from_environment(true, &|name| {
                variables
                    .iter()
                    .find(|(stated, _)| *stated == name)
                    .map(|(_, value)| OsString::from(value))
            });
            (policy.color, policy.unicode)
        };
        assert_eq!(policy(&[]), (false, false), "no TERM is a dumb terminal");
        assert_eq!(policy(&[("TERM", "")]), (false, false));
        assert_eq!(
            policy(&[("TERM", "dumb"), ("LANG", "C.UTF-8")]),
            (false, false)
        );
        assert_eq!(policy(&[("TERM", "xterm")]), (true, false));
        assert_eq!(policy(&[("TERM", "xterm"), ("LANG", "C")]), (true, false));
        assert_eq!(
            policy(&[("TERM", "xterm"), ("LC_CTYPE", "en_CA.utf8")]),
            (true, true)
        );
        assert_eq!(
            policy(&[("TERM", "xterm"), ("NO_COLOR", "1"), ("LANG", "C.UTF-8")]),
            (false, true)
        );
    }

    #[test]
    fn presentation_policy_honors_terminal_color_and_character_capability() {
        let caps = |interactive, no_color, term_dumb, utf8| TerminalCapabilities {
            interactive,
            no_color,
            term_dumb,
            utf8,
        };
        assert!(PresentationPolicy::for_terminal(caps(true, false, false, true)).color);
        assert!(!PresentationPolicy::for_terminal(caps(true, true, false, true)).color);
        assert!(!PresentationPolicy::for_terminal(caps(true, false, true, true)).color);
        assert!(!PresentationPolicy::for_terminal(caps(true, false, true, true)).unicode);
        assert!(!PresentationPolicy::for_terminal(caps(false, false, false, true)).color);
        assert!(!PresentationPolicy::for_terminal(caps(false, false, false, true)).unicode);
        assert!(PresentationPolicy::for_terminal(caps(true, false, false, true)).unicode);
        assert!(!PresentationPolicy::for_terminal(caps(true, false, false, false)).unicode);
    }

    #[test]
    fn human_renderer_uses_ascii_or_unicode_markers_only_when_requested() {
        let text = "Health: no Capture boundary refusals\n";
        PRESENTATION.with(|policy| {
            policy.set(PresentationPolicy::for_terminal(TerminalCapabilities {
                interactive: true,
                no_color: false,
                term_dumb: false,
                utf8: false,
            }));
        });
        let ascii = present_human(text);
        assert!(ascii.contains("[ok]"));
        assert!(!ascii.contains('✓'));
        PRESENTATION.with(|policy| {
            policy.set(PresentationPolicy::for_terminal(TerminalCapabilities {
                interactive: true,
                no_color: false,
                term_dumb: false,
                utf8: true,
            }));
        });
        let unicode = present_human(text);
        assert!(unicode.contains('✓'));
        PRESENTATION.with(|policy| policy.set(PresentationPolicy::PLAIN));
        assert_eq!(present_human(text), text);
    }

    #[test]
    fn human_renderer_styles_failures_sections_and_typed_identifiers() {
        let text = concat!(
            "Health: Capture boundary has unmapped paths under refuse policy\n",
            "warning: capture.exclude[0] is inert\n",
            "error: invocation was refused\n",
            "Recent runs:\n",
            "GraphInstance: graph_instance:01920000-0000-7000-8000-000000000001\n",
        );
        PRESENTATION.with(|policy| {
            policy.set(PresentationPolicy::for_terminal(TerminalCapabilities {
                interactive: true,
                no_color: false,
                term_dumb: false,
                utf8: true,
            }));
        });

        let rendered = present_human(text);
        assert!(rendered.contains("\x1b[33m! Health:"), "{rendered}");
        assert!(rendered.contains("\x1b[33m! warning:"), "{rendered}");
        assert!(rendered.contains("\x1b[31m× error:"), "{rendered}");
        assert!(
            rendered.contains("\x1b[1mRecent runs:\x1b[0m"),
            "{rendered}"
        );
        assert!(rendered.contains("\x1b[36mGraphInstance:"), "{rendered}");
        assert!(
            rendered.contains("graph_instance:01920000-0000-7000-8000-000000000001"),
            "identifiers remain complete and copyable: {rendered}"
        );

        PRESENTATION.with(|policy| policy.set(PresentationPolicy::PLAIN));
    }

    #[test]
    fn human_renderer_handles_unstyled_and_unterminated_lines() {
        PRESENTATION.with(|policy| {
            policy.set(PresentationPolicy::for_terminal(TerminalCapabilities {
                interactive: true,
                no_color: true,
                term_dumb: false,
                utf8: true,
            }));
        });

        let rendered = present_human(
            "warning: no color\nactivation:01920000-0000-7000-8000-000000000001\nplain line\n",
        );
        assert!(rendered.contains("! warning: no color\n"));
        assert!(rendered.contains("activation:01920000-0000-7000-8000-000000000001\n"));
        assert!(rendered.contains("plain line\n"));
        assert!(!rendered.contains('\u{1b}'));

        PRESENTATION.with(|policy| policy.set(PresentationPolicy::PLAIN));
        assert_eq!(present_human("plain line\n"), "plain line\n");
    }

    #[test]
    fn machine_envelope_carries_resolved_project_and_resolution_source() {
        PROJECT_CONTEXT.with(|context| {
            *context.borrow_mut() = Some(ProjectContext {
                root: "/tmp/project".to_owned(),
                resolution: "discovered".to_owned(),
            });
        });
        let called = std::cell::Cell::new(false);
        let human = |payload: &&str| {
            called.set(true);
            format!("human: {payload}")
        };
        let rendered = render_success(true, Vec::<MachineWarning>::new(), "payload", human);
        assert!(rendered.contains("\"protocol_version\": 2"));
        assert!(rendered.contains("\"root\": \"/tmp/project\""));
        assert!(rendered.contains("\"resolution\": \"discovered\""));
        assert!(!rendered.contains('\u{1b}'));
        assert!(!called.get(), "JSON rendering must skip the human renderer");
        let human_rendered = render_success(false, Vec::<MachineWarning>::new(), "payload", human);
        assert!(called.get());
        assert!(human_rendered.contains("human: payload"));
        PROJECT_CONTEXT.with(|context| *context.borrow_mut() = None);
    }

    #[test]
    #[should_panic(expected = "invoke dispatch is selected only for the invoke command")]
    fn invoke_dispatch_rejects_a_different_command() {
        let cli = Cli::try_parse_from(["giwri", "status"]).unwrap();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let _ = dispatch_invoke_command(&cli, &mut out, &mut err);
    }

    #[test]
    fn machine_error_keeps_project_context_after_resolution() {
        set_project_context(Path::new("/tmp/project"), true);
        let error = GiwriError::from(CliError::new("test", CliErrorKind::ProjectRootMissing));
        let mut out = Vec::new();
        let mut err = Vec::new();
        let _ = report_error(&error, true, Vec::new(), &mut out, &mut err);
        let envelope: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(envelope["protocol_version"], 2);
        assert_eq!(envelope["project"]["root"], "/tmp/project");
        assert_eq!(envelope["project"]["resolution"], "explicit");
        assert_eq!(err, Vec::<u8>::new());
        PROJECT_CONTEXT.with(|context| *context.borrow_mut() = None);
    }

    struct WriteFails;

    impl Write for WriteFails {
        fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
            Err(Error::new(ErrorKind::BrokenPipe, "fixture writer refused"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Err(Error::new(ErrorKind::BrokenPipe, "fixture writer refused"))
        }
    }

    struct FlushFails(Vec<u8>);

    impl Write for FlushFails {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Err(Error::new(ErrorKind::BrokenPipe, "fixture flush refused"))
        }
    }

    struct FailOnText {
        needle: String,
        output: Vec<u8>,
    }

    impl Write for FailOnText {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.output.extend_from_slice(bytes);
            if String::from_utf8_lossy(&self.output).contains(&self.needle) {
                return Err(Error::new(ErrorKind::BrokenPipe, "fixture writer refused"));
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct ReadFails;

    impl Read for ReadFails {
        fn read(&mut self, _bytes: &mut [u8]) -> std::io::Result<usize> {
            Err(Error::other("fixture read refused"))
        }
    }

    impl BufRead for ReadFails {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            Err(Error::other("fixture read refused"))
        }

        fn consume(&mut self, _amount: usize) {}
    }

    fn fixture(text: &str) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(text.as_bytes()).unwrap();
        file
    }

    fn strip_project_context(stdout: String) -> String {
        if stdout.starts_with("Project: ") {
            stdout
                .split_once('\n')
                .map_or(stdout.clone(), |(_, report)| report.to_owned())
        } else {
            stdout
        }
    }

    fn run_args(args: &[&str]) -> (String, String) {
        let (stdout, stderr, _) = run_args_with_status(args);
        (stdout, stderr)
    }

    #[test]
    fn interactive_history_association_accepts_only_a_listed_revision_or_unlinked_choice() {
        let revision = giwri_domain::RecordId::generate(giwri_domain::RecordKind::RitualRevision);
        let question = crate::history_association::AssociationQuestion::AmbiguousMatches {
            alias: "ci".to_owned(),
            grimoire: giwri_domain::RecordId::generate(giwri_domain::RecordKind::Grimoire),
            candidates: vec![revision],
        };
        let mut input = Cursor::new(format!("not-a-candidate\n{revision}\n"));
        let mut output = Vec::new();
        let answer =
            prompt_history_association_from(&question, true, &mut input, &mut output).unwrap();
        assert_eq!(
            answer,
            crate::history_association::AssociationAnswer::Revision(revision)
        );
        assert!(
            String::from_utf8(output)
                .unwrap()
                .contains("not one of the available choices")
        );

        let question = crate::history_association::AssociationQuestion::NoMatchingRevision {
            alias: "ci".to_owned(),
            grimoire: giwri_domain::RecordId::generate(giwri_domain::RecordKind::Grimoire),
        };
        for (input_text, expected) in [
            (
                "unlinked\n",
                crate::history_association::AssociationAnswer::Unlinked,
            ),
            (
                "cancel\n",
                crate::history_association::AssociationAnswer::Cancel,
            ),
            ("\n", crate::history_association::AssociationAnswer::Cancel),
        ] {
            let mut input = Cursor::new(input_text);
            let mut output = Vec::new();
            assert_eq!(
                prompt_history_association_from(&question, true, &mut input, &mut output).unwrap(),
                expected
            );
        }

        let question = crate::history_association::AssociationQuestion::NoBinding;
        let mut input = Cursor::new("unlinked\n");
        let mut output = Vec::new();
        assert_eq!(
            prompt_history_association_from(&question, true, &mut input, &mut output).unwrap(),
            crate::history_association::AssociationAnswer::Unlinked
        );
        assert!(
            String::from_utf8(output)
                .unwrap()
                .contains("No project-bound")
        );

        let mut input = Cursor::new("");
        let mut output = Vec::new();
        assert!(matches!(
            prompt_history_association_from(&question, false, &mut input, &mut output).unwrap(),
            crate::history_association::AssociationAnswer::ChoiceRequired(_)
        ));
    }

    #[test]
    fn interactive_history_association_reports_input_and_output_failures() {
        let question = crate::history_association::AssociationQuestion::NoBinding;
        let mut input = Cursor::new("unlinked\n");
        assert!(
            prompt_history_association_from(&question, true, &mut input, &mut WriteFails).is_err()
        );
        assert!(WriteFails.flush().is_err());

        let question = crate::history_association::AssociationQuestion::AmbiguousMatches {
            alias: "ci".to_owned(),
            grimoire: giwri_domain::RecordId::generate(giwri_domain::RecordKind::Grimoire),
            candidates: vec![giwri_domain::RecordId::generate(
                giwri_domain::RecordKind::RitualRevision,
            )],
        };
        let mut input = Cursor::new("unlinked\n");
        let mut output = FlushFails(Vec::new());
        assert!(prompt_history_association_from(&question, true, &mut input, &mut output).is_err());
        assert!(
            String::from_utf8(output.0)
                .unwrap()
                .contains("Enter an exact revision id")
        );

        let mut input = ReadFails;
        let mut output = Vec::new();
        assert!(prompt_history_association_from(&question, true, &mut input, &mut output).is_err());
        assert!(ReadFails.read(&mut [0; 1]).is_err());
        ReadFails.consume(0);
    }

    #[test]
    fn history_association_prompt_locates_failures_while_listing_choices() {
        use crate::history_association::AssociationQuestion;

        let no_match = AssociationQuestion::NoMatchingRevision {
            alias: "ci".to_owned(),
            grimoire: giwri_domain::RecordId::generate(giwri_domain::RecordKind::Grimoire),
        };
        let mut input = Cursor::new("unlinked\n");
        assert!(
            prompt_history_association_from(&no_match, true, &mut input, &mut WriteFails).is_err()
        );

        let revision = giwri_domain::RecordId::generate(giwri_domain::RecordKind::RitualRevision);
        let ambiguous = AssociationQuestion::AmbiguousMatches {
            alias: "ci".to_owned(),
            grimoire: giwri_domain::RecordId::generate(giwri_domain::RecordKind::Grimoire),
            candidates: vec![revision],
        };
        let mut input = Cursor::new("unlinked\n");
        assert!(
            prompt_history_association_from(&ambiguous, true, &mut input, &mut WriteFails).is_err()
        );

        let mut input = Cursor::new("unlinked\n");
        let mut output = FailOnText {
            needle: "ritual_revision:".to_owned(),
            output: Vec::new(),
        };
        let candidate_write =
            prompt_history_association_from(&ambiguous, true, &mut input, &mut output);
        assert!(candidate_write.is_err());
        assert!(String::from_utf8_lossy(&output.output).contains("ritual_revision:"));

        let mut input = Cursor::new("unlinked\n");
        let mut output = FailOnText {
            needle: "Enter an exact revision id".to_owned(),
            output: Vec::new(),
        };
        assert!(
            prompt_history_association_from(&ambiguous, true, &mut input, &mut output).is_err()
        );

        let mut input = Cursor::new("not-a-choice\nunlinked\n");
        let mut output = FailOnText {
            needle: "That is not one of the available choices.".to_owned(),
            output: Vec::new(),
        };
        assert!(
            prompt_history_association_from(&ambiguous, true, &mut input, &mut output).is_err()
        );
    }

    #[test]
    fn process_os_arguments_use_the_same_utf8_conversion() {
        let converted = convert_argv(std::env::args_os()).unwrap();
        assert_ne!(converted, [] as [std::string::String; 0]);
    }

    #[test]
    fn awaken_rejects_a_malformed_explicit_history_identity_before_running() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().to_str().unwrap();
        let ritual = project.path().join("r.toml");
        std::fs::write(project.path().join("giwri.toml"), "").unwrap();
        std::fs::write(&ritual, "not read before the bad association is rejected").unwrap();

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "invoke",
            ritual.to_str().unwrap(),
            "--history-revision",
            "not-a-record-id",
        ]);
        assert_eq!(stdout, "");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert!(stderr.contains("expected a typed RitualRevision record id"));
    }

    #[test]
    fn awaken_parses_a_typed_history_identity_before_resolving_its_association() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().to_str().unwrap();
        let ritual = project.path().join("r.toml");
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"r.toml\"]\n"),
        )
        .unwrap();
        std::fs::write(
            &ritual,
            concat!(giwri_grammar::schema_line!(), "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n[ritual.summon.build]\ncommand = [\"true\"]\n"),
        )
        .unwrap();
        let wrong_family = giwri_domain::RecordId::generate(giwri_domain::RecordKind::Activation);
        let wrong_family_text = wrong_family.to_string();

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "invoke",
            ritual.to_str().unwrap(),
            "--history-revision",
            &wrong_family_text,
        ]);
        assert_eq!(stdout, "");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert!(
            stderr.contains(&format!("cannot associate {wrong_family}")),
            "{stderr}"
        );
        assert!(stderr.contains("before Capture"), "{stderr}");
    }

    #[test]
    fn invoke_accepts_debug_scratch_option_and_keeps_unsandboxed_default_report_clean() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().to_str().unwrap();
        let ritual = project.path().join("r.toml");
        let shell = std::env::split_paths(&std::env::var_os("PATH").expect("test PATH"))
            .map(|directory| directory.join("sh"))
            .find(|candidate| candidate.is_file())
            .expect("a POSIX shell is available on PATH");
        let shell = serde_json::to_string(&shell.display().to_string()).unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"r.toml\"]\n"),
        ).unwrap();
        std::fs::write(
            &ritual,
            format!(
                "{}[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n[ritual.summon.build]\ncommand = [{shell}, \"-c\", \"exit 0\"]\n",
                giwri_grammar::schema_line!()
            ),
        )
        .unwrap();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "invoke",
            ritual.to_str().unwrap(),
            "--unlinked",
            "--unsandboxed",
            "--retain-scratch-on-limit",
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stdout}\n{stderr}");
        assert!(stdout.contains("\"entries\""), "{stdout}");
        assert!(!stdout.contains("retained_scratch"), "{stdout}");
    }

    #[test]
    fn validate_reports_a_human_summary_on_success() {
        let file = fixture(WORKED_EXAMPLE);
        let (stdout, stderr) = run_args(&["giwri", "validate", file.path().to_str().unwrap()]);
        assert!(
            stdout.starts_with(&format!(
                "valid: schema {}, 12 summon(s)",
                giwri_grammar::SCHEMA_VERSION
            )),
            "{stdout}"
        );
        assert_eq!(stderr, "");
    }

    #[test]
    fn validate_reports_a_machine_envelope_under_json() {
        let file = fixture(WORKED_EXAMPLE);
        let (stdout, stderr) =
            run_args(&["giwri", "--json", "validate", file.path().to_str().unwrap()]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["protocol_version"], 2);
        assert_eq!(value["payload"]["summon_count"], 12);
        assert_eq!(stderr, "");
    }

    #[test]
    fn a_failed_validate_reports_the_located_error_on_stderr() {
        let file = fixture("giwri_schema = ");
        let (stdout, stderr) = run_args(&["giwri", "validate", file.path().to_str().unwrap()]);
        assert_eq!(stdout, "");
        assert!(stderr.contains("invalid TOML"));
    }

    #[test]
    fn a_failed_validate_reports_a_machine_error_envelope_on_stdout_under_json() {
        let file = fixture("giwri_schema = ");
        let (stdout, stderr) =
            run_args(&["giwri", "--json", "validate", file.path().to_str().unwrap()]);
        assert_eq!(stderr, "");
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["protocol_version"], 2);
        assert_eq!(value["error"]["code"], "syntax");
    }

    #[test]
    fn a_consumer_declared_ritual_is_validated_and_run_but_not_explained() {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.runtime.local]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
        );
        let file = fixture(text);
        let path = file.path().to_str().unwrap();
        let project = tempfile::tempdir().unwrap();
        let root = project.path().to_str().unwrap();
        run_args(&["giwri", "--project", root, "init"]);
        let inside = project.path().join("ritual.toml");
        std::fs::write(&inside, text).unwrap();
        let (stdout, stderr) = run_args(&["giwri", "validate", path]);
        assert!(
            stdout.starts_with(&format!("valid: schema {}", giwri_grammar::SCHEMA_VERSION)),
            "{stdout}{stderr}"
        );
        let (stdout, stderr) = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "invoke",
            inside.to_str().unwrap(),
            "--unsandboxed",
            "--unlinked",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert!(value["error"].is_null(), "{stdout}{stderr}");
        assert_eq!(value["payload"]["outcome"]["failures"], 0, "{stdout}");
        let refused = fixture(&text.replace("[\"only\"]", "[\"other\"]"));
        let (stdout, _) = run_args(&[
            "giwri",
            "--json",
            "validate",
            refused.path().to_str().unwrap(),
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "invalid_entry");
    }

    #[test]
    fn a_project_flag_is_validated_before_the_command_runs() {
        let ritual = fixture(WORKED_EXAMPLE);
        let broken_project = fixture(giwri_grammar::schema_line!());
        let (stdout, stderr) = run_args(&[
            "giwri",
            "--project",
            broken_project.path().to_str().unwrap(),
            "validate",
            ritual.path().to_str().unwrap(),
        ]);
        assert_eq!(stdout, "");
        assert_ne!(stderr, "");
    }

    #[test]
    fn a_valid_project_flag_lets_the_command_run() {
        let ritual = fixture(WORKED_EXAMPLE);
        let project = fixture(concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"out\", \"r.toml\"]\n"
        ));
        let (stdout, stderr) = run_args(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "validate",
            ritual.path().to_str().unwrap(),
        ]);
        assert_ne!(stdout, "");
        assert_eq!(stderr, "");
    }

    /// A `giwri.toml` whose first `exclude` entry is already covered by its
    /// second: valid path-scope algebra that removes nothing further.
    const USELESS_NARROWING: &str = concat!(
        giwri_grammar::schema_line!(),
        "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
        "[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/api/\", \"docs/\"]\n",
    );

    fn run_with_project(project: &str, json: bool) -> (String, String, ExitCode) {
        let ritual = fixture(WORKED_EXAMPLE);
        let project = fixture(project);
        let mut args = vec!["giwri", "--project", project.path().to_str().unwrap()];
        if json {
            args.push("--json");
        }
        args.extend(["validate", ritual.path().to_str().unwrap()]);
        run_args_with_status(&args)
    }

    #[test]
    fn a_useless_capture_narrowing_warns_on_stderr_and_still_succeeds() {
        let (stdout, stderr, status) = run_with_project(USELESS_NARROWING, false);
        assert_eq!(
            stderr,
            concat!(
                "warning: capture.exclude[0]: exclude 'docs/api/' is already covered by ",
                "exclude 'docs/' and removes nothing further\n"
            )
        );
        assert!(
            stdout.starts_with(&format!(
                "valid: schema {}, 12 summon(s)",
                giwri_grammar::SCHEMA_VERSION
            )),
            "{stdout}"
        );
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS)),
            "a warning never shifts the exit code"
        );
    }

    #[test]
    fn a_useless_capture_narrowing_rides_the_json_envelopes_warnings_array() {
        let (stdout, stderr, status) = run_with_project(USELESS_NARROWING, true);
        assert!(stderr.is_empty(), "--json reports on stdout only");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS)),
            "a warning never shifts the exit code"
        );

        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["payload"]["summon_count"], 12);
        assert_eq!(value["warnings"][0]["code"], "exclude_covered_by_exclude");
        assert_eq!(value["warnings"][0]["location"], "capture.exclude[0]");
        assert_eq!(
            value["warnings"][0]["message"],
            "exclude 'docs/api/' is already covered by exclude 'docs/' and removes nothing further"
        );
    }

    /// Runs `validate` over a broken Ritual document beside `project`.
    fn run_failing_with_project(project: &str, json: bool) -> (String, String, ExitCode) {
        let ritual = fixture("giwri_schema = ");
        let project = fixture(project);
        let mut args = vec!["giwri", "--project", project.path().to_str().unwrap()];
        if json {
            args.push("--json");
        }
        args.extend(["validate", ritual.path().to_str().unwrap()]);
        run_args_with_status(&args)
    }

    #[test]
    fn a_capture_warning_stays_visible_when_the_command_it_preceded_fails() {
        let (stdout, stderr, status) = run_failing_with_project(USELESS_NARROWING, false);
        assert_eq!(stdout, "");
        assert!(
            stderr.starts_with("warning: capture.exclude[0]:"),
            "human mode prints the warning ahead of the failure"
        );
        assert!(stderr.contains("invalid TOML"));
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );

        let (json_stdout, json_stderr, json_status) =
            run_failing_with_project(USELESS_NARROWING, true);
        assert!(json_stderr.is_empty(), "--json reports on stdout only");
        assert_eq!(
            format!("{json_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
        let value: serde_json::Value = serde_json::from_str(&json_stdout).unwrap();
        assert_eq!(value["error"]["code"], "syntax");
        assert_eq!(value["warnings"][0]["code"], "exclude_covered_by_exclude");
        assert_eq!(value["warnings"][0]["location"], "capture.exclude[0]");
    }

    #[test]
    fn a_failure_with_no_warnings_carries_no_warnings_array() {
        let effective = concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\"]\n",
        );
        let (stdout, _, _) = run_failing_with_project(effective, true);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert!(value.get("warnings").is_none(), "an empty array is omitted");
    }

    #[test]
    fn an_effective_capture_narrowing_adds_no_warning_in_either_mode() {
        let effective = concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\"]\n",
        );
        let (_, stderr, _) = run_with_project(effective, false);
        assert_eq!(stderr, "");

        let (stdout, _, _) = run_with_project(effective, true);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert!(value.get("warnings").is_none(), "an empty array is omitted");
    }

    fn run_args_with_status(args: &[&str]) -> (String, String, ExitCode) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let status = execute(args, &mut out, &mut err);
        (
            strip_project_context(String::from_utf8(out).unwrap()),
            String::from_utf8(err).unwrap(),
            status,
        )
    }

    fn run_raw_args_with_status(args: &[&str]) -> (String, String, ExitCode) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let status = execute(args, &mut out, &mut err);
        (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
            status,
        )
    }

    fn capture_project_tree(root: &str) -> String {
        let (stdout, stderr, status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "capture"]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {stdout}");
        assert_eq!(stderr, "");
        let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        envelope["payload"]["tree"].as_str().unwrap().to_owned()
    }

    /// The scoped reclamation verb reaches its command, resolves `--project`
    /// as a project root, and reports through the ordinary envelope in both
    /// modes — including when the operator is refused.
    #[test]
    fn reclaim_runtime_cache_dispatches_through_the_ordinary_envelope() {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "").unwrap();
        let root = project.path().to_str().unwrap();

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "reclaim",
            "runtime-cache",
            "plan",
        ]);
        assert!(stderr.is_empty(), "{stderr}");
        assert!(stdout.contains("holds nothing"), "{stdout}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );

        let (refused, _, refused_status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "reclaim",
            "runtime-cache",
            "apply",
            "--idle-days",
            "0",
        ]);
        let value: serde_json::Value = serde_json::from_str(&refused).unwrap();
        assert_eq!(value["error"]["code"], "reclaim_idle_threshold_refused");
        assert_eq!(
            format!("{refused_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );

        // `--project` names a project root here, exactly as it does for the
        // other execution-surface verbs, so an uninitialized one is the
        // existing refusal rather than a new one.
        let bare = tempfile::tempdir().unwrap();
        let (_, uninitialized, _) = run_args_with_status(&[
            "giwri",
            "--project",
            bare.path().to_str().unwrap(),
            "reclaim",
            "runtime-cache",
            "plan",
        ]);
        assert!(uninitialized.contains("giwri init"), "{uninitialized}");
    }

    #[test]
    fn cache_dispatches_against_the_resolved_project_and_refuses_without_one() {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "").unwrap();
        let root = project.path().to_str().unwrap();

        let (listed, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "cache", "list"]);
        assert!(stderr.is_empty(), "{stderr}");
        assert!(listed.contains("no caches"), "{listed}");
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));

        let elsewhere = tempfile::tempdir().unwrap();
        let (_, refused, status) = run_args_with_status(&[
            "giwri",
            "--project",
            elsewhere.path().to_str().unwrap(),
            "cache",
            "list",
        ]);
        assert_ne!(refused, "");
        assert_ne!(status, ExitCode::from(EXIT_SUCCESS));
    }

    #[test]
    fn store_stats_dispatches_as_a_read_only_inventory_report() {
        use giwri_store::PhysicalObjectStore as _;

        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "").unwrap();
        let root = project.path().to_str().unwrap();

        let (empty, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "store", "stats"]);
        assert!(stderr.is_empty(), "{stderr}");
        assert!(empty.contains("0 objects"), "{empty}");
        assert!(empty.contains("0 retained payload bytes"), "{empty}");
        assert!(!project.path().join(".giwri").exists());
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));

        let objects = giwri_store::LocalObjectStore::create(project.path()).unwrap();
        let id = giwri_domain::StorageObjectId::new("file/aa/payload").unwrap();
        assert_eq!(
            objects.put_if_absent(&id, b"payload"),
            Ok(giwri_store::PutOutcome::Stored)
        );
        drop(objects);

        let (report, stderr, status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "store", "stats"]);
        let value: serde_json::Value = serde_json::from_str(&report).unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(value["payload"]["object_count"], 1);
        assert_eq!(value["payload"]["retained_payload_bytes"], 7);
        assert!(value["payload"].get("physical_io_bytes").is_none());
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));

        let uninitialized = tempfile::tempdir().unwrap();
        let (_, refusal, status) = run_args_with_status(&[
            "giwri",
            "--project",
            uninitialized.path().to_str().unwrap(),
            "store",
            "stats",
        ]);
        assert!(refusal.contains("giwri init"), "{refusal}");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
    }

    #[test]
    fn local_cas_reclamation_plans_without_creation_and_applies_payload_only_counts() {
        use giwri_domain::DigestDomain;
        use giwri_store::{ContentStore, LocalObjectStore};

        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "").unwrap();
        let root = project.path().to_str().unwrap();

        let (absent, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "reclaim",
            "objects",
            "plan",
        ]);
        let absent: serde_json::Value = serde_json::from_str(&absent).unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(absent["payload"]["record_count"], 0);
        assert_eq!(absent["payload"]["object_count"], 0);
        assert_eq!(absent["payload"]["candidate_payload_bytes"], 0);
        assert!(!project.path().join(".giwri").exists());
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));

        // A present but empty local object layout remains read-only on plan;
        // in particular, no metadata DB is created to answer the question.
        drop(LocalObjectStore::create(project.path()).unwrap());
        let (empty_store, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "reclaim",
            "objects",
            "plan",
        ]);
        let empty_store: serde_json::Value = serde_json::from_str(&empty_store).unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(empty_store["payload"]["object_count"], 0);
        assert!(!project.path().join(".giwri/store/registry.giwri").exists());
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));

        let objects = LocalObjectStore::open_existing(project.path())
            .unwrap()
            .expect("the local layout remains present");
        let content = ContentStore::new(objects);
        content
            .preserve(DigestDomain::FileContent, b"orphan")
            .unwrap();
        drop(content);

        let (planned, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "reclaim",
            "objects",
            "plan",
        ]);
        let planned: serde_json::Value = serde_json::from_str(&planned).unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(planned["payload"]["object_count"], 1);
        assert_eq!(planned["payload"]["reachable_count"], 0);
        assert_eq!(
            planned["payload"]["candidates"].as_array().unwrap().len(),
            1
        );
        assert_eq!(planned["payload"]["candidate_payload_bytes"], 6);
        assert!(planned["payload"].get("allocated_bytes").is_none());
        assert!(planned["payload"].get("disk_reclaimed_bytes").is_none());
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));

        let (applied, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "reclaim",
            "objects",
            "apply",
        ]);
        let applied: serde_json::Value = serde_json::from_str(&applied).unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(applied["payload"]["removed_count"], 1);
        assert_eq!(applied["payload"]["removed_payload_bytes"], 6);
        assert!(applied["payload"].get("disk_reclaimed_bytes").is_none());
        let remaining = LocalObjectStore::open_existing(project.path())
            .unwrap()
            .unwrap()
            .stored_identities()
            .unwrap();
        assert_eq!(remaining, [] as [giwri_domain::StorageObjectId; 0]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));
    }

    #[test]
    fn local_cas_reclamation_reports_metadata_lock_contention() {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "").unwrap();
        drop(giwri_store::LocalObjectStore::create(project.path()).unwrap());
        let _held = giwri_store::DurableContentIndex::create(project.path()).unwrap();

        let (stdout, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "reclaim",
            "objects",
            "plan",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "reclaim_registry_busy");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
    }

    #[test]
    fn local_cas_reclamation_refuses_when_history_exists_but_objects_are_missing() {
        use giwri_domain::{DigestDomain, RecordId, RecordKind};
        use giwri_store::{
            ContentStore, DurabilityObservation, DurableContentIndex, DurableRecordRegistry,
            LocalObjectStore, RecordRegistry as _, RecordTransaction as _,
        };
        use std::sync::Arc;

        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "").unwrap();
        let index = DurableContentIndex::create(project.path()).unwrap();
        let content = Arc::new(ContentStore::new(
            LocalObjectStore::create(project.path()).unwrap(),
        ));
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            &index,
        );
        let body = content
            .preserve(DigestDomain::FileContent, b"record body")
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction
            .admit(RecordId::generate(RecordKind::Capture), body)
            .unwrap();
        transaction.finalize().unwrap();
        drop(registry);
        drop(index);
        drop(content);

        std::fs::remove_dir_all(project.path().join(".giwri/store/objects")).unwrap();
        let (stdout, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "reclaim",
            "objects",
            "plan",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "reclaim_objects_refused");
        assert!(
            value["error"]["message"]
                .as_str()
                .unwrap()
                .contains("admitted record(s) remain")
        );
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
    }

    #[test]
    fn local_cas_reclamation_reports_project_resolution_failure() {
        let project = tempfile::tempdir().unwrap();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "reclaim",
            "objects",
            "plan",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "project_not_initialized");
        assert!(value.get("project").is_none());
        assert_eq!(stderr, "");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
    }

    fn assert_usage_error(args: &[&str], expected: &str) {
        let (stdout, stderr, status) = run_args_with_status(args);
        assert!(stdout.is_empty(), "a usage error writes no report");
        assert!(stderr.contains(expected), "stderr was {stderr:?}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_USAGE)),
            "usage errors are exit 2"
        );
    }

    #[test]
    fn naming_the_document_both_ways_or_no_way_is_an_exit_2_usage_error() {
        let file = fixture(WORKED_EXAMPLE);
        let path = file.path().to_str().unwrap();

        assert_usage_error(&["giwri", "validate", path, "--file", path], "both");
        assert_usage_error(&["giwri", "graph", path, "--file", path], "both");
        assert_usage_error(&["giwri", "check", path, "--file", path], "both");
        assert_usage_error(&["giwri", "validate"], "no Ritual document was named");
    }

    #[test]
    fn a_file_argument_usage_error_stays_a_stderr_diagnostic_under_json() {
        let file = fixture(WORKED_EXAMPLE);
        let path = file.path().to_str().unwrap();

        assert_usage_error(
            &["giwri", "--json", "validate", path, "--file", path],
            "both",
        );
        assert_usage_error(
            &["giwri", "--json", "validate"],
            "no Ritual document was named",
        );
    }

    #[test]
    fn help_is_printed_to_stdout_and_exits_success() {
        let (stdout, stderr) = run_args(&["giwri", "--help"]);
        assert_ne!(stdout, "");
        assert_eq!(stderr, "");
    }

    #[test]
    fn an_unknown_subcommand_is_a_usage_error_on_stderr() {
        let (stdout, stderr) = run_args(&["giwri", "frobnicate"]);
        assert_eq!(stdout, "");
        assert_ne!(stderr, "");
    }

    #[test]
    fn run_delegates_to_execute_against_the_real_process_arguments_and_streams() {
        // `run` reads the real process arguments and cannot be observed
        // through captured writers, but it must not panic and must return
        // control however this test binary's own arguments happen to parse.
        let _ = run();
    }

    fn run_os_args(args_os: Vec<OsString>) -> (String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let _ = run_os(args_os.into_iter(), &mut out, &mut err);
        (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn valid_utf8_os_args_run_normally_through_run_os() {
        let file = fixture(WORKED_EXAMPLE);
        let args_os: Vec<OsString> = ["giwri", "validate", file.path().to_str().unwrap()]
            .into_iter()
            .map(OsString::from)
            .collect();
        let (stdout, stderr) = run_os_args(args_os);
        assert!(
            stdout.starts_with(&format!(
                "valid: schema {}, 12 summon(s)",
                giwri_grammar::SCHEMA_VERSION
            )),
            "{stdout}"
        );
        assert_eq!(stderr, "");
    }

    #[cfg(unix)]
    #[test]
    fn a_non_utf8_argument_is_a_located_usage_error_on_stderr() {
        use std::os::unix::ffi::OsStringExt;

        let broken = OsString::from_vec(vec![0xFF, 0x2E, b't', b'o', b'm', b'l']);
        let args_os = vec![OsString::from("giwri"), OsString::from("validate"), broken];
        let (stdout, stderr) = run_os_args(args_os);
        assert_eq!(stdout, "");
        assert!(stderr.contains("argv[2]"));
        assert!(stderr.contains("the argument is not valid UTF-8"));
    }

    #[test]
    fn convert_argv_locates_the_first_non_utf8_argument_by_index() {
        let owned = convert_argv(
            ["giwri", "validate"]
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>()
                .into_iter(),
        )
        .unwrap();
        assert_eq!(owned, vec!["giwri".to_owned(), "validate".to_owned()]);

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let broken = OsString::from_vec(vec![0xFF]);
            let error =
                convert_argv(vec![OsString::from("giwri"), broken].into_iter()).unwrap_err();
            assert_eq!(error.location(), "argv[1]");
            assert_eq!(error.kind(), &CliErrorKind::NonUtf8Argument);
        }
    }

    /// A project set up the way an author's would be: a `giwri.toml` and a
    /// tiny two-Summon Ritual document, both used by `invoke`/`capture`.
    fn awaken_project() -> (tempfile::TempDir, String) {
        let directory = tempfile::TempDir::new().unwrap();
        let path_directories = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
            .unwrap_or_default();
        let shell = path_directories
            .into_iter()
            .map(|directory| directory.join("sh"))
            .find(|candidate| candidate.is_file())
            .expect("the test process has the configured shell on PATH");
        std::fs::write(
            directory.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"out\", \"r.toml\"]\n"),
        )
        .unwrap();
        let ritual = format!(
            concat!(
                giwri_grammar::schema_line!(),
                "\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"{}\", \"-c\", \"true\"]\n",
            ),
            shell.display()
        );
        let path = directory.path().join("r.toml");
        std::fs::write(&path, ritual).unwrap();
        (directory, path.to_str().unwrap().to_owned())
    }

    #[test]
    fn awaken_reports_a_human_summary_and_exits_success() {
        let (project, ritual) = awaken_project();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "invoke",
            &ritual,
            "--unsandboxed",
            "--unlinked",
        ]);
        assert!(stdout.starts_with("ritual succeeded\n"), "{stdout}");
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    #[test]
    fn awaken_rejects_invalid_invocation_values_before_creating_engine_state() {
        let (project, ritual) = awaken_project();
        std::fs::write(
            &ritual,
            concat!(
                giwri_grammar::schema_line!(),
                "\n",
                "[ritual]\nruntime.local.capabilities = []\n",
                "default-runtime = \"local\"\nname = \"args\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"true\"]\n\n",
                "[ritual.argument.count]\nkind = \"json\"\n",
                "shape = { type = \"integer\", min = 0, max = 5 }\n",
            ),
        )
        .unwrap();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "invoke",
            &ritual,
            "--argument",
            "count=6",
            "--unlinked",
        ]);
        assert_eq!(stdout, "");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert!(stderr.contains("violates its JSON shape"), "{stderr}");
        assert!(
            !project.path().join(".giwri").exists(),
            "argument validation precedes Capture and CAS/registry creation"
        );
    }

    #[test]
    fn resume_dispatches_a_typed_leaf_and_reports_no_work_without_a_child() {
        use giwri_domain::RecordKind;
        use giwri_engine::ExecutionContinuationRecord;

        let (project, ritual) = awaken_project();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "invoke",
            &ritual,
            "--unsandboxed",
            "--unlinked",
        ]);
        assert!(stdout.starts_with("ritual succeeded\n"), "{stdout}");
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );

        let objects = giwri_store::LocalObjectStore::create(project.path()).unwrap();
        let content = std::sync::Arc::new(giwri_store::ContentStore::new(objects));
        let registry =
            giwri_store::DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
        let records = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .unwrap();
        assert_eq!(
            records.len(),
            1,
            "the completed run has one root continuation"
        );
        let root = records
            .first()
            .expect("the completed run admitted its root");
        let root_id = root.id().to_string();
        let graph_instance = root.graph_instance().to_string();
        let pointer = format!(
            "GraphInstance: {graph_instance} (inspect with `giwri report {graph_instance}`)"
        );
        let naming: Vec<&str> = stdout
            .lines()
            .filter(|line| line.contains(&graph_instance))
            .collect();
        assert_eq!(naming, [pointer.as_str()], "{stdout}");
        drop(registry);
        drop(content);

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "report",
            &graph_instance,
        ]);
        let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(envelope["payload"]["graph_instance"], graph_instance);
        assert_eq!(envelope["payload"]["outcome"]["frontier"], "closed");
        assert_eq!(envelope["payload"]["outcome"]["successes"], 1);
        assert_eq!(envelope["payload"]["outcome"]["success_fraction"], "1/1");
        assert_eq!(stderr, "");
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "resume",
            &root_id,
        ]);
        let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(envelope["payload"]["resume"]["no_work"], true, "{envelope}");
        assert_eq!(envelope["payload"]["resume"]["parent"], root_id);
        assert_eq!(envelope["payload"]["graph_instance"], graph_instance);
        assert!(envelope["payload"]["resume"]["child"].is_null());
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    #[test]
    fn resume_dispatch_rejects_malformed_ids_wrong_families_and_conflicting_modes() {
        let malformed = run_args_with_status(&["giwri", "--json", "resume", "not-a-record"]);
        let envelope: serde_json::Value = serde_json::from_str(&malformed.0).unwrap();
        assert_eq!(envelope["error"]["code"], "graph_instance_admission");
        assert_eq!(malformed.1, "");
        assert_eq!(malformed.2, ExitCode::from(EXIT_FAILURE));

        let capture = giwri_domain::RecordId::generate(giwri_domain::RecordKind::Capture);
        let wrong_family =
            run_args_with_status(&["giwri", "--json", "resume", &capture.to_string()]);
        let envelope: serde_json::Value = serde_json::from_str(&wrong_family.0).unwrap();
        assert_eq!(envelope["error"]["code"], "graph_instance_admission");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .unwrap()
                .contains("found capture")
        );
        assert_eq!(wrong_family.1, "");
        assert_eq!(wrong_family.2, ExitCode::from(EXIT_FAILURE));
    }

    /// `--events` is not a flag of `invoke` or `resume`: it is a usage
    /// error, reported before any project is resolved or any record read,
    /// with or without `--json`, and nothing is written to stdout.
    #[test]
    fn events_is_a_usage_error_for_awaken_and_resume() {
        let continuation =
            giwri_domain::RecordId::generate(giwri_domain::RecordKind::ExecutionContinuation)
                .to_string();
        for json in [false, true] {
            for command in [
                vec!["invoke", "absent-ritual.toml", "--events"],
                vec!["resume", continuation.as_str(), "--events"],
            ] {
                let mut args = vec!["giwri", "--project", "/nonexistent-giwri-project"];
                if json {
                    args.insert(1, "--json");
                }
                args.extend(command);
                let (stdout, stderr, status) = run_args_with_status(&args);
                assert_eq!(stdout, "", "{args:?}");
                assert!(stderr.contains("'--events'"), "{args:?}: {stderr}");
                assert_eq!(status, ExitCode::from(EXIT_USAGE), "{args:?}");
            }
        }
    }

    #[test]
    fn resume_dispatch_reports_project_resolution_failure_for_a_valid_continuation() {
        let project = tempfile::TempDir::new().unwrap();
        let continuation =
            giwri_domain::RecordId::generate(giwri_domain::RecordKind::ExecutionContinuation);
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "resume",
            &continuation.to_string(),
        ]);
        let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(envelope["error"]["code"], "project_not_initialized");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .unwrap()
                .contains("giwri.toml")
        );
        assert_eq!(stderr, "");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
    }

    #[test]
    fn report_dispatch_reports_project_resolution_failure_for_a_valid_instance_id() {
        let project = tempfile::TempDir::new().unwrap();
        let graph_instance =
            giwri_domain::RecordId::generate(giwri_domain::RecordKind::GraphInstance);
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "report",
            &graph_instance.to_string(),
        ]);
        let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(envelope["error"]["code"], "project_not_initialized");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .unwrap()
                .contains("giwri.toml")
        );
        assert_eq!(stderr, "");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
    }

    #[test]
    fn report_dispatch_maps_unknown_instance_errors_through_the_command_envelope() {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "").unwrap();
        let graph_instance =
            giwri_domain::RecordId::generate(giwri_domain::RecordKind::GraphInstance);
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "report",
            &graph_instance.to_string(),
        ]);

        let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert!(envelope["error"]["code"].is_string(), "{envelope}");
        assert_eq!(stderr, "");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
    }

    #[test]
    fn headless_awaken_requires_an_association_choice_before_creating_engine_state() {
        let (project, ritual) = awaken_project();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "invoke",
            &ritual,
            "--unsandboxed",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(
            value["error"]["code"], "ritual_revision_association_choice_required",
            "a headless invocation with no binding must ask for --unlinked"
        );
        assert!(stderr.is_empty(), "machine errors are rendered on stdout");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
        assert!(
            !project.path().join(".giwri").exists(),
            "the unresolved choice must precede Capture, CAS, and registry creation"
        );
    }

    /// The one warning `invoke` itself can raise: the packaged sandbox helper
    /// shadowing a development build. It cannot be reached through a real
    /// installed helper in this suite (that would need a package installed at
    /// a fixed, non-user-writable system path), so this exercises the same
    /// rendering seam `report_awaken` itself calls, with a synthetic warning
    /// standing in for one `giwri-sandbox`'s resolution would have produced.
    /// `awaken_command`'s own tests cover the resolution that produces it.
    #[test]
    fn a_shadowed_sandbox_helper_warns_on_stderr_and_rides_the_json_warnings_array() {
        use crate::sandbox_warning_report::shadowed_helper_warning;
        use giwri_sandbox::ShadowedHelper;

        let shadow = ShadowedHelper::new(
            "/usr/lib/giwri/giwri-sandbox-helper",
            "/build/target/debug/giwri-sandbox-helper",
        );
        let warning = shadowed_helper_warning(&shadow);
        let payload = crate::awaken_command::AwakenPayload {
            graph_instance: "graph_instance:01920000-0000-7000-8000-000000000001".to_owned(),
            entries: vec!["build".to_owned()],
            sandbox: "linux-namespaces".to_owned(),
            visits: Vec::new(),
            retained_scratch: Vec::new(),
            outcome: crate::awaken_command::OutcomeReport::of_consumer_branches(&[]),
            resume: None,
        };

        let mut human_out = Vec::new();
        let mut human_err = Vec::new();
        let human_status = render_awaken_result(
            false,
            false,
            Ok((payload.clone(), true)),
            vec![warning.clone()],
            &mut human_out,
            &mut human_err,
        );
        let human_stderr = String::from_utf8(human_err).unwrap();
        assert_eq!(human_stderr, format!("{}\n", warning_line(&warning)));
        assert!(human_stderr.contains("/usr/lib/giwri/giwri-sandbox-helper"));
        assert!(human_stderr.contains("/build/target/debug/giwri-sandbox-helper"));
        assert_eq!(
            format!("{human_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS)),
            "a warning never shifts the exit code"
        );

        let mut json_out = Vec::new();
        let mut json_err = Vec::new();
        let json_status = render_awaken_result(
            true,
            false,
            Ok((payload.clone(), true)),
            vec![warning.clone()],
            &mut json_out,
            &mut json_err,
        );
        let json_stdout = String::from_utf8(json_out).unwrap();
        assert!(
            String::from_utf8(json_err).unwrap().is_empty(),
            "--json reports on stdout only"
        );
        let value: serde_json::Value = serde_json::from_str(&json_stdout).unwrap();
        assert_eq!(value["warnings"][0]["code"], "sandbox_helper_shadowed");
        assert_eq!(
            value["warnings"][0]["location"],
            "/usr/lib/giwri/giwri-sandbox-helper"
        );
        assert_eq!(
            format!("{json_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );

        // Absent entirely when nothing was shadowed, and stdout is then
        // byte-identical to a run that never had a warning channel at all.
        let mut bare_out = Vec::new();
        let mut bare_err = Vec::new();
        let bare_status = render_awaken_result(
            true,
            false,
            Ok((payload, true)),
            Vec::new(),
            &mut bare_out,
            &mut bare_err,
        );
        let bare_stdout = String::from_utf8(bare_out).unwrap();
        assert_eq!(String::from_utf8(bare_err).unwrap(), "");
        let bare_value: serde_json::Value = serde_json::from_str(&bare_stdout).unwrap();
        assert!(
            bare_value.get("warnings").is_none(),
            "an empty warnings array is omitted"
        );
        assert_eq!(
            format!("{bare_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
        assert_ne!(
            json_stdout, bare_stdout,
            "the warning does change stdout when present, only exit status is untouched"
        );
    }

    #[test]
    fn awaken_reports_a_machine_error_envelope_and_exits_failure_when_a_summon_does_not_resolve() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"out\", \"r.toml\"]\n"),
        )
        .unwrap();
        let ritual = concat!(
            giwri_grammar::schema_line!(),
            "\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"false\"]\n",
        );
        let path = project.path().join("r.toml");
        std::fs::write(&path, ritual).unwrap();
        let (stdout, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "invoke",
            path.to_str().unwrap(),
            "--unsandboxed",
            "--unlinked",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(
            value["payload"]["visits"][0]["disposition"],
            "execution_failed"
        );
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    #[test]
    fn awaken_reports_a_located_error_for_an_unreadable_document() {
        let (project, _) = awaken_project();
        let missing = project.path().join("absent.toml");
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "invoke",
            missing.to_str().unwrap(),
        ]);
        assert_eq!(stdout, "");
        assert!(stderr.contains("could not read the file"));
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    /// The recorded-history half of the `why` family reads `--project` as the
    /// project root and names no Ritual document, and its rejections are
    /// reported exactly the way the static half's are.
    #[test]
    fn why_over_recorded_execution_facts_reports_through_the_ordinary_envelopes() {
        let (project, ritual) = awaken_project();
        let root = project.path().to_str().unwrap();
        let (_, _, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "invoke",
            &ritual,
            "--unsandboxed",
            "--unlinked",
        ]);
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );

        // The identity to ask about comes from the recorded history itself.
        let (activations, _, _) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "why",
            "activation",
            "not-an-identity",
        ]);
        let value: serde_json::Value = serde_json::from_str(&activations).unwrap();
        assert_eq!(value["error"]["code"], "malformed_observation_id");

        let (stdout, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "why", "waking", "unreadable"]);
        assert_eq!(stdout, "");
        assert!(stderr.contains("why.waking:"), "stderr was {stderr:?}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    /// One recorded-history question answered successfully, all the way
    /// through the argument parser and the ordinary success report.
    ///
    /// The identity it asks about is read back from the run's own records,
    /// so the test names nothing the run did not itself record.
    #[test]
    fn why_over_recorded_facts_answers_through_the_command_surface() {
        let (project, ritual) = awaken_project();
        let root = project.path().to_str().unwrap();
        let (_, _, awakened) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "invoke",
            &ritual,
            "--unsandboxed",
            "--unlinked",
        ]);
        assert_eq!(awakened, ExitCode::from(EXIT_SUCCESS));
        let objects = giwri_store::LocalObjectStore::create(project.path()).unwrap();
        let content = std::sync::Arc::new(giwri_store::ContentStore::new(objects));
        let registry =
            giwri_store::DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
        let activations = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            giwri_domain::RecordKind::Activation,
            giwri_engine::ActivationRecord::decode,
        )
        .unwrap();
        let activation = activations[0].activation_id().to_string();
        drop(registry);
        drop(content);

        let (stdout, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "why", "activation", &activation]);
        assert!(stderr.is_empty(), "stderr was {stderr:?}");
        assert!(
            stdout.starts_with(&format!("activation activation:{activation}:")),
            "a bare UUID is accepted and the answer prints it typed: {stdout}"
        );
        assert!(stdout.contains("frontier state 'resolved'"), "{stdout}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    fn history_fixture_authority() -> giwri_domain::AuthorityContext {
        use giwri_domain::{
            Assurance, ClockQuality, Interface, InvocationCause, ObservationTimestamp,
            PrincipalRef, PrincipalUse, ProjectId, SelectionSource,
        };

        giwri_domain::AuthorityContext::new(
            ObservationTimestamp::new(1_700_000_000_000, ClockQuality::Unknown),
            PrincipalUse::new(
                PrincipalRef::unknown(),
                SelectionSource::Unknown,
                Assurance::Asserted,
            ),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
            "01920000-0000-7000-8000-000000000001"
                .parse::<ProjectId>()
                .expect("the fixture spells a version 7 ProjectId"),
        )
    }

    fn history_id<T: giwri_history::HistoryIdentity>(value: &str) -> T {
        let record_id = value
            .parse::<giwri_domain::RecordId>()
            .expect("the CLI fixture returns a typed record identity");
        T::adopt("test", record_id).expect("the identity has the expected family")
    }

    /// Workflow-history queries cover the complete local authoritative closure
    /// and remain independent of the current Ritual file. The fixture includes
    /// a root, two rival child selections, an unselected Bloodline, and an
    /// explicit cross-Grimoire derivation.
    #[expect(
        clippy::too_many_lines,
        reason = "one end-to-end history fixture checks every entity projection against the same admitted closure and corrupted working file; splitting it would hide the shared no-current-document invariant across separate setups."
    )]
    #[test]
    fn why_workflow_history_reports_entities_and_preserved_divergence() {
        use giwri_history::{
            Ancestry, AuthorshipEvidence, Bloodline, BloodlineId, GrimoireDerivation,
            GrimoireDerivationId, HistoryIdentity, HistoryName, HistoryRecord, NormalizedDomains,
            ParentSet, RitualRevision, RitualRevisionId,
        };
        use giwri_lore::{
            AdvanceOutcome, BoundRitual, IdenticalContentPolicy, ImportPlan, LoreStore,
            RecordIntent, RivalPolicy,
        };

        let (project, ritual) = awaken_project();
        let root = project.path().to_str().unwrap();
        let (tracked, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            &ritual,
            "--name",
            "ci",
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{tracked}");
        let tracked: serde_json::Value = serde_json::from_str(&tracked).unwrap();
        let tracked = &tracked["payload"];
        let grimoire =
            history_id::<giwri_history::GrimoireId>(tracked["grimoire"].as_str().unwrap());
        let root_revision =
            history_id::<RitualRevisionId>(tracked["root_revision"].as_str().unwrap());
        let bloodline = history_id::<BloodlineId>(tracked["bloodline"].as_str().unwrap());

        let (initial_human, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "why",
            "bloodline",
            &bloodline.to_string(),
        ]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initial_human}"
        );
        assert!(initial_human.contains("selects"), "{initial_human}");

        let (initial, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "why",
            "bloodline",
            &bloodline.to_string(),
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {initial}");
        let initial: serde_json::Value = serde_json::from_str(&initial).unwrap();
        assert_eq!(initial["payload"]["selection"]["state"], "scion");
        assert_eq!(
            initial["payload"]["selection"]["claimants"],
            serde_json::json!([root_revision.to_string()])
        );

        let mut store = LoreStore::open(project.path()).unwrap();
        let authority = history_fixture_authority();
        let bound = BoundRitual {
            alias: "ci".to_owned(),
            grimoire,
            bloodline,
        };
        let original = std::fs::read_to_string(&ritual).unwrap();
        let first_text = format!("# first authored observation\n{original}");
        let first = store
            .record(
                &authority,
                &bound,
                "r.toml",
                &first_text,
                &RecordIntent {
                    expected: Some(root_revision),
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .unwrap();
        assert!(matches!(first.advance, AdvanceOutcome::Advanced(_)));
        let rival_text = format!("# concurrent authored observation\n{original}");
        let rival = store
            .record(
                &authority,
                &bound,
                "r.toml",
                &rival_text,
                &RecordIntent {
                    expected: Some(root_revision),
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Accept,
                },
            )
            .unwrap();
        assert!(rival.advance.created_a_rival());

        let authored_text = format!("# authored evidence\n{original}");
        let (authored_identity, _) =
            giwri_ritual::DocumentIdentity::compute(&authored_text).unwrap();
        let _preserved = store
            .content()
            .preserve(
                giwri_domain::DigestDomain::DefinitionText,
                authored_text.as_bytes(),
            )
            .unwrap();
        let authored_revision = RitualRevision::new(
            RitualRevisionId::generate(),
            grimoire,
            Ancestry::Parents(ParentSet::assert("test", vec![root_revision]).unwrap()),
            authored_identity.definition_text(),
            NormalizedDomains::new(
                "test",
                authored_identity.normalized_definition(),
                authored_identity.normalized_fault_overlay(),
                authored_identity.normalized_run_metadata(),
            )
            .unwrap(),
            store
                .history()
                .revision(root_revision)
                .unwrap()
                .normalization_schema(),
            history_fixture_authority(),
            Some(AuthorshipEvidence::new(
                giwri_domain::PrincipalRef::new(
                    giwri_domain::PrincipalKind::Human,
                    Some(giwri_domain::PrincipalId::new("author-1").unwrap()),
                    Some("History Author".to_owned()),
                ),
                giwri_domain::Assurance::Authenticated,
            )),
            None,
        )
        .unwrap();
        let authored_revision_id = authored_revision.id();
        store
            .admit(&HistoryRecord::RitualRevision(authored_revision))
            .unwrap();
        let unresolved_revision = RitualRevision::new(
            RitualRevisionId::generate(),
            grimoire,
            Ancestry::Unresolved,
            authored_identity.definition_text(),
            NormalizedDomains::new(
                "test",
                authored_identity.normalized_definition(),
                authored_identity.normalized_fault_overlay(),
                authored_identity.normalized_run_metadata(),
            )
            .unwrap(),
            store
                .history()
                .revision(root_revision)
                .unwrap()
                .normalization_schema(),
            history_fixture_authority(),
            None,
            None,
        )
        .unwrap();
        let unresolved_revision_id = unresolved_revision.id();
        store
            .admit(&HistoryRecord::RitualRevision(unresolved_revision))
            .unwrap();
        let detached_child = RitualRevision::new(
            RitualRevisionId::generate(),
            grimoire,
            Ancestry::Parents(ParentSet::assert("test", vec![unresolved_revision_id]).unwrap()),
            authored_identity.definition_text(),
            NormalizedDomains::new(
                "test",
                authored_identity.normalized_definition(),
                authored_identity.normalized_fault_overlay(),
                authored_identity.normalized_run_metadata(),
            )
            .unwrap(),
            store
                .history()
                .revision(root_revision)
                .unwrap()
                .normalization_schema(),
            history_fixture_authority(),
            None,
            None,
        )
        .unwrap();
        let detached_child_id = detached_child.id();
        store
            .admit(&HistoryRecord::RitualRevision(detached_child))
            .unwrap();

        // Include an actual normalized record with both optional domains so
        // the history projection proves it preserves those digest identities.
        let domain_text = giwri_grammar::WORKED_EXAMPLE;
        let (domain_identity, _) = giwri_ritual::DocumentIdentity::compute(domain_text).unwrap();
        let fault_overlay = domain_identity.normalized_fault_overlay().unwrap();
        let run_metadata = domain_identity.normalized_run_metadata().unwrap();
        let domain_revision = RitualRevision::new(
            RitualRevisionId::generate(),
            grimoire,
            Ancestry::Parents(ParentSet::assert("test", vec![root_revision]).unwrap()),
            domain_identity.definition_text(),
            NormalizedDomains::new(
                "test",
                domain_identity.normalized_definition(),
                Some(fault_overlay),
                Some(run_metadata),
            )
            .unwrap(),
            store
                .history()
                .revision(root_revision)
                .unwrap()
                .normalization_schema(),
            history_fixture_authority(),
            None,
            None,
        )
        .unwrap();
        let domain_revision_id = domain_revision.id();
        store
            .content()
            .preserve(
                giwri_domain::DigestDomain::DefinitionText,
                domain_text.as_bytes(),
            )
            .unwrap();
        store
            .admit(&HistoryRecord::RitualRevision(domain_revision))
            .unwrap();

        let unselected = Bloodline::new(
            BloodlineId::generate(),
            grimoire,
            HistoryName::new("test", "unselected").unwrap(),
            authority.clone(),
        );
        let unselected_id = unselected.id();
        store.admit(&HistoryRecord::Bloodline(unselected)).unwrap();
        let fork_text = original.replace("name = \"ci\"", "name = \"forked\"");
        let fork = store
            .import(
                &authority,
                "forked.toml",
                &fork_text,
                &ImportPlan::PreserveApocryphal,
            )
            .unwrap();
        let fork_root = fork.registration().unwrap().root_revision.id();
        store
            .admit(&HistoryRecord::GrimoireDerivation(GrimoireDerivation::new(
                GrimoireDerivationId::generate(),
                root_revision,
                fork_root,
                authority,
            )))
            .unwrap();
        let independent = store
            .import(
                &history_fixture_authority(),
                "independent-copy.toml",
                &original,
                &ImportPlan::EstablishNewRoot {
                    name: giwri_grammar::Name::new("independent").unwrap(),
                },
            )
            .unwrap();
        let independent_registration = independent.registration().unwrap();
        let independent_grimoire = independent_registration.grimoire;
        let independent_root = independent_registration.root_revision.id();
        let record_count = store.history().len();
        drop(store);

        // A history explanation is from admitted facts, never the current file.
        std::fs::write(&ritual, "not a valid Ritual document").unwrap();

        let query = |entity: &str, id: &str| {
            let (stdout, stderr, status) =
                run_args_with_status(&["giwri", "--json", "--project", root, "why", entity, id]);
            assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {stdout}");
            assert!(stderr.is_empty(), "{stderr}");
            serde_json::from_str::<serde_json::Value>(&stdout).unwrap()["payload"].clone()
        };

        let grimoire_report = query("grimoire", &grimoire.to_string());
        assert_eq!(grimoire_report["grimoire"], grimoire.to_string());
        assert_eq!(grimoire_report["root_revision"], root_revision.to_string());
        assert_eq!(grimoire_report["revisions"].as_array().unwrap().len(), 7);
        assert_eq!(grimoire_report["bloodlines"].as_array().unwrap().len(), 2);
        assert_eq!(grimoire_report["derivations"].as_array().unwrap().len(), 1);
        let revision_ids: Vec<_> = grimoire_report["revisions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|revision| revision["id"].as_str().unwrap())
            .collect();
        assert!(revision_ids.windows(2).all(|pair| pair[0] < pair[1]));

        let authored_report = query("ritual-revision", &authored_revision_id.to_string());
        assert_eq!(authored_report["ancestry"], "parents");
        assert_eq!(authored_report["placement"], "tethered");
        assert_eq!(
            authored_report["intrinsic_parents"],
            serde_json::json!([root_revision.to_string()])
        );
        assert_eq!(
            authored_report["authorship"]["author"]["label"],
            "History Author"
        );
        assert_eq!(authored_report["authorship"]["assurance"], "authenticated");

        let unresolved_report = query("ritual-revision", &unresolved_revision_id.to_string());
        assert_eq!(unresolved_report["ancestry"], "unresolved");
        assert_eq!(unresolved_report["placement"], "unresolved");
        let detached_report = query("ritual-revision", &detached_child_id.to_string());
        assert_eq!(detached_report["ancestry"], "parents");
        assert_eq!(detached_report["placement"], "untethered");
        assert_eq!(
            detached_report["effective_parents"],
            serde_json::json!([unresolved_revision_id.to_string()])
        );

        let domains_report = query("ritual-revision", &domain_revision_id.to_string());
        assert_eq!(
            domains_report["normalized_fault_overlay"],
            fault_overlay.to_string()
        );
        assert_eq!(
            domains_report["normalized_run_metadata"],
            run_metadata.to_string()
        );

        let revision_report = query("ritual-revision", &fork_root.to_string());
        assert_eq!(revision_report["ritual_revision"], fork_root.to_string());
        assert_eq!(revision_report["ancestry"], "root");
        assert_eq!(revision_report["placement"], "tethered");
        assert_eq!(
            revision_report["source_origin"],
            "apocryphal import: origin not locally verifiable"
        );
        assert_eq!(revision_report["derivations"].as_array().unwrap().len(), 1);

        let original_revision_report = query("ritual-revision", &root_revision.to_string());
        let independent_revision_report = query("ritual-revision", &independent_root.to_string());
        assert_eq!(
            original_revision_report["document_snapshot"],
            independent_revision_report["document_snapshot"],
            "the two independent observations preserve identical content"
        );
        assert!(
            independent_revision_report["derivations"]
                .as_array()
                .unwrap()
                .is_empty(),
            "content identity is correspondence, never a derivation claim"
        );
        let independent_grimoire_report = query("grimoire", &independent_grimoire.to_string());
        assert_eq!(
            independent_grimoire_report["derivations"]
                .as_array()
                .unwrap()
                .as_slice(),
            &[] as &[serde_json::Value]
        );

        let bloodline_report = query("bloodline", &bloodline.to_string());
        assert_eq!(bloodline_report["selection"]["state"], "rival");
        assert_eq!(bloodline_report["advances"].as_array().unwrap().len(), 3);
        let claimants = bloodline_report["selection"]["claimants"]
            .as_array()
            .unwrap();
        assert_eq!(claimants.len(), 2);
        assert!(claimants.contains(&serde_json::json!(first.revision.id().to_string())));
        assert!(claimants.contains(&serde_json::json!(rival.revision.id().to_string())));
        let advance_ids: Vec<_> = bloodline_report["advances"]
            .as_array()
            .unwrap()
            .iter()
            .map(|advance| advance["id"].as_str().unwrap())
            .collect();
        assert!(advance_ids.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(bloodline_report, query("bloodline", &bloodline.to_string()));

        let (human, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "why",
            "bloodline",
            &bloodline.to_string(),
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {human}");
        assert!(human.contains("rival Scion claimants"), "{human}");
        assert!(
            human.contains("canonical identity order; not chronology"),
            "{human}"
        );

        let (human_grimoire, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "why",
            "grimoire",
            &grimoire.to_string(),
        ]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {human_grimoire}"
        );
        assert!(
            human_grimoire.contains("root revision:"),
            "{human_grimoire}"
        );

        for (revision_id, expected) in [
            (authored_revision_id, "History Author"),
            (fork_root, "apocryphal import"),
            (root_revision, "document snapshot:"),
        ] {
            let (human_revision, stderr, status) = run_args_with_status(&[
                "giwri",
                "--project",
                root,
                "why",
                "ritual-revision",
                &revision_id.to_string(),
            ]);
            assert_eq!(
                status,
                ExitCode::from(EXIT_SUCCESS),
                "{stderr}: {human_revision}"
            );
            assert!(human_revision.contains(expected), "{human_revision}");
        }

        let unselected_report = query("bloodline", &unselected_id.to_string());
        assert_eq!(unselected_report["selection"]["state"], "unselected");
        assert_eq!(
            unselected_report["advances"].as_array().unwrap().as_slice(),
            &[] as &[serde_json::Value]
        );

        for (entity, kind) in [
            ("grimoire", giwri_domain::RecordKind::Grimoire),
            ("ritual-revision", giwri_domain::RecordKind::RitualRevision),
            ("bloodline", giwri_domain::RecordKind::Bloodline),
        ] {
            let unknown_id = giwri_domain::RecordId::generate(kind);
            let (unknown, _, status) = run_args_with_status(&[
                "giwri",
                "--json",
                "--project",
                root,
                "why",
                entity,
                &unknown_id.to_string(),
            ]);
            assert_eq!(status, ExitCode::from(EXIT_FAILURE), "{unknown}");
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&unknown).unwrap()["error"]["code"],
                "unknown_referent"
            );
        }
        assert_eq!(
            LoreStore::open(project.path()).unwrap().history().len(),
            record_count
        );
    }

    #[test]
    fn why_workflow_history_failures_are_typed_and_do_not_create_a_store() {
        let (project, _) = awaken_project();
        let root = project.path().to_str().unwrap();
        let grimoire = "grimoire:01920000-0000-7000-8000-000000000099";
        assert!(!project.path().join(".giwri").exists());

        for entity in ["grimoire", "ritual-revision", "bloodline"] {
            let (malformed, _, status) = run_args_with_status(&[
                "giwri",
                "--json",
                "--project",
                root,
                "why",
                entity,
                "not-an-id",
            ]);
            assert_eq!(status, ExitCode::from(EXIT_FAILURE));
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&malformed).unwrap()["error"]["code"],
                "malformed_history_id"
            );
            assert!(!project.path().join(".giwri").exists());
        }

        // A typed identity of another family is refused by the one parser
        // every `why` question shares, with the code every other question
        // uses, before any store is opened.
        for (entity, wrong_family, found, asked) in [
            (
                "grimoire",
                "bloodline:01920000-0000-7000-8000-000000000099",
                "bloodline",
                "a Grimoire",
            ),
            (
                "ritual-revision",
                "grimoire:01920000-0000-7000-8000-000000000099",
                "grimoire",
                "a RitualRevision",
            ),
            (
                "bloodline",
                "activation:01920000-0000-7000-8000-000000000099",
                "activation",
                "a Bloodline",
            ),
        ] {
            let (wrong, _, status) = run_args_with_status(&[
                "giwri",
                "--json",
                "--project",
                root,
                "why",
                entity,
                wrong_family,
            ]);
            assert_eq!(status, ExitCode::from(EXIT_FAILURE));
            let error = &serde_json::from_str::<serde_json::Value>(&wrong).unwrap()["error"];
            assert_eq!(error["code"], "id_kind_mismatch", "{wrong}");
            assert!(
                error["message"].as_str().unwrap().contains(&format!(
                    "'{wrong_family}' spells the {found} family, and this question is about \
                     {asked}"
                )),
                "{wrong}"
            );
            assert!(!project.path().join(".giwri").exists());
        }

        let (absent, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "why",
            "grimoire",
            grimoire,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&absent).unwrap()["error"]["code"],
            "store_not_initialized"
        );
        assert!(!project.path().join(".giwri").exists());
    }

    #[test]
    fn why_workflow_history_fails_closed_when_record_bodies_are_unavailable() {
        let (project, ritual) = awaken_project();
        let root = project.path().to_str().unwrap();
        let (tracked, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            &ritual,
            "--name",
            "ci",
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{tracked}");
        let tracked: serde_json::Value = serde_json::from_str(&tracked).unwrap();
        let grimoire = tracked["payload"]["grimoire"].as_str().unwrap();
        let objects = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store/objects");
        std::fs::remove_dir_all(&objects).unwrap();

        let (stdout, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "why",
            "grimoire",
            grimoire,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&stdout).unwrap()["error"]["code"],
            "unreadable_object_store"
        );
        assert!(
            !objects.exists(),
            "the query must not recreate missing objects"
        );
    }

    /// `why` about workflow history reads a project while another invocation
    /// holds its registry, as a run does for its whole life, and answers
    /// exactly as it does with nobody holding it.
    #[test]
    fn why_workflow_history_answers_while_the_registry_is_held() {
        let (project, ritual) = awaken_project();
        let root = project.path().to_str().unwrap();
        let (tracked, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            &ritual,
            "--name",
            "ci",
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{tracked}");
        let tracked: serde_json::Value = serde_json::from_str(&tracked).unwrap();
        let grimoire = tracked["payload"]["grimoire"].as_str().unwrap();
        let ask = || {
            run_args_with_status(&[
                "giwri",
                "--json",
                "--project",
                root,
                "why",
                "grimoire",
                grimoire,
            ])
        };
        let unheld = ask();
        assert_eq!(unheld.2, ExitCode::from(EXIT_SUCCESS), "{}", unheld.0);

        let content = std::sync::Arc::new(giwri_store::ContentStore::new(
            giwri_store::LocalObjectStore::open_existing(project.path())
                .unwrap()
                .expect("the run made an object layout"),
        ));
        let holder = giwri_store::DurableRecordRegistry::create(project.path(), content)
            .expect("this test holds the registry, as a run would");

        assert_eq!(ask(), unheld, "a held registry is read, and read the same");
        drop(holder);
    }

    /// Every project-state command requires an initialized root: an explicit
    /// `--project` naming a directory with no `giwri.toml` is one refusal,
    /// spelled identically across the commands that resolve a project.
    #[test]
    fn project_commands_refuse_an_uninitialized_explicit_root() {
        let bare = tempfile::TempDir::new().unwrap();
        let root = bare.path().to_str().unwrap().to_owned();
        let ritual = bare.path().join("r.toml");
        std::fs::write(&ritual, "").unwrap();
        let ritual = ritual.to_str().unwrap().to_owned();
        let waking = "01a04a1b-7343-71c2-8e05-21e9e50ed142";
        let bloodline = "bloodline:01a04a1b-7343-71c2-8e05-21e9e50ed142";
        let empty_tree = giwri_domain::TreeRecord::new([])
            .unwrap()
            .digest()
            .to_string();
        let commands: [&[&str]; 11] = [
            &["giwri", "--json", "--project", &root, "status"],
            &["giwri", "--json", "--project", &root, "capture", "status"],
            &["giwri", "--json", "--project", &root, "list", "runs"],
            &["giwri", "--json", "--project", &root, "list", "rituals"],
            &["giwri", "--json", "--project", &root, "report"],
            &["giwri", "--json", "--project", &root, "invoke"],
            &[
                "giwri",
                "--json",
                "--project",
                &root,
                "diff",
                &empty_tree,
                &empty_tree,
            ],
            &[
                "giwri",
                "--json",
                "--project",
                &root,
                "invoke",
                &ritual,
                "--unlinked",
            ],
            &[
                "giwri",
                "--json",
                "--project",
                &root,
                "why",
                "waking",
                waking,
            ],
            &[
                "giwri",
                "--json",
                "--project",
                &root,
                "why",
                "bloodline",
                bloodline,
            ],
            &[
                "giwri",
                "--json",
                "--project",
                &root,
                "publish",
                "b3:00",
                "--to",
                "/tmp/x",
            ],
        ];
        for args in commands {
            let (stdout, _, status) = run_args_with_status(args);
            let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(
                value["error"]["code"], "project_not_initialized",
                "{args:?}: {stdout}"
            );
            assert_eq!(
                format!("{status:?}"),
                format!("{:?}", ExitCode::from(EXIT_FAILURE))
            );
        }
    }

    #[test]
    fn init_writes_a_starter_and_reports_it_and_refuses_a_second_time() {
        let project = tempfile::TempDir::new().unwrap();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "init",
        ]);
        assert!(stdout.starts_with("initialized project '"), "{stdout}");
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "init",
        ]);
        assert_eq!(stdout, "");
        assert!(stderr.contains("never overwrites"), "{stderr}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    #[test]
    fn capture_reports_a_human_summary_and_exits_success() {
        let (project, _) = awaken_project();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "capture",
        ]);
        assert!(stdout.starts_with("captured:"), "{stdout}");
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    #[test]
    fn diff_compares_two_captures_in_human_and_machine_output() {
        let project = tempfile::TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        std::fs::write(project.path().join("notes.txt"), "before").unwrap();
        let (initialized, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "init", "--grant-existing"]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initialized}"
        );
        assert_eq!(stderr, "");

        let capture_tree = || {
            let (stdout, stderr, status) =
                run_args_with_status(&["giwri", "--json", "--project", root, "capture"]);
            assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {stdout}");
            assert_eq!(stderr, "");
            let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            envelope["payload"]["tree"].as_str().unwrap().to_owned()
        };
        let before = capture_tree();
        std::fs::write(project.path().join("notes.txt"), "after\n").unwrap();
        let after = capture_tree();

        let before_bare =
            giwri_domain::ContentRef::from(before.parse::<giwri_domain::ContentDigest>().unwrap())
                .to_string();
        let after_bare =
            giwri_domain::ContentRef::from(after.parse::<giwri_domain::ContentDigest>().unwrap())
                .to_string();
        let (human, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "diff",
            &before_bare,
            &after_bare,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {human}");
        assert_eq!(stderr, "");
        assert!(human.contains("modified \"notes.txt\""), "{human}");
        assert!(human.contains("-before"), "{human}");
        assert!(human.contains("+after"), "{human}");
        assert!(human.contains("No newline at end of file"), "{human}");

        let (machine, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &before,
            &after,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {machine}");
        assert_eq!(stderr, "");
        let envelope: serde_json::Value = serde_json::from_str(&machine).unwrap();
        assert_eq!(envelope["payload"]["version"], 1);
        assert_eq!(envelope["payload"]["before"], before);
        assert_eq!(envelope["payload"]["after"], after);
        assert_eq!(envelope["payload"]["changes"][0]["path"], "notes.txt");
        assert_eq!(envelope["payload"]["changes"][0]["status"], "modified");
        assert_eq!(envelope["payload"]["changes"][0]["content"]["kind"], "text");
    }

    /// A project's runs and Ritual documents are discoverable from the
    /// commands an author reaches for first: `list`, a bare `report`, a bare
    /// `invoke`, and `status`. Each answers from the same recorded history,
    /// and an invocation names the run it made.
    #[test]
    fn runs_and_rituals_are_listed_wherever_an_author_asks_for_them() {
        let (project, ritual) = awaken_project();
        let root = project.path().to_str().unwrap();
        let human = |args: &[&str]| {
            let mut all = vec!["giwri", "--project", root];
            all.extend_from_slice(args);
            let (stdout, stderr, status) = run_raw_args_with_status(&all);
            assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{args:?}: {stderr}");
            assert_eq!(stderr, "", "{args:?}");
            assert!(
                stdout.starts_with(&format!("Project: {root} (explicit)\n")),
                "{args:?} must label the explicit root: {stdout}"
            );
            strip_project_context(stdout)
        };
        let machine = |args: &[&str]| {
            let mut all = vec!["giwri", "--json", "--project", root];
            all.extend_from_slice(args);
            let (stdout, stderr, status) = run_args_with_status(&all);
            assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{args:?}: {stderr}");
            let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(envelope["project"]["root"], root, "{args:?}");
            assert_eq!(envelope["project"]["resolution"], "explicit", "{args:?}");
            envelope["payload"].clone()
        };

        assert_eq!(human(&["list", "runs"]).trim(), "No recorded runs.");
        assert_eq!(human(&["report"]).trim(), "No recorded runs.");
        assert_eq!(
            human(&["list", "rituals"]).trim(),
            "No Ritual documents found."
        );
        assert!(human(&["capture", "status"]).contains("Included:"));
        let _ = machine(&["capture", "status"]);
        assert!(
            !project.path().join(".giwri").exists(),
            "listing creates no state"
        );
        let (_, ritual_error, status_code) =
            run_raw_args_with_status(&["giwri", "--project", root, "ritual", "status", &ritual]);
        assert_eq!(status_code, ExitCode::from(EXIT_FAILURE));
        assert!(
            ritual_error.starts_with(&format!("Project: {root} (explicit)\n")),
            "a post-resolution Ritual status error names its root: {ritual_error}"
        );
        let (ritual_machine_error, _, status_code) = run_raw_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "status",
            &ritual,
        ]);
        assert_eq!(status_code, ExitCode::from(EXIT_FAILURE));
        let error: serde_json::Value = serde_json::from_str(&ritual_machine_error).unwrap();
        assert_eq!(error["project"]["root"], root);
        assert_eq!(error["project"]["resolution"], "explicit");

        // `out` is inside the fixture's Capture grant, so the document is
        // neither unmapped nor warned about when the project is invoked.
        std::fs::create_dir(project.path().join("out")).unwrap();
        std::fs::copy(&ritual, project.path().join("out/build.ritual.toml")).unwrap();
        assert_eq!(human(&["invoke"]).trim(), "out/build.ritual.toml");
        assert_eq!(
            machine(&["list", "rituals"])["rituals"],
            serde_json::json!(["out/build.ritual.toml"])
        );

        let invoked = human(&["invoke", &ritual, "--unsandboxed", "--unlinked"]);
        let pointer = invoked
            .lines()
            .find_map(|line| line.strip_prefix("GraphInstance: "))
            .expect("the invocation names its run");
        let run = pointer.split(' ').next().unwrap();
        assert_eq!(
            pointer,
            format!("{run} (inspect with `giwri report {run}`)")
        );
        assert!(invoked.ends_with(&format!("{pointer}\n")), "{invoked}");

        // Plain output: the standing as `report` words it, the Ritual's name
        // (`ci` in this fixture), then the run's identity.
        let listed = format!("+ succeeded  ci  {run}");
        assert_eq!(human(&["list", "runs"]).trim(), listed);
        // A bare `report` is the same listing as `list runs`.
        assert_eq!(human(&["report"]).trim(), listed);
        assert_eq!(
            machine(&["list", "runs"])["runs"],
            serde_json::json!([{ "id": run }])
        );

        let status = human(&["status"]);
        assert!(
            status.contains(&format!(
                "Recent runs (use `giwri report <graph-instance>`):\n  {listed}\n"
            )),
            "{status}"
        );
        assert!(
            status.contains("Ritual documents:\n  out/build.ritual.toml\n"),
            "{status}"
        );
        assert!(!status.contains("Run history unavailable"), "{status}");
    }

    /// On a color terminal a run's line keeps the colors of its standing, and
    /// a Ritual whose name would trip a styling rule (`mismatch` draws a
    /// warning) is not restyled by that name: the line is exactly the
    /// headline's standing, the Ritual's name, and the identity.
    #[test]
    fn run_lines_keep_their_standing_colors_whatever_the_ritual_is_called() {
        let (project, ritual) = awaken_project();
        let root = project.path().to_str().unwrap();
        let text = std::fs::read_to_string(&ritual)
            .unwrap()
            .replace("name = \"ci\"", "name = \"config_mismatch\"");
        std::fs::write(&ritual, text).unwrap();
        let (invoked, stderr, invoke_status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "invoke",
            &ritual,
            "--unsandboxed",
            "--unlinked",
        ]);
        assert_eq!(invoke_status, ExitCode::from(EXIT_SUCCESS), "{stderr}");
        let run = invoked
            .lines()
            .find_map(|line| line.strip_prefix("GraphInstance: "))
            .and_then(|pointer| pointer.split(' ').next())
            .expect("the invocation names its run")
            .to_owned();

        let colored = |args: &[&str]| -> String {
            let mut all = vec!["giwri", "--project", root];
            all.extend_from_slice(args);
            PRESENTATION.with(|policy| policy.set(PresentationPolicy::styled(true, true)));
            let mut out: Vec<u8> = Vec::new();
            let mut err: Vec<u8> = Vec::new();
            let code = execute_with_policy(&all, &mut out, &mut err);
            PRESENTATION.with(|policy| policy.set(PresentationPolicy::PLAIN));
            assert_eq!(code, ExitCode::from(EXIT_SUCCESS));
            String::from_utf8(out).unwrap()
        };
        let expected =
            format!("\x1b[32m✓ succeeded\x1b[0m  \x1b[1mconfig_mismatch\x1b[0m  {run}\n");

        let listed = colored(&["list", "runs"]);
        assert!(listed.contains(&expected), "{listed}");
        let overview = colored(&["status"]);
        assert!(overview.contains(&format!("  {expected}")), "{overview}");
    }

    /// A bare `invoke` lists Ritual documents, so an option that only means
    /// something for an invocation is a usage mistake rather than ignored.
    #[test]
    fn a_bare_invoke_refuses_options_that_configure_an_execution() {
        let (project, _) = awaken_project();
        let root = project.path().to_str().unwrap();
        for option in [
            &["--entry", "build"][..],
            &["--argument", "a=1"],
            &["--max-in-flight", "3"],
            &["--unsandboxed"],
            &["--secret", "token=TOKEN"],
            &["--history-revision", "revision"],
            &["--unlinked"],
        ] {
            let mut args = vec!["giwri", "--project", root, "invoke"];
            args.extend_from_slice(option);
            let (stdout, stderr, status) = run_args_with_status(&args);
            assert_eq!(status, ExitCode::from(EXIT_USAGE), "{option:?}: {stderr}");
            assert_eq!(stdout, "", "{option:?}");
            assert!(
                stderr.contains("require a Ritual path"),
                "{option:?}: {stderr}"
            );
        }
    }

    /// `status` reports the health its classification found and keeps going
    /// when the run history cannot be read: a refuse policy with unmapped
    /// paths fails the status, and an unreadable history is a note in an
    /// otherwise complete report.
    #[test]
    fn status_reports_unsound_health_and_an_unreadable_run_history() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(
                giwri_grammar::schema_line!(),
                "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"known/\"]\nunmapped = \"refuse\"\n",
            ),
        )
        .unwrap();
        std::fs::create_dir(project.path().join("known")).unwrap();
        std::fs::write(project.path().join("stray.txt"), "unmapped").unwrap();
        let store = project.path().join(".giwri/store");
        std::fs::create_dir_all(store.join("objects")).unwrap();
        std::fs::write(store.join("registry.giwri"), b"not a registry").unwrap();
        let cli = Cli::try_parse_from([
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "status",
        ])
        .unwrap();
        let no_local = crate::local_config::LocalConfigSearch::new(None, None, None);
        let mut out = Vec::new();
        let mut err = Vec::new();

        let status = dispatch_status(&cli, &no_local, &mut out, &mut err);
        let stdout = String::from_utf8(out).unwrap();
        assert_eq!(status, ExitCode::from(EXIT_FAILURE), "{stdout}");
        assert_eq!(err, [] as [u8; 0]);
        assert!(
            stdout.contains("Health: Capture boundary has unmapped paths under refuse policy"),
            "{stdout}"
        );
        assert!(stdout.contains("  none recorded\n"), "{stdout}");
        assert!(stdout.contains("Run history unavailable: "), "{stdout}");
        assert!(stdout.contains("  none found\n"), "{stdout}");
    }

    /// Paths present on only one side are reported as added or deleted, and
    /// an unchanged line inside a changed file is shown as context.
    #[test]
    fn diff_reports_added_deleted_and_unchanged_context_lines() {
        let project = tempfile::TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        // Paths beneath one granted directory, so one created after `init`
        // is still inside the Capture grant.
        let docs = project.path().join("docs");
        std::fs::create_dir(&docs).unwrap();
        std::fs::write(docs.join("gone.txt"), "leaving\n").unwrap();
        std::fs::write(docs.join("notes.txt"), "kept\nold\n").unwrap();
        let (initialized, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "init", "--grant-existing"]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initialized}"
        );
        let before = capture_project_tree(root);
        std::fs::remove_file(docs.join("gone.txt")).unwrap();
        std::fs::write(docs.join("new.txt"), "arriving\n").unwrap();
        std::fs::write(docs.join("notes.txt"), "kept\nnew\n").unwrap();
        let after = capture_project_tree(root);

        let (human, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "diff", &before, &after]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {human}");
        assert!(human.contains("deleted \"docs/gone.txt\"\n"), "{human}");
        assert!(human.contains("-leaving\n"), "{human}");
        assert!(human.contains("added \"docs/new.txt\"\n"), "{human}");
        assert!(human.contains("+arriving\n"), "{human}");
        assert!(human.contains("\n kept\n-old\n+new"), "{human}");

        let (machine, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &before,
            &after,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{machine}");
        let envelope: serde_json::Value = serde_json::from_str(&machine).unwrap();
        let changes = envelope["payload"]["changes"].as_array().unwrap();
        let statuses = changes
            .iter()
            .map(|change| {
                (
                    change["path"].as_str().unwrap(),
                    change["status"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            statuses,
            [
                ("docs/gone.txt", "deleted"),
                ("docs/new.txt", "added"),
                ("docs/notes.txt", "modified")
            ]
        );
        assert!(changes[0]["after"].is_null());
        assert!(changes[1]["before"].is_null());
    }

    /// A store that is present but malformed is refused, not compared as if
    /// it were empty or absent.
    #[test]
    fn diff_refuses_a_malformed_store() {
        let project = tempfile::TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let (initialized, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "init"]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initialized}"
        );
        std::fs::create_dir(project.path().join(".giwri")).unwrap();
        std::fs::write(project.path().join(".giwri/store"), "not a directory").unwrap();
        let empty_tree = giwri_domain::TreeRecord::new([])
            .unwrap()
            .digest()
            .to_string();

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &empty_tree,
            &empty_tree,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE), "{stdout}");
        assert_eq!(stderr, "");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&stdout).unwrap()["error"]["code"],
            "unwritable_engine_substrate",
            "{stdout}"
        );
    }

    #[test]
    fn diff_reports_empty_binary_and_omitted_text_results_explicitly() {
        let project = tempfile::TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        std::fs::create_dir(project.path().join("content")).unwrap();
        std::fs::write(project.path().join("content/binary.bin"), [0, 1, 2]).unwrap();
        std::fs::write(project.path().join("content/large.txt"), "small\n").unwrap();
        let (initialized, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "init", "--grant-existing"]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initialized}"
        );
        let before = capture_project_tree(root);

        let (empty, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "diff", &before, &before]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {empty}");
        assert_eq!(empty.trim(), "No changes.");

        std::fs::write(project.path().join("content/binary.bin"), [0, 1, 3]).unwrap();
        std::fs::write(project.path().join("content/large.txt"), "x".repeat(4097)).unwrap();
        let after = capture_project_tree(root);
        let (human, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "diff", &before, &after]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {human}");
        assert!(human.contains("binary content changed"), "{human}");
        assert!(human.contains("text exceeds byte limit"), "{human}");
        assert!(human.contains("1 details omitted"), "{human}");

        let (machine, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &before,
            &after,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {machine}");
        let envelope: serde_json::Value = serde_json::from_str(&machine).unwrap();
        assert_eq!(envelope["payload"]["truncated"], true);
        assert_eq!(envelope["payload"]["omitted_details"], 1);
        assert_eq!(
            envelope["payload"]["changes"][0]["content"]["kind"],
            "binary"
        );
        assert_eq!(
            envelope["payload"]["changes"][1]["content"]["kind"],
            "omitted"
        );
    }

    #[test]
    fn diff_marks_path_limit_truncation_and_keeps_scanning_the_tree() {
        let project = tempfile::TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        std::fs::create_dir(project.path().join("items")).unwrap();
        std::fs::write(project.path().join("items/seed"), "unchanged").unwrap();
        let (initialized, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "init", "--grant-existing"]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initialized}"
        );
        let before = capture_project_tree(root);
        for index in 0..101 {
            std::fs::write(
                project.path().join(format!("items/change-{index:03}")),
                format!("value {index}\n"),
            )
            .unwrap();
        }
        let after = capture_project_tree(root);

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &before,
            &after,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {stdout}");
        let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(
            envelope["payload"]["changes"].as_array().unwrap().len(),
            100
        );
        assert_eq!(envelope["payload"]["omitted_paths"], 1);
        assert_eq!(envelope["payload"]["truncated"], true);
    }

    #[test]
    fn diff_refuses_malformed_non_tree_missing_and_corrupt_objects() {
        let project = tempfile::TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        std::fs::write(project.path().join("file"), "content").unwrap();
        let (initialized, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "init", "--grant-existing"]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initialized}"
        );
        let tree = capture_project_tree(root);
        std::fs::write(project.path().join("file"), "changed content").unwrap();
        let after = capture_project_tree(root);

        let (malformed, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            "not-a-content-id",
            &tree,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert_eq!(stderr, "");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&malformed).unwrap()["error"]["code"],
            "malformed_content_ref"
        );

        let objects = giwri_store::LocalObjectStore::open_existing(project.path())
            .unwrap()
            .unwrap();
        let content = giwri_store::ContentStore::new(objects);
        let file = content
            .preserve(giwri_domain::DigestDomain::FileContent, b"not a tree")
            .unwrap();
        let wrong_domain = file.digest().to_string();
        let (wrong, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &wrong_domain,
            &after,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert!(wrong.contains("expected a tree"), "{wrong}");

        let missing =
            giwri_domain::ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"missing tree")
                .to_string();
        let (absent, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &missing,
            &after,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert!(absent.contains("no preserved value"), "{absent}");

        let objects = giwri_store::LocalObjectStore::open_existing(project.path())
            .unwrap()
            .unwrap();
        let content = giwri_store::ContentStore::new(objects);
        let tree_digest: giwri_domain::ContentDigest = tree.parse().unwrap();
        let before_tree = content.load_tree(&tree_digest).unwrap();
        let file_digest = *before_tree.lookup("file").unwrap().child();
        let object_path = project
            .path()
            .join(".giwri/store/objects")
            .join(giwri_store::physical_identity(&file_digest).as_str());
        std::fs::write(object_path, b"corrupt bytes").unwrap();
        let (corrupt, _, status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "diff", &tree, &after]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert!(corrupt.contains("content digest"), "{corrupt}");
    }

    #[test]
    fn diff_does_not_create_an_absent_store() {
        let project = tempfile::TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let (initialized, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "init"]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initialized}"
        );
        let empty_tree = giwri_domain::TreeRecord::new([])
            .unwrap()
            .digest()
            .to_string();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &empty_tree,
            &empty_tree,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert_eq!(stderr, "");
        assert!(stdout.contains("no preserved value"), "{stdout}");
        assert!(!project.path().join(".giwri").exists());
    }

    #[cfg(unix)]
    #[test]
    fn diff_renders_symlink_targets_as_utf8_raw_bytes_or_explicit_omissions() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;

        let project = tempfile::TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        std::fs::create_dir(project.path().join("links")).unwrap();
        symlink("../old", project.path().join("links/text")).unwrap();
        symlink(
            std::ffi::OsStr::from_bytes(&[0xff]),
            project.path().join("links/raw"),
        )
        .unwrap();
        symlink("x".repeat(1025), project.path().join("links/large")).unwrap();
        let (initialized, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "init", "--grant-existing"]);
        assert_eq!(
            status,
            ExitCode::from(EXIT_SUCCESS),
            "{stderr}: {initialized}"
        );
        let before = capture_project_tree(root);

        std::fs::remove_file(project.path().join("links/text")).unwrap();
        symlink("../new", project.path().join("links/text")).unwrap();
        std::fs::remove_file(project.path().join("links/raw")).unwrap();
        symlink(
            std::ffi::OsStr::from_bytes(&[0xfe]),
            project.path().join("links/raw"),
        )
        .unwrap();
        std::fs::remove_file(project.path().join("links/large")).unwrap();
        symlink("y".repeat(1025), project.path().join("links/large")).unwrap();
        let after = capture_project_tree(root);

        let (human, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "diff", &before, &after]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {human}");
        assert!(human.contains("../old"), "{human}");
        assert!(human.contains("../new"), "{human}");
        assert!(human.contains("bytes [ff]"), "{human}");
        assert!(human.contains("target omitted (1025 bytes)"), "{human}");

        let (machine, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "diff",
            &before,
            &after,
        ]);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}: {machine}");
        let envelope: serde_json::Value = serde_json::from_str(&machine).unwrap();
        assert_eq!(envelope["payload"]["truncated"], true);
        let changes = envelope["payload"]["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0]["path"], "links/large");
        assert_eq!(changes[0]["before"]["target"]["kind"], "omitted");
        assert_eq!(changes[1]["before"]["target"]["kind"], "bytes");
        assert_eq!(
            changes[1]["before"]["target"]["value"],
            serde_json::json!([255])
        );
        assert_eq!(changes[2]["before"]["target"]["value"], "../old");
    }

    #[test]
    fn capture_reports_a_machine_error_envelope_when_the_project_is_not_initialized() {
        let project = tempfile::TempDir::new().unwrap();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "capture",
        ]);
        assert_eq!(stderr, "");
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "project_not_initialized");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    #[test]
    fn status_dispatches_as_a_read_only_report_without_creating_substrate() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(
                giwri_grammar::schema_line!(),
                "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"known/\"]\n",
            ),
        )
        .unwrap();
        std::fs::create_dir(project.path().join("known")).unwrap();
        std::fs::write(project.path().join("known/file"), "observed nowhere").unwrap();

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "status",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(
            value["payload"]["project_root"],
            project.path().canonicalize().unwrap().display().to_string()
        );
        assert!(
            value["payload"]["capture"]
                .as_str()
                .unwrap()
                .contains("Unmapped:\n")
        );
        assert_eq!(value["payload"]["recent_runs"], serde_json::json!([]));
        assert!(!project.path().join(".giwri").exists());
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    #[test]
    fn status_refusal_is_a_success_envelope_with_a_failure_exit() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(
                giwri_grammar::schema_line!(),
                "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"known/\"]\nunmapped = \"refuse\"\n",
            ),
        )
        .unwrap();
        std::fs::create_dir(project.path().join("known")).unwrap();
        std::fs::create_dir(project.path().join("stray")).unwrap();

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "status",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert!(stderr.is_empty(), "a report carries its facts in its body");
        assert!(
            value.get("error").is_none(),
            "a refusal is not a report error"
        );
        assert!(
            value["payload"]["capture"]
                .as_str()
                .unwrap()
                .contains("stray")
        );
        assert_eq!(value["payload"]["recent_runs"], serde_json::json!([]));
        assert!(!project.path().join(".giwri").exists());
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    #[test]
    fn status_surfaces_a_machine_local_config_read_error() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(
                giwri_grammar::schema_line!(),
                "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = []\n",
            ),
        )
        .unwrap();
        let cli = Cli::try_parse_from([
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "status",
        ])
        .unwrap();
        let absent_local = project.path().join("missing-local-config.toml");
        let search = crate::local_config::LocalConfigSearch::new(Some(absent_local), None, None);
        let mut out = Vec::new();
        let mut err = Vec::new();

        let status = dispatch_status(&cli, &search, &mut out, &mut err);
        let stdout = String::from_utf8(out).unwrap();
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(err, [] as [u8; 0]);
        assert_eq!(value["error"]["code"], "unreadable_file");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    /// `capture status` reads the same machine-local configuration `status`
    /// does, and a stated file that is not there is refused the same way.
    #[test]
    fn capture_status_surfaces_a_machine_local_config_read_error() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(
                giwri_grammar::schema_line!(),
                "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = []\n",
            ),
        )
        .unwrap();
        let cli = Cli::try_parse_from([
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "capture",
            "status",
        ])
        .unwrap();
        let absent_local = project.path().join("missing-local-config.toml");
        let search = crate::local_config::LocalConfigSearch::new(Some(absent_local), None, None);
        let mut out = Vec::new();
        let mut err = Vec::new();

        let status = dispatch_capture_status(&cli, &search, &mut out, &mut err);
        let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(err, [] as [u8; 0]);
        assert_eq!(value["error"]["code"], "unreadable_file");
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
    }

    /// A project whose `giwri.toml` marks the root but does not parse is
    /// refused by both status reports, not classified as if it granted
    /// nothing.
    #[test]
    fn status_reports_refuse_a_project_document_that_does_not_parse() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "not = [a project").unwrap();
        let root = project.path().to_str().unwrap();
        for command in [&["status"][..], &["capture", "status"]] {
            let mut args = vec!["giwri", "--json", "--project", root];
            args.extend_from_slice(command);
            let (stdout, stderr, status) = run_args_with_status(&args);
            assert_eq!(
                status,
                ExitCode::from(EXIT_FAILURE),
                "{command:?}: {stdout}"
            );
            assert_eq!(stderr, "", "{command:?}");
            let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(value["error"]["code"], "syntax", "{command:?}: {stdout}");
            assert!(
                value["error"]["message"]
                    .as_str()
                    .unwrap()
                    .starts_with("giwri.toml: invalid TOML"),
                "{command:?}: {stdout}"
            );
        }
    }

    /// `list runs` over a run history that cannot be read is refused rather
    /// than answered as if no run had been recorded.
    #[test]
    fn list_runs_refuses_an_unreadable_run_history() {
        let (project, _) = awaken_project();
        let store = project.path().join(".giwri/store");
        std::fs::create_dir_all(store.join("objects")).unwrap();
        std::fs::write(store.join("registry.giwri"), b"not a registry").unwrap();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "list",
            "runs",
        ]);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE), "{stdout}");
        assert_eq!(stderr, "");
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "unreadable_file", "{stdout}");
    }

    /// `report --latest` answers exactly as `report <id>` does for the run
    /// that `list runs` lists first, human and `--json`, with and without
    /// `--verbose`. A project with no recorded run is refused with a failing
    /// exit and creates nothing, and `--verbose` without a selection is a
    /// usage error.
    #[test]
    fn report_latest_answers_as_the_newest_run_id_would() {
        let (project, ritual) = awaken_project();
        let root = project.path().to_str().unwrap();
        let answer = |args: &[&str], json: bool| {
            let mut all = vec!["giwri"];
            if json {
                all.push("--json");
            }
            all.extend_from_slice(&["--project", root]);
            all.extend_from_slice(args);
            run_args_with_status(&all)
        };

        // No run yet: refused under both forms, and nothing is created.
        let (stdout, stderr, status) = answer(&["report", "--latest"], true);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE), "{stdout}");
        assert_eq!(stderr, "");
        let envelope: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(envelope["error"]["code"], "no_recorded_run", "{stdout}");
        let (stdout, stderr, status) = answer(&["report", "--latest"], false);
        assert_eq!(status, ExitCode::from(EXIT_FAILURE));
        assert_eq!(stdout, "");
        assert!(stderr.contains("no recorded run"), "{stderr}");
        assert!(
            !project.path().join(".giwri").exists(),
            "refusing creates no state"
        );

        let invoke = || {
            let (stdout, stderr, status) = run_raw_args_with_status(&[
                "giwri",
                "--project",
                root,
                "invoke",
                &ritual,
                "--unsandboxed",
                "--unlinked",
            ]);
            assert_eq!(status, ExitCode::from(EXIT_SUCCESS), "{stderr}");
            stdout
                .lines()
                .find_map(|line| line.strip_prefix("GraphInstance: "))
                .and_then(|pointer| pointer.split(' ').next())
                .expect("the invocation names its run")
                .to_owned()
        };
        let older = invoke();
        let newest = invoke();
        assert_ne!(older, newest);

        let (listed, _, status) = answer(&["list", "runs"], true);
        assert_eq!(status, ExitCode::from(EXIT_SUCCESS));
        let listing: serde_json::Value = serde_json::from_str(&listed).unwrap();
        assert_eq!(listing["payload"]["runs"][0]["id"], newest.as_str());

        for json in [false, true] {
            for verbose in [&[][..], &["--verbose"][..]] {
                let by_id = {
                    let mut args = vec!["report", newest.as_str()];
                    args.extend_from_slice(verbose);
                    answer(&args, json)
                };
                let latest = {
                    let mut args = vec!["report", "--latest"];
                    args.extend_from_slice(verbose);
                    answer(&args, json)
                };
                assert_eq!(latest.2, ExitCode::from(EXIT_SUCCESS), "json={json}");
                assert_eq!(latest, by_id, "json={json} verbose={verbose:?}");
                assert!(latest.0.contains(&newest), "json={json}: {}", latest.0);
                assert!(!latest.0.contains(&older), "json={json}: {}", latest.0);
            }
        }

        for json in [false, true] {
            let (stdout, stderr, status) = answer(&["report", "--verbose"], json);
            assert_eq!(status, ExitCode::from(EXIT_USAGE), "json={json}");
            assert_eq!(stdout, "", "json={json}");
            assert!(stderr.contains("error:"), "json={json}: {stderr}");
        }
    }

    #[test]
    fn status_does_not_change_objects_in_an_existing_substrate() {
        fn count_files(path: &std::path::Path) -> usize {
            let entries = std::fs::read_dir(path).expect("the store namespace is readable");
            entries
                .map(|entry| entry.unwrap().path())
                .map(|entry| {
                    if entry.is_dir() {
                        count_files(&entry)
                    } else {
                        1
                    }
                })
                .sum()
        }

        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(
                giwri_grammar::schema_line!(),
                "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"known/\"]\n",
            ),
        )
        .unwrap();
        std::fs::create_dir(project.path().join("known")).unwrap();
        std::fs::write(project.path().join("known/file"), "durable content").unwrap();
        let root = project.path().to_str().unwrap();
        let (_, stderr, capture_status) =
            run_args_with_status(&["giwri", "--project", root, "capture"]);
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{capture_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
        let objects = project.path().join(".giwri/store/objects");
        let before = count_files(&objects);
        assert!(before > 0, "Capture made immutable objects");

        let (_, stderr, status) = run_args_with_status(&["giwri", "--project", root, "status"]);
        assert_eq!(stderr, "");
        assert_eq!(count_files(&objects), before);
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    #[test]
    fn init_grant_existing_maps_the_root_and_an_empty_init_keeps_its_empty_grant() {
        let populated = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(populated.path().join("src")).unwrap();
        std::fs::write(populated.path().join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(populated.path().join("README.md"), "project").unwrap();
        let root = populated.path().to_str().unwrap();
        let (_, stderr, init_status) =
            run_args_with_status(&["giwri", "--project", root, "init", "--grant-existing"]);
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{init_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
        let (stdout, stderr, status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "capture", "status"]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(stderr, "");
        assert_eq!(value["project"]["root"], root);
        assert_eq!(value["project"]["resolution"], "explicit");
        assert_eq!(value["payload"]["unmapped"], serde_json::json!([]));
        assert_eq!(value["payload"]["unmatched"], serde_json::json!([]));
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );

        std::fs::write(populated.path().join("later.txt"), "later").unwrap();
        let (stdout, _, status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "capture", "status"]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(
            value["payload"]["unmapped"],
            serde_json::json!(["later.txt"])
        );
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );

        let empty = tempfile::TempDir::new().unwrap();
        let empty_root = empty.path().to_str().unwrap();
        let (_, stderr, init_status) =
            run_args_with_status(&["giwri", "--project", empty_root, "init"]);
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{init_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
        std::fs::write(empty.path().join("later.txt"), "still outside empty grant").unwrap();
        let (stdout, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            empty_root,
            "capture",
            "status",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["payload"]["unmapped"], serde_json::json!([]));
        assert_eq!(value["payload"]["unmatched"], serde_json::json!([]));
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    #[test]
    fn init_leaves_a_populated_root_ungranted_by_default() {
        let populated = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(populated.path().join("src")).unwrap();
        std::fs::write(populated.path().join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(populated.path().join("README.md"), "project").unwrap();
        std::fs::write(populated.path().join("credentials.json"), "secret").unwrap();
        let root = populated.path().to_str().unwrap();

        let (stdout, stderr, status) = run_args_with_status(&["giwri", "--project", root, "init"]);
        assert!(stdout.contains("Capture grant is empty"), "{stdout}");
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
        let manifest = std::fs::read_to_string(populated.path().join("giwri.toml")).unwrap();
        let config = giwri_grammar::ProjectConfig::parse(&manifest).unwrap();
        assert_eq!(
            config.capture.include,
            [] as [giwri_grammar::CapturePattern; 0]
        );
        assert_eq!(
            config.capture.exclude,
            [] as [giwri_grammar::CapturePattern; 0]
        );

        let (stdout, stderr, status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "capture", "status"]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        assert!(value["payload"]["empty_grant"].as_bool().unwrap());
        let included = value["payload"]["included"].as_array().unwrap();
        assert_eq!(included.len(), 1);
        assert_eq!(included[0]["path"], "giwri.toml");
        assert!(included[0]["reserved"].as_bool().unwrap());
        let excluded = value["payload"]["excluded"].as_array().unwrap();
        assert_eq!(excluded.len(), 3);
        let paths = excluded
            .iter()
            .map(|entry| entry["path"].as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            paths,
            ["README.md", "credentials.json", "src"]
                .into_iter()
                .collect()
        );
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    #[test]
    fn status_uses_the_ordinary_schema_and_observation_error_paths() {
        let old = tempfile::TempDir::new().unwrap();
        std::fs::write(
            old.path().join("giwri.toml"),
            "giwri_schema = \"0.3.1\"\n[project]\nname = \"old\"\n",
        )
        .unwrap();
        let (stdout, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            old.path().to_str().unwrap(),
            "status",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "unsupported_schema_version");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt as _;
            let project = tempfile::TempDir::new().unwrap();
            std::fs::write(
                project.path().join("giwri.toml"),
                concat!(
                    giwri_grammar::schema_line!(),
                    "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                    "[capture]\ninclude = []\n",
                ),
            )
            .unwrap();
            std::fs::write(
                project
                    .path()
                    .join(std::ffi::OsString::from_vec(vec![0xFF, b'x'])),
                "unnameable",
            )
            .unwrap();
            let (stdout, stderr, status) = run_args_with_status(&[
                "giwri",
                "--json",
                "--project",
                project.path().to_str().unwrap(),
                "status",
            ]);
            let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(stderr, "");
            assert_eq!(value["error"]["code"], "capture_observation_failed");
            assert_eq!(
                format!("{status:?}"),
                format!("{:?}", ExitCode::from(EXIT_FAILURE))
            );
        }
    }

    /// `capture` parses the very `giwri.toml` that carries a useless
    /// narrowing, so the warning it implies must surface exactly the way the
    /// static commands surface it: a `warning:` stderr line in human mode,
    /// and the envelope's `warnings` array under `--json` — with the exit
    /// code untouched either way.
    #[test]
    fn capture_surfaces_a_useless_narrowing_in_both_modes() {
        let (project, _) = awaken_project();
        std::fs::write(project.path().join("giwri.toml"), USELESS_NARROWING).unwrap();
        let root = project.path().to_str().unwrap();

        let (stdout, stderr, status) =
            run_args_with_status(&["giwri", "--project", root, "capture"]);
        assert!(
            stderr.starts_with("warning: capture.exclude[0]:"),
            "human mode prints the warning ahead of the report: {stderr:?}"
        );
        assert!(stdout.starts_with("captured:"), "{stdout}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS)),
            "a warning never shifts the exit code"
        );

        let (json_stdout, json_stderr, json_status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "capture"]);
        assert!(json_stderr.is_empty(), "--json reports on stdout only");
        let value: serde_json::Value = serde_json::from_str(&json_stdout).unwrap();
        assert_eq!(value["warnings"][0]["code"], "exclude_covered_by_exclude");
        assert_eq!(value["warnings"][0]["location"], "capture.exclude[0]");
        assert!(
            value["payload"]["tree"]
                .as_str()
                .unwrap()
                .starts_with("tree:")
        );
        assert_eq!(
            format!("{json_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    /// `invoke` reads `--project` as the project root, and that root's
    /// `giwri.toml` is the same configuration `capture` narrows by — so a
    /// useless narrowing it carries is seeded into `invoke`'s own warning
    /// channel and rides its envelope.
    #[test]
    fn awaken_seeds_capture_warnings_from_the_project_root_configuration() {
        let (project, ritual) = awaken_project();
        std::fs::write(project.path().join("giwri.toml"), USELESS_NARROWING).unwrap();
        let root = project.path().to_str().unwrap();

        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            root,
            "invoke",
            &ritual,
            "--unsandboxed",
            "--unlinked",
        ]);
        assert!(
            stderr.starts_with("warning: capture.exclude[0]:"),
            "human mode prints the warning ahead of the report: {stderr:?}"
        );
        assert!(stdout.starts_with("ritual succeeded\n"), "{stdout}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS)),
            "a warning never shifts the exit code"
        );

        let (json_stdout, json_stderr, json_status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            root,
            "invoke",
            &ritual,
            "--unsandboxed",
            "--unlinked",
        ]);
        assert!(json_stderr.is_empty(), "--json reports on stdout only");
        let value: serde_json::Value = serde_json::from_str(&json_stdout).unwrap();
        assert_eq!(value["warnings"][0]["code"], "exclude_covered_by_exclude");
        assert_eq!(value["payload"]["visits"][0]["disposition"], "resolved");
        assert_eq!(
            format!("{json_status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    /// A configuration that narrows nothing warns of nothing: an initialized
    /// root whose `giwri.toml` carries a plain grant and no exclude at all
    /// runs `invoke` with an empty warning channel. (A root with no
    /// `giwri.toml` at all is
    /// not a quieter case of this — it is an uninitialized project, refused
    /// as `project_not_initialized` and pinned by
    /// [`project_commands_refuse_an_uninitialized_explicit_root`].)
    #[test]
    fn awaken_with_no_capture_narrowing_runs_with_no_warnings() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(
            project.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent.toml\", \"out\", \"r.toml\"]\n"),
        )
        .unwrap();
        let ritual = concat!(
            giwri_grammar::schema_line!(),
            "\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
        );
        let path = project.path().join("r.toml");
        std::fs::write(&path, ritual).unwrap();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "invoke",
            path.to_str().unwrap(),
            "--unsandboxed",
            "--unlinked",
        ]);
        assert!(stdout.starts_with("ritual succeeded\n"), "{stdout}");
        assert!(stderr.is_empty(), "no narrowing, nothing to warn about");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    /// A `giwri.toml` that resolves the project (the marker exists) but will
    /// not load fails the Capture through the same reporting path that
    /// carries its warnings, with the loader's own located code.
    #[test]
    fn capture_with_a_malformed_configuration_is_a_located_error_envelope() {
        let project = tempfile::TempDir::new().unwrap();
        std::fs::write(project.path().join("giwri.toml"), "giwri_schema = ").unwrap();
        let root = project.path().to_str().unwrap();
        let (stdout, _, status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "capture"]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "syntax", "{stdout}");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    /// A `giwri.toml` that is present but will not load fails the `invoke`
    /// invocation the same way it fails `capture`: the existing load error
    /// speaks, before any execution begins.
    #[test]
    fn awaken_refuses_a_project_configuration_that_will_not_load() {
        let (project, ritual) = awaken_project();
        std::fs::write(project.path().join("giwri.toml"), "giwri_schema = ").unwrap();
        let (stdout, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "invoke",
            &ritual,
            "--unsandboxed",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "syntax");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    #[test]
    fn publish_reports_a_human_summary_and_exits_success_when_created() {
        let (project, _) = awaken_project();
        let (capture_stdout, _, _) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "capture",
        ]);
        let tree =
            serde_json::from_str::<serde_json::Value>(&capture_stdout).unwrap()["payload"]["tree"]
                .as_str()
                .unwrap()
                .to_owned();
        let destination = tempfile::TempDir::new().unwrap();
        let target = destination.path().join("out");
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "publish",
            &tree,
            "--to",
            target.to_str().unwrap(),
        ]);
        assert!(stdout.starts_with("published: created"), "{stdout}");
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_SUCCESS))
        );
    }

    #[test]
    fn publish_exits_failure_when_the_destination_collides_without_erroring() {
        let (project, _) = awaken_project();
        let (capture_stdout, _, _) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "capture",
        ]);
        let tree =
            serde_json::from_str::<serde_json::Value>(&capture_stdout).unwrap()["payload"]["tree"]
                .as_str()
                .unwrap()
                .to_owned();
        let destination = tempfile::TempDir::new().unwrap();
        std::fs::write(destination.path().join("giwri.toml"), "occupied").unwrap();
        let (stdout, stderr, status) = run_args_with_status(&[
            "giwri",
            "--project",
            project.path().to_str().unwrap(),
            "publish",
            &tree,
            "--to",
            destination.path().to_str().unwrap(),
        ]);
        assert!(stdout.starts_with("refused:"), "{stdout}");
        assert_eq!(stderr, "");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }

    #[test]
    fn publish_exits_failure_on_a_malformed_content_ref() {
        let (project, _) = awaken_project();
        let (stdout, _, status) = run_args_with_status(&[
            "giwri",
            "--json",
            "--project",
            project.path().to_str().unwrap(),
            "publish",
            "not-a-digest",
            "--to",
            "out",
        ]);
        let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(value["error"]["code"], "malformed_content_ref");
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", ExitCode::from(EXIT_FAILURE))
        );
    }
}

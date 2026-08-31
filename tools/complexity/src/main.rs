//! Report-only modified and classic cyclomatic complexity, per function.
//!
//! `rust-code-analysis` computes *classic* cyclomatic complexity, which charges
//! one decision per `match` arm — a flat dispatch table then scores as high as
//! deeply nested code, which is a measure of size rather than difficulty. This
//! tool adds **modified** cyclomatic (McCabe's variant, the same one corpbook's
//! ESLint config uses as `variant: "modified"`): a whole `match` counts as one
//! decision, not one per arm. It emits one JSON object per function so
//! `scripts/complexity.sh` can merge it with the cognitive metric and rank.
//!
//! It is a measurement of the code, never a gate on it: nothing here judges a
//! complexity number. It does, however, fail loudly when it could not *measure*
//! — an unwalkable directory, an unreadable or unparsable file, or a write that
//! did not land — because a silently truncated dataset is worse than none:
//! `scripts/complexity.sh` treats this stream as its base dataset, and a
//! missing hotspot reads exactly like an absent one. Review finding TOOL-F2.

use proc_macro2::Span;
use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;
use syn::visit::{self, Visit};
use syn::{Expr, ImplItemFn, ItemFn, TraitItemFn};
use walkdir::WalkDir;

/// The decision counts of one function body.
#[derive(Default)]
struct Decisions {
    /// Classic McCabe: one per `match` arm, plus every other branch.
    classic: u32,
    /// Modified McCabe: one per `match` *expression*, plus every other branch.
    modified: u32,
}

/// Walks one function's body counting decision points, without descending into
/// nested `fn` items (those are reported as their own functions).
struct Counter {
    d: Decisions,
}

impl Counter {
    fn new() -> Self {
        Self {
            d: Decisions {
                classic: 0,
                modified: 0,
            },
        }
    }

    fn both(&mut self, n: u32) {
        self.d.classic += n;
        self.d.modified += n;
    }
}

impl<'ast> Visit<'ast> for Counter {
    // A nested `fn` item is its own function; do not fold its decisions here.
    fn visit_item_fn(&mut self, _: &'ast ItemFn) {}

    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::If(_) => self.both(1),
            Expr::While(_) | Expr::ForLoop(_) => self.both(1),
            Expr::Binary(b) if matches!(b.op, syn::BinOp::And(_) | syn::BinOp::Or(_)) => {
                self.both(1);
            }
            Expr::Try(_) => self.both(1),
            Expr::Match(m) => {
                // Classic: one decision per arm. Modified: one for the whole
                // match — the dispatch is a single decision to read.
                self.d.classic += m.arms.len() as u32;
                self.d.modified += 1;
                // A guard (`arm if cond =>`) is an extra condition either way.
                let guards = m.arms.iter().filter(|a| a.guard.is_some()).count() as u32;
                self.both(guards);
            }
            _ => {}
        }
        visit::visit_expr(self, expr);
    }
}

/// One reported function.
struct Record {
    name: String,
    line: usize,
    classic: u32,
    modified: u32,
    sloc: usize,
}

fn measure(name: &str, sig_span: Span, body_span: Span, block: &syn::Block) -> Record {
    let mut counter = Counter::new();
    counter.visit_block(block);
    // Cyclomatic complexity is 1 + the number of decision points.
    let classic = counter.d.classic + 1;
    let modified = counter.d.modified + 1;
    let start = sig_span.start().line;
    let end = body_span.end().line;
    Record {
        name: name.to_owned(),
        line: start,
        classic,
        modified,
        sloc: end.saturating_sub(start) + 1,
    }
}

/// Collects every function, method, and default trait-method in one file.
struct FileFns {
    records: Vec<Record>,
}

impl<'ast> Visit<'ast> for FileFns {
    fn visit_item_fn(&mut self, f: &'ast ItemFn) {
        self.records.push(measure(
            &f.sig.ident.to_string(),
            f.sig.fn_token.span,
            f.block.brace_token.span.join(),
            &f.block,
        ));
        // Recurse for nested fns/closures declared as items inside this one.
        visit::visit_item_fn(self, f);
    }

    fn visit_impl_item_fn(&mut self, f: &'ast ImplItemFn) {
        self.records.push(measure(
            &f.sig.ident.to_string(),
            f.sig.fn_token.span,
            f.block.brace_token.span.join(),
            &f.block,
        ));
        visit::visit_impl_item_fn(self, f);
    }

    fn visit_trait_item_fn(&mut self, f: &'ast TraitItemFn) {
        if let Some(block) = &f.default {
            self.records.push(measure(
                &f.sig.ident.to_string(),
                f.sig.fn_token.span,
                block.brace_token.span.join(),
                block,
            ));
        }
        visit::visit_trait_item_fn(self, f);
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out
}

/// What one scan could not measure. Every count here is a hole in the dataset.
#[derive(Default, PartialEq, Eq, Debug)]
struct Failures {
    /// Directory entries `walkdir` could not yield (permissions, loops, races).
    walk: usize,
    /// `.rs` files that could not be read.
    unreadable: usize,
    /// `.rs` files that could not be parsed as Rust.
    unparsable: usize,
}

impl Failures {
    fn total(&self) -> usize {
        self.walk + self.unreadable + self.unparsable
    }

    /// The one-line account of an incomplete scan, or `None` when it was whole.
    fn summary(&self) -> Option<String> {
        if self.total() == 0 {
            return None;
        }
        Some(format!(
            "giwri-complexity: incomplete scan — {} unwalkable director{}, {} unreadable file{}, \
             {} unparsable file{}; the emitted records are not the whole workspace",
            self.walk,
            if self.walk == 1 { "y" } else { "ies" },
            self.unreadable,
            if self.unreadable == 1 { "" } else { "s" },
            self.unparsable,
            if self.unparsable == 1 { "" } else { "s" },
        ))
    }
}

/// Walks `roots`, writing one JSON record per function to `out` and one
/// diagnostic per failure to `err`. Returns what it could not measure, or the
/// write error that stopped it — an unwritable stream loses records silently
/// otherwise, so it ends the scan rather than being counted.
fn scan(
    roots: &[String],
    out: &mut impl std::io::Write,
    err: &mut impl std::io::Write,
) -> std::io::Result<Failures> {
    let mut failures = Failures::default();
    for root in roots {
        for entry in WalkDir::new(root) {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    failures.walk += 1;
                    writeln!(err, "giwri-complexity: cannot walk: {e}")?;
                    continue;
                }
            };
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = match std::fs::read_to_string(path) {
                Ok(text) => text,
                Err(e) => {
                    failures.unreadable += 1;
                    writeln!(err, "giwri-complexity: cannot read {}: {e}", path.display())?;
                    continue;
                }
            };
            let ast = match syn::parse_file(&text) {
                Ok(ast) => ast,
                Err(e) => {
                    failures.unparsable += 1;
                    writeln!(
                        err,
                        "giwri-complexity: cannot parse {}: {e}",
                        path.display()
                    )?;
                    continue;
                }
            };
            let mut fns = FileFns {
                records: Vec::new(),
            };
            fns.visit_file(&ast);
            let rel = relative(path);
            for r in fns.records {
                writeln!(
                    out,
                    "{{\"file\":\"{}\",\"name\":\"{}\",\"line\":{},\"classic\":{},\"modified\":{},\"sloc\":{}}}",
                    json_escape(&rel),
                    json_escape(&r.name),
                    r.line,
                    r.classic,
                    r.modified,
                    r.sloc
                )?;
            }
        }
    }
    out.flush()?;
    Ok(failures)
}

fn main() -> ExitCode {
    let roots: Vec<String> = std::env::args().skip(1).collect();
    let roots = if roots.is_empty() {
        vec!["crates".to_owned()]
    } else {
        roots
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let stderr = std::io::stderr();
    let mut err = stderr.lock();
    // The redirect in `scripts/complexity.sh` is to a file, not a pipe, so a
    // write failure here is a lost record and never an early-closing reader.
    match scan(&roots, &mut out, &mut err) {
        Err(e) => {
            let _ = writeln!(err, "giwri-complexity: writing records failed: {e}");
            ExitCode::FAILURE
        }
        Ok(failures) => match failures.summary() {
            None => ExitCode::SUCCESS,
            Some(summary) => {
                let _ = writeln!(err, "{summary}");
                ExitCode::FAILURE
            }
        },
    }
}

/// The path from the `crates/` (or `tools/`) segment on, for brevity.
fn relative(path: &Path) -> String {
    let full = path.to_string_lossy();
    for anchor in ["crates/", "tools/"] {
        if let Some(idx) = full.find(anchor) {
            return full[idx..].to_owned();
        }
    }
    full.into_owned()
}

#[cfg(test)]
mod tests {
    use super::{scan, Failures};
    use std::io::Write;

    /// A writer that fails on its first write, standing in for a lost stream.
    struct Broken;

    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("stream gone"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("giwri-complexity-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    #[test]
    fn a_whole_scan_reports_no_failures_and_emits_records() {
        let dir = scratch("whole");
        std::fs::write(
            dir.join("a.rs"),
            "fn f(x: bool) -> u32 { if x { 1 } else { 2 } }\n",
        )
        .expect("write");
        std::fs::write(dir.join("notrust.txt"), "ignored").expect("write");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let failures =
            scan(&[dir.to_string_lossy().into_owned()], &mut out, &mut err).expect("scan");
        assert_eq!(failures, Failures::default());
        assert!(failures.summary().is_none());
        let text = String::from_utf8(out).expect("utf8");
        assert_eq!(text.lines().count(), 1);
        assert!(text.contains("\"name\":\"f\""), "{text}");
        assert!(text.contains("\"modified\":2"), "{text}");
        assert!(err.is_empty());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn an_unparsable_file_is_counted_diagnosed_and_summarized() {
        let dir = scratch("unparsable");
        std::fs::write(dir.join("bad.rs"), "fn (((").expect("write");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let failures =
            scan(&[dir.to_string_lossy().into_owned()], &mut out, &mut err).expect("scan");
        assert_eq!(failures.unparsable, 1);
        assert_eq!(failures.total(), 1);
        let diagnostic = String::from_utf8(err).expect("utf8");
        assert!(diagnostic.contains("cannot parse"), "{diagnostic}");
        let summary = failures.summary().expect("summary");
        assert!(summary.contains("1 unparsable file;"), "{summary}");
        assert!(summary.contains("0 unreadable files"), "{summary}");
        assert!(out.is_empty());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn a_missing_root_counts_as_an_unwalkable_directory() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let failures = scan(
            &["giwri-complexity-no-such-root".to_owned()],
            &mut out,
            &mut err,
        )
        .expect("scan");
        assert_eq!(failures.walk, 1);
        let summary = failures.summary().expect("summary");
        assert!(summary.contains("1 unwalkable directory"), "{summary}");
        assert!(String::from_utf8(err)
            .expect("utf8")
            .contains("cannot walk"));
    }

    #[test]
    fn a_failed_record_write_ends_the_scan_as_an_error() {
        let dir = scratch("broken");
        std::fs::write(dir.join("a.rs"), "fn f() {}\n").expect("write");
        let mut err = Vec::new();
        let e = scan(&[dir.to_string_lossy().into_owned()], &mut Broken, &mut err)
            .expect_err("write failure must not be swallowed");
        assert_eq!(e.to_string(), "stream gone");
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn plural_wording_matches_the_counts() {
        let many = Failures {
            walk: 2,
            unreadable: 2,
            unparsable: 2,
        };
        let summary = many.summary().expect("summary");
        assert!(summary.contains("2 unwalkable directories"), "{summary}");
        assert!(summary.contains("2 unreadable files"), "{summary}");
        assert!(summary.contains("2 unparsable files"), "{summary}");
    }
}

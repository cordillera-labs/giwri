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
//! It is a measurement, never a gate; it does not fail.

use proc_macro2::Span;
use std::io::Write as _;
use std::path::Path;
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
    file: String,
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
        file: String::new(),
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

fn main() {
    let roots: Vec<String> = std::env::args().skip(1).collect();
    let roots = if roots.is_empty() {
        vec!["crates".to_owned()]
    } else {
        roots
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for root in roots {
        for entry in WalkDir::new(&root).into_iter().filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let Ok(ast) = syn::parse_file(&text) else {
                continue;
            };
            let mut fns = FileFns {
                records: Vec::new(),
            };
            fns.visit_file(&ast);
            let rel = relative(path);
            for r in fns.records {
                let _ = writeln!(
                    out,
                    "{{\"file\":\"{}\",\"name\":\"{}\",\"line\":{},\"classic\":{},\"modified\":{},\"sloc\":{}}}",
                    json_escape(&rel),
                    json_escape(&r.name),
                    r.line,
                    r.classic,
                    r.modified,
                    r.sloc
                );
            }
        }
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

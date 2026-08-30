//! GIWRI repository-specific lints.
//!
//! Each lint here is the mechanized residue of a review finding: a defect a
//! reviewer actually found, restated as a rule the compiler can hold, with the
//! motivating incident cited on the lint. This library sits one tier above
//! `scripts/architecture-check.sh`: rules land here exactly when they need
//! type information that a textual check cannot see.
//!
//! Sanctioned exceptions are spelled beside the code they excuse:
//!
//! ```text
//! #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
//! ```
//!
//! which is inert under ordinary builds and greppable, so every deliberate
//! discard carries its justification where a reviewer will read it.

#![feature(rustc_private)]
#![warn(unused_extern_crates)]

extern crate rustc_ast;
extern crate rustc_hir;
extern crate rustc_lint;
extern crate rustc_middle;
extern crate rustc_session;
extern crate rustc_span;

use clippy_utils::diagnostics::span_lint_and_help;
use rustc_ast::LitKind;
use rustc_hir::def::Res;
use rustc_hir::{Expr, ExprKind, LetStmt, PatKind};
use rustc_lint::{LateContext, LateLintPass, LintStore};
use rustc_middle::ty::Ty;
use rustc_session::declare_lint_pass;
use rustc_span::def_id::DefId;
use rustc_span::sym;

dylint_linting::dylint_library!();

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags `let _ = <expr>;` where the discarded value is a storage or
    /// effect outcome — a `Result` whose error type is `giwri_store`'s
    /// `StoreError` or `std::io::Error` — or a verification report that was
    /// constructed and never consulted.
    ///
    /// ### Why is this bad?
    ///
    /// A discarded storage `Result` turns "the write failed" into "nothing
    /// happened", and a discarded I/O `Result` on an output stream lets a
    /// truncated stream report success. PR #40 review finding CWD-F1 found
    /// exactly this: `--events` NDJSON writes discarded through `let _ =`,
    /// so a consumer could not distinguish a complete stream from one cut
    /// off by a broken pipe.
    ///
    /// ### Known problems
    ///
    /// `drop(expr)` is deliberately not flagged: it is the repository's
    /// explicit, documented opportunistic-discard idiom.
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// let _ = store.preserve(domain, bytes);
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// store.preserve(domain, bytes)?;
    /// // or, with the justification stated:
    /// #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
    /// let _ = store.preserve(domain, bytes); // justification: ...
    /// ```
    pub DISCARDED_STORAGE_RESULT,
    Deny,
    "a storage, effect, or verification outcome discarded with `let _ =`"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags `std::env::var(..)` / `var_os(..)` results resolved with
    /// `unwrap_or_default()` or `unwrap_or(<empty string>)`.
    ///
    /// ### Why is this bad?
    ///
    /// Absent configuration silently becomes present-and-empty, so a missing
    /// variable flows onward as a real — empty — value instead of being
    /// handled as absent. (Ported from the corpbook ESLint rule
    /// `no-empty-string-env-fallback`.)
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// let key = std::env::var("GIWRI_SANDBOX_HELPER").unwrap_or_default();
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// let key = std::env::var("GIWRI_SANDBOX_HELPER").ok();
    /// ```
    pub ENV_EMPTY_FALLBACK,
    Deny,
    "an environment variable read whose absence collapses into an empty string"
}

declare_lint_pass!(GiwriLints => [DISCARDED_STORAGE_RESULT, ENV_EMPTY_FALLBACK]);

#[unsafe(no_mangle)]
pub fn register_lints(sess: &rustc_session::Session, lint_store: &mut LintStore) {
    dylint_linting::init_config(sess);
    lint_store.register_lints(&[DISCARDED_STORAGE_RESULT, ENV_EMPTY_FALLBACK]);
    lint_store.register_late_pass(|_| Box::new(GiwriLints));
}

/// Whether `did` is the item `name` defined in the crate `krate`.
fn is_item(cx: &LateContext<'_>, did: DefId, krate: &str, name: &str) -> bool {
    cx.tcx.crate_name(did.krate).as_str() == krate && cx.tcx.item_name(did).as_str() == name
}

/// Whether `ty` is an error type whose discard hides a failed effect.
fn is_effect_error(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    is_item(cx, adt.did(), "giwri_store", "StoreError")
        || cx.tcx.def_path_str(adt.did()) == "std::io::Error"
}

/// Whether `ty` is a verification report whose construction promises a
/// consultation.
fn is_verification_report(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    [
        ("giwri_store", "VerificationReport"),
        ("giwri_history", "HistoryVerificationReport"),
        ("giwri_lore", "StoreAudit"),
    ]
    .iter()
    .any(|(krate, name)| is_item(cx, adt.did(), krate, name))
}

/// Whether discarding a value of `ty` is this lint's business.
fn is_discard_flagged(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    if let Some(adt) = ty.ty_adt_def() {
        if cx.tcx.is_diagnostic_item(sym::Result, adt.did()) {
            if let rustc_middle::ty::TyKind::Adt(_, args) = ty.kind() {
                return is_effect_error(cx, args.type_at(1));
            }
        }
    }
    is_verification_report(cx, ty)
}

/// The `DefId` a plain callee path resolves to, when it is one.
fn callee_def_id(cx: &LateContext<'_>, callee: &Expr<'_>) -> Option<DefId> {
    if let ExprKind::Path(qpath) = &callee.kind
        && let Res::Def(_, did) = cx.qpath_res(qpath, callee.hir_id)
    {
        return Some(did);
    }
    None
}

/// Whether `expr` is a direct `std::env::var` / `std::env::var_os` call.
fn is_env_read(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    if let ExprKind::Call(callee, _) = &expr.kind
        && let Some(did) = callee_def_id(cx, callee)
    {
        let path = cx.tcx.def_path_str(did);
        return path == "std::env::var" || path == "std::env::var_os";
    }
    false
}

/// Whether `expr` spells an empty string: `""`, `String::new()`,
/// `OsString::new()`, `String::from("")`, `Default::default()`, or a
/// conversion method on an empty literal.
fn is_empty_string_value(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Lit(lit) => matches!(lit.node, LitKind::Str(text, _) if text.as_str().is_empty()),
        ExprKind::MethodCall(_, receiver, [], _) => is_empty_string_value(cx, receiver),
        ExprKind::Call(callee, args) => {
            let Some(did) = callee_def_id(cx, callee) else {
                return false;
            };
            let path = cx.tcx.def_path_str(did);
            match path.as_str() {
                "std::string::String::new" | "std::ffi::OsString::new" => true,
                _ if args.len() == 1 => is_empty_string_value(cx, &args[0]),
                _ => false,
            }
        }
        _ => false,
    }
}

impl<'tcx> LateLintPass<'tcx> for GiwriLints {
    fn check_local(&mut self, cx: &LateContext<'tcx>, local: &'tcx LetStmt<'tcx>) {
        if !matches!(local.pat.kind, PatKind::Wild) {
            return;
        }
        let Some(init) = local.init else {
            return;
        };
        if local.span.from_expansion() {
            return;
        }
        let ty = cx.typeck_results().expr_ty(init);
        if is_discard_flagged(cx, ty) {
            span_lint_and_help(
                cx,
                DISCARDED_STORAGE_RESULT,
                local.span,
                "a storage, effect, or verification outcome is discarded with `let _ =`",
                None,
                "propagate or consult it; a deliberate discard states its justification beside \
                 `#[cfg_attr(dylint_lib = \"giwri_lints\", allow(discarded_storage_result))]`",
            );
        }
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() {
            return;
        }
        let ExprKind::MethodCall(segment, receiver, args, _) = &expr.kind else {
            return;
        };
        if !is_env_read(cx, receiver) {
            return;
        }
        let empty = match (segment.ident.as_str(), args) {
            ("unwrap_or_default", []) => true,
            ("unwrap_or", [fallback]) => is_empty_string_value(cx, fallback),
            _ => false,
        };
        if empty {
            span_lint_and_help(
                cx,
                ENV_EMPTY_FALLBACK,
                expr.span,
                "an absent environment variable silently becomes an empty string",
                None,
                "handle absence explicitly (`.ok()` and match, or a stated non-empty default)",
            );
        }
    }
}

#[test]
fn ui() {
    dylint_testing::ui_test(env!("CARGO_PKG_NAME"), "ui");
}

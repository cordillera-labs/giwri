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
use rustc_hir::{Expr, ExprKind, Item, ItemKind, LetStmt, PatKind, Stmt, StmtKind};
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
    /// Flags a `SecretValue` or `DeliveredSecret` type when it derives `Clone`,
    /// or directly stores a growable `String` or `OsString`, however that type
    /// is spelled.
    ///
    /// ### Why is this bad?
    ///
    /// PR #45 review finding SEC-S1 found `SecretValue(String)` with a
    /// derived `Clone`: copies became invisible at call sites and the
    /// growable buffer could abandon plaintext during reallocation. Secret
    /// values must use an exact-capacity, zeroize-on-drop buffer instead.
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// #[derive(Clone)]
    /// struct SecretValue(String);
    /// ```
    ///
    /// Use instead an explicitly non-`Clone` wrapper over a fixed-capacity
    /// zeroizing buffer. A reviewed exception spells itself beside the type:
    ///
    /// ```rust,ignore
    /// #[cfg_attr(dylint_lib = "giwri_lints", allow(secret_value_hygiene))]
    /// struct SecretDelivery { /* documented exceptional carrier */ }
    /// ```
    pub SECRET_VALUE_HYGIENE,
    Deny,
    "a secret value type that derives Clone or stores a growable string buffer"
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

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a storage or effect `Result` whose failure is silently swallowed:
    /// `.unwrap_or_default()` or `.unwrap_or(<value>)` substitutes a fallback
    /// for a failed operation, and a `.ok()` used as a bare statement drops the
    /// outcome entirely.
    ///
    /// ### Why is this bad?
    ///
    /// A storage or I/O failure turned into a default value, or dropped, is the
    /// silent-catch defect: the operation failed and nothing downstream can
    /// tell. It is the swallow sibling of `discarded_storage_result`, which
    /// catches only the `let _ =` spelling. (Ported from the corpbook ESLint
    /// rule `no-silent-catch-around-data-access`.)
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// let held = store.contains(&digest).unwrap_or_default();
    /// store.remove(&id).ok();
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// let held = store.contains(&digest)?;
    /// // or, with the justification stated:
    /// #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    /// let held = store.contains(&digest).unwrap_or_default(); // justification: ...
    /// ```
    pub EFFECT_RESULT_SWALLOWED,
    Deny,
    "a storage or effect Result whose failure is swallowed into a fallback or dropped"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a call returning a verification report — `giwri_store`'s
    /// `VerificationReport`, `giwri_history`'s `HistoryVerificationReport`, or
    /// `giwri_lore`'s `StoreAudit` — used as a bare statement, so its findings
    /// are computed and thrown away.
    ///
    /// ### Why is this bad?
    ///
    /// Verification exists to be consulted. A report produced and dropped is an
    /// exhaustive integrity walk whose result nobody reads. (Ported from the
    /// corpbook ESLint rule `require-postgrest-error-check`.) Distinct from
    /// `discarded_storage_result`'s `let _ =` case and from rustc's own
    /// `unused_must_use`: these report types are not `#[must_use]`.
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// store.verify();
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// let audit = store.verify();
    /// assert!(audit.is_clean());
    /// ```
    pub DROPPED_VERIFICATION_REPORT,
    Deny,
    "a verification report computed and dropped without being consulted"
}

declare_lint_pass!(GiwriLints => [
    DISCARDED_STORAGE_RESULT,
    ENV_EMPTY_FALLBACK,
    EFFECT_RESULT_SWALLOWED,
    DROPPED_VERIFICATION_REPORT,
    SECRET_VALUE_HYGIENE,
]);

#[unsafe(no_mangle)]
pub fn register_lints(sess: &rustc_session::Session, lint_store: &mut LintStore) {
    dylint_linting::init_config(sess);
    lint_store.register_lints(&[
        DISCARDED_STORAGE_RESULT,
        ENV_EMPTY_FALLBACK,
        EFFECT_RESULT_SWALLOWED,
        DROPPED_VERIFICATION_REPORT,
        SECRET_VALUE_HYGIENE,
    ]);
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

/// Whether `expr` is a path-normalization call — `std::path::absolute` or
/// `std::fs::canonicalize` — whose `Result` idiomatically falls back to its
/// input. `path.unwrap_or(original)` on one of these is normalize-or-use-as-is,
/// not a swallowed data-access failure, so it is excluded from the swallow lint.
fn is_path_normalization(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    if let ExprKind::Call(callee, _) = &expr.kind
        && let Some(did) = callee_def_id(cx, callee)
    {
        let path = cx.tcx.def_path_str(did);
        return path == "std::path::absolute" || path == "std::fs::canonicalize";
    }
    false
}

/// Whether `ty` is a `Result` whose error is a storage or effect failure.
fn is_effect_result(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    if let Some(adt) = ty.ty_adt_def()
        && cx.tcx.is_diagnostic_item(sym::Result, adt.did())
        && let rustc_middle::ty::TyKind::Adt(_, args) = ty.kind()
    {
        return is_effect_error(cx, args.type_at(1));
    }
    false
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

/// Whether `ty` is `String` or `OsString` — the two string types whose
/// `Default` is the empty string.
fn is_owned_string_ty(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    let path = cx.tcx.def_path_str(adt.did());
    path == "std::string::String" || path == "std::ffi::OsString"
}

/// Whether `did` is the `Default::default` associated function — either the
/// trait method itself or a resolved impl of it.
fn is_default_default(cx: &LateContext<'_>, did: DefId) -> bool {
    if cx.tcx.is_diagnostic_item(sym::default_fn, did) {
        return true;
    }
    cx.tcx.item_name(did).as_str() == "default"
        && cx
            .tcx
            .trait_of_assoc(did)
            .is_some_and(|t| cx.tcx.is_diagnostic_item(sym::Default, t))
}

/// Whether `expr` spells an empty string: `""`, `String::new()`,
/// `OsString::new()`, `String::from("")`, `Default::default()` at a
/// `String`/`OsString` type, or a conversion method on an empty literal.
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
                // `Default::default()` is a zero-argument call, so it needs the
                // type to say which `Default` it is: only `String`/`OsString`
                // default to the empty string. Review finding TOOL-F3.
                _ if args.is_empty() => {
                    is_default_default(cx, did)
                        && is_owned_string_ty(cx, cx.typeck_results().expr_ty(expr))
                }
                _ if args.len() == 1 => is_empty_string_value(cx, &args[0]),
                _ => false,
            }
        }
        _ => false,
    }
}

/// Whether `name` is the repository's narrow plaintext-secret wrapper
/// vocabulary rather than merely secret-related metadata.
fn is_secret_value_type(name: &str) -> bool {
    name.ends_with("SecretValue") || name == "DeliveredSecret"
}

impl<'tcx> LateLintPass<'tcx> for GiwriLints {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        if let ItemKind::Struct(_, _, variant) = item.kind
            && is_secret_value_type(cx.tcx.item_name(item.owner_id.def_id).as_str())
            // The field's resolved type, not the spelling the author chose
            // for it. A snippet comparison against "String" reads a type
            // alias, a fully-qualified `std::string::String`, or a `use`
            // rename as something else and lets the growable buffer through
            // — review finding SHL-F1. `is_owned_string_ty` is the same
            // resolution the Clone arm below and `is_empty_string_value`
            // already use.
            && variant.fields().iter().any(|field| {
                is_owned_string_ty(
                    cx,
                    cx.tcx
                        .type_of(field.def_id)
                        .instantiate_identity()
                        .skip_norm_wip(),
                )
            })
        {
            span_lint_and_help(
                cx,
                SECRET_VALUE_HYGIENE,
                item.span,
                "a secret value type stores a growable string buffer",
                None,
                "use a non-Clone exact-capacity zeroizing buffer, or state a reviewed exception beside the type",
            );
        }

        let ItemKind::Impl(implementation) = item.kind else {
            return;
        };
        let Some(trait_ref) = implementation.of_trait else {
            return;
        };
        let Some(trait_id) = trait_ref.trait_ref.trait_def_id() else {
            return;
        };
        if cx.tcx.item_name(trait_id).as_str() != "Clone" {
            return;
        }
        let self_type = cx
            .tcx
            .type_of(item.owner_id)
            .instantiate_identity()
            .skip_norm_wip();
        let Some(secret) = self_type.ty_adt_def() else {
            return;
        };
        if is_secret_value_type(cx.tcx.item_name(secret.did()).as_str()) {
            span_lint_and_help(
                cx,
                SECRET_VALUE_HYGIENE,
                cx.tcx.def_span(secret.did()),
                "a secret value type derives Clone",
                None,
                "use a non-Clone exact-capacity zeroizing buffer, or state a reviewed exception beside the type",
            );
        }
    }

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
        if is_env_read(cx, receiver) {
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

        // A storage or effect Result whose failure is swallowed into a fallback.
        let receiver_ty = cx.typeck_results().expr_ty(receiver);
        if is_effect_result(cx, receiver_ty) && !is_path_normalization(cx, receiver) {
            let swallows = matches!(segment.ident.as_str(), "unwrap_or_default")
                || (segment.ident.as_str() == "unwrap_or" && args.len() == 1);
            if swallows {
                span_lint_and_help(
                    cx,
                    EFFECT_RESULT_SWALLOWED,
                    expr.span,
                    "a storage or effect failure is silently swallowed into a fallback",
                    None,
                    "propagate the failure, or state why a fallback is correct beside \
                     `#[cfg_attr(dylint_lib = \"giwri_lints\", allow(effect_result_swallowed))]`",
                );
            }
        }
    }

    fn check_stmt(&mut self, cx: &LateContext<'tcx>, stmt: &'tcx Stmt<'tcx>) {
        let StmtKind::Semi(expr) = &stmt.kind else {
            return;
        };
        if expr.span.from_expansion() {
            return;
        }

        // A `.ok()` on a storage or effect Result used as a bare statement
        // drops the outcome: the Option it makes is thrown away unread.
        if let ExprKind::MethodCall(segment, receiver, [], _) = &expr.kind
            && segment.ident.as_str() == "ok"
            && is_effect_result(cx, cx.typeck_results().expr_ty(receiver))
        {
            span_lint_and_help(
                cx,
                EFFECT_RESULT_SWALLOWED,
                stmt.span,
                "a storage or effect outcome is dropped by `.ok()` as a bare statement",
                None,
                "consult or propagate it, or state why it may be dropped beside \
                 `#[cfg_attr(dylint_lib = \"giwri_lints\", allow(effect_result_swallowed))]`",
            );
        }

        // A verification report computed as a bare statement and dropped.
        if is_verification_report(cx, cx.typeck_results().expr_ty(expr)) {
            span_lint_and_help(
                cx,
                DROPPED_VERIFICATION_REPORT,
                stmt.span,
                "a verification report is computed and dropped without being consulted",
                None,
                "bind it and check its findings (`is_clean()` / the problems it lists)",
            );
        }
    }
}

#[test]
fn ui() {
    dylint_testing::ui_test(env!("CARGO_PKG_NAME"), "ui");
}

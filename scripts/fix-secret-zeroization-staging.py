#!/usr/bin/env python3
from pathlib import Path


def replace(path: str, old: str, new: str) -> None:
    p = Path(path)
    text = p.read_text()
    if old not in text:
        raise SystemExit(f"expected text not found in {path}: {old[:120]!r}")
    p.write_text(text.replace(old, new, 1))

replace(
    "crates/giwri-exec/src/secret_resolution.rs",
    '''    pub const fn delivery(&self) -> &SandboxSecretDelivery {
        &self.delivery
    }

    /// Where each file-delivered secret will be, as the payload sees it.
''',
    '''    pub const fn delivery(&self) -> &SandboxSecretDelivery {
        &self.delivery
    }

    /// Consumes the delivery so the launch path can hand its non-Clone
    /// plaintext carriers to the sandbox without manufacturing a second copy.
    #[must_use]
    pub fn into_delivery(self) -> SandboxSecretDelivery {
        self.delivery
    }

    /// Where each file-delivered secret will be, as the payload sees it.
''',
)

replace(
    "crates/giwri-exec/src/waking.rs",
    '''        AttemptedOutcome {
            outcome: self.run(
                view,
                plan,
                sandbox_root,
                projections,
                &environment,
                delivered.delivery().clone(),
            ),
            secrets: delivered.provenance().clone(),
        }
''',
    '''        let secrets = delivered.provenance().clone();
        let delivery = delivered.into_delivery();
        AttemptedOutcome {
            outcome: self.run(
                view,
                plan,
                sandbox_root,
                projections,
                &environment,
                delivery,
            ),
            secrets,
        }
''',
)

# The repository pins a rustc-private API through dylint. Keep the new lint on
# that API rather than assuming the current stable rustc_hir Item shape. Restrict
# the callback to struct items before asking rustc for an item name: anonymous
# HIR items such as `use` have no item_name and make the pinned compiler ICE.
replace(
    "lints/giwri_lints/src/lib.rs",
    "use rustc_hir::{Expr, ExprKind, Item, LetStmt, PatKind, Stmt, StmtKind};",
    "use rustc_hir::{Expr, ExprKind, Item, ItemKind, LetStmt, PatKind, Stmt, StmtKind};",
)
replace(
    "lints/giwri_lints/src/lib.rs",
    "use rustc_lint::{LateContext, LateLintPass, LintStore};",
    "use rustc_lint::{LateContext, LateLintPass, LintContext, LintStore};",
)
replace(
    "lints/giwri_lints/src/lib.rs",
    "let name = item.ident.name.as_str();",
    '''if !matches!(item.kind, ItemKind::Struct(..)) {
            return;
        }
        let name = cx.tcx.item_name(item.owner_id.def_id.to_def_id()).as_str();''',
)
replace(
    "lints/giwri_lints/src/lib.rs",
    '''"use a fixed-capacity zeroizing byte carrier; a deliberate exception states its justification beside `#[cfg_attr(dylint_lib = "giwri_lints", allow(secret_plaintext_carrier))]`",''',
    '''"use a fixed-capacity zeroizing byte carrier; sanctioned exceptions must carry a local allow(secret_plaintext_carrier) justification",''',
)

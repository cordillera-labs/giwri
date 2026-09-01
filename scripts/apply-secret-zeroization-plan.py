#!/usr/bin/env python3
from pathlib import Path


def replace(path: str, old: str, new: str) -> None:
    p = Path(path)
    text = p.read_text()
    if old not in text:
        raise SystemExit(f"expected text not found in {path}: {old[:120]!r}")
    p.write_text(text.replace(old, new, 1))


# giwri-exec: the resolved carrier owns one fixed-capacity zeroizing buffer,
# cannot be cloned, and the unsandboxed environment keeps that carrier rather
# than copying it back into String.
replace(
    "crates/giwri-exec/src/secret_resolution.rs",
    "use std::path::PathBuf;\n",
    "use std::path::PathBuf;\nuse zeroize::{Zeroize as _, ZeroizeOnDrop, Zeroizing};\n",
)
replace(
    "crates/giwri-exec/src/secret_resolution.rs",
    '''#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue(String);

impl SecretValue {
    /// The value a source resolved.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value itself, for the delivery adapter that is about to place it in
    /// a process environment or an ephemeral file.
    ///
    /// Nothing else may call this. It is not a getter: reading a secret out of
    /// this type is exactly the act §8.3 forbids everywhere except delivery.
    #[must_use]
    pub fn expose_for_delivery(&self) -> &str {
        &self.0
    }
}
''',
    '''pub struct SecretValue(Zeroizing<Vec<u8>>);

impl SecretValue {
    /// The value a source resolved, copied once into the fixed-capacity buffer
    /// this carrier owns. The source String is zeroized before it is dropped so
    /// construction does not leave the predecessor allocation behind.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        let mut source = value.into();
        let mut bytes = Zeroizing::new(Vec::with_capacity(source.len()));
        bytes.extend_from_slice(source.as_bytes());
        source.zeroize();
        debug_assert_eq!(bytes.capacity(), bytes.len());
        Self(bytes)
    }

    /// The value itself, for the delivery adapter that is about to place it in
    /// a process environment or an ephemeral file.
    ///
    /// Nothing else may call this. It is not a getter: reading a secret out of
    /// this type is exactly the act §8.3 forbids everywhere except delivery.
    #[must_use]
    pub fn expose_for_delivery(&self) -> &str {
        std::str::from_utf8(self.0.as_slice())
            .expect("SecretValue is constructed only from a Rust String")
    }

    #[cfg(test)]
    fn buffer_capacity(&self) -> usize {
        self.0.capacity()
    }
}

impl PartialEq for SecretValue {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_slice() == other.0.as_slice()
    }
}

impl Eq for SecretValue {}

// The marker is an API promise consumed by compile-time tests. The actual Drop
// implementation is owned by Zeroizing, whose volatile writes and compiler
// fence are the reason this carrier uses the zeroize crate at all.
impl ZeroizeOnDrop for SecretValue {}
''',
)
replace(
    "crates/giwri-exec/src/secret_resolution.rs",
    '''                environment.insert(
                    variable.as_str().to_owned(),
                    value.expose_for_delivery().to_owned(),
                );
''',
    '''                environment.insert(variable.as_str().to_owned(), value);
''',
)
replace(
    "crates/giwri-exec/src/secret_resolution.rs",
    "    environment: BTreeMap<String, String>,\n",
    "    environment: BTreeMap<String, SecretValue>,\n",
)
replace(
    "crates/giwri-exec/src/secret_resolution.rs",
    '''    pub const fn process_environment_contribution(&self) -> &BTreeMap<String, String> {
        &self.environment
    }
''',
    '''    pub const fn process_environment_contribution(&self) -> &BTreeMap<String, SecretValue> {
        &self.environment
    }
''',
)
replace(
    "crates/giwri-exec/src/secret_resolution.rs",
    '''        assert_eq!(
            delivered.process_environment_contribution(),
            &BTreeMap::from([("AGENT_API_KEY".to_owned(), fixture_plaintext())])
        );
''',
    '''        assert_eq!(
            delivered.process_environment_contribution()["AGENT_API_KEY"]
                .expose_for_delivery(),
            fixture_plaintext()
        );
''',
)
replace(
    "crates/giwri-exec/src/secret_resolution.rs",
    '''        assert_eq!(value.expose_for_delivery(), plaintext);
        assert_eq!(value.clone(), value);
''',
    '''        assert_eq!(value.expose_for_delivery(), plaintext);
        assert_eq!(value.buffer_capacity(), value.expose_for_delivery().len());
        fn requires_zeroize_on_drop<T: ZeroizeOnDrop>(_: &T) {}
        requires_zeroize_on_drop(&value);
''',
)

# The sandbox handoff copies once into its own zeroizing carrier. No secret type
# in this path derives Clone, which also makes SandboxSpec itself non-Clone.
replace(
    "crates/giwri-sandbox/src/spec.rs",
    "use std::time::Duration;\n",
    "use std::time::Duration;\nuse zeroize::{ZeroizeOnDrop, Zeroizing};\n",
)
replace(
    "crates/giwri-sandbox/src/spec.rs",
    '''#[derive(Clone, PartialEq, Eq)]
pub struct DeliveredSecret(String);

impl DeliveredSecret {
    /// The value `value`, held for delivery and for nothing else.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value itself, at the one boundary where it must exist in the clear:
    /// the environment a payload is told, or the bytes of the ephemeral file it
    /// is written into.
    #[must_use]
    pub fn expose_for_delivery(&self) -> &str {
        &self.0
    }
}
''',
    '''pub struct DeliveredSecret(Zeroizing<Vec<u8>>);

impl DeliveredSecret {
    /// The value `value`, held for delivery and for nothing else. The carrier
    /// allocates its complete capacity before copying plaintext into it, so it
    /// never grows through a secret-bearing predecessor allocation.
    #[must_use]
    pub fn new(value: impl AsRef<str>) -> Self {
        let value = value.as_ref();
        let mut bytes = Zeroizing::new(Vec::with_capacity(value.len()));
        bytes.extend_from_slice(value.as_bytes());
        debug_assert_eq!(bytes.capacity(), bytes.len());
        Self(bytes)
    }

    /// The value itself, at the one boundary where it must exist in the clear:
    /// the environment a payload is told, or the bytes of the ephemeral file it
    /// is written into.
    #[must_use]
    pub fn expose_for_delivery(&self) -> &str {
        std::str::from_utf8(self.0.as_slice())
            .expect("DeliveredSecret is constructed only from Rust strings")
    }

    #[cfg(test)]
    fn buffer_capacity(&self) -> usize {
        self.0.capacity()
    }
}

impl PartialEq for DeliveredSecret {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_slice() == other.0.as_slice()
    }
}
impl Eq for DeliveredSecret {}
impl ZeroizeOnDrop for DeliveredSecret {}
''',
)
replace(
    "crates/giwri-sandbox/src/spec.rs",
    "#[derive(Debug, Clone, Default, PartialEq, Eq)]\npub struct SecretDelivery",
    "#[derive(Debug, Default, PartialEq, Eq)]\npub struct SecretDelivery",
)
replace(
    "crates/giwri-sandbox/src/spec.rs",
    "#[derive(Debug, Clone, PartialEq, Eq)]\npub struct SandboxSpec",
    "#[derive(Debug, PartialEq, Eq)]\npub struct SandboxSpec",
)

# The serialized engine-side request is itself a zeroizing buffer. Existing
# call sites only borrow it for pipe writes, and Zeroizing dereferences to String.
replace(
    "crates/giwri-sandbox/src/protocol.rs",
    "use std::time::Duration;\n",
    "use std::time::Duration;\nuse zeroize::Zeroizing;\n",
)
replace(
    "crates/giwri-sandbox/src/protocol.rs",
    "pub fn encode_request(spec: &SandboxSpec, stage: SetupStage) -> Result<String, SandboxError>",
    "pub fn encode_request(\n    spec: &SandboxSpec,\n    stage: SetupStage,\n) -> Result<Zeroizing<String>, SandboxError>",
)
replace(
    "crates/giwri-sandbox/src/protocol.rs",
    "    Ok(message(&lines))\n}\n\n/// Reads a request back",
    "    Ok(Zeroizing::new(message(&lines)))\n}\n\n/// Reads a request back",
)

# The executor's sandbox conversion must explicitly cross from the resolved
# carrier into the sandbox carrier; there is no generic String clone left.
replace(
    "crates/giwri-exec/src/waking.rs",
    '''                .map(|(name, value)| (name.clone(), DeliveredSecret::new(value)))
''',
    '''                .map(|(name, value)| {
                    (
                        name.clone(),
                        DeliveredSecret::new(value.expose_for_delivery()),
                    )
                })
''',
)

# Normative documentation: zeroization is an implementation hardening of the
# existing ephemeral/durable boundary, with its limits stated honestly.
replace(
    "docs/runtime-environment-and-secret-semantics.md",
    '''Hashing a secret is not automatically secret-safe: low-entropy values may become offline-guessable, and stable hashes can create tracking identifiers.

### 8.4 Secret leakage limits
''',
    '''Hashing a secret is not automatically secret-safe: low-entropy values may become offline-guessable, and stable hashes can create tracking identifiers.

GIWRI-owned plaintext carriers are also ephemeral in memory. The resolved value, the unsandboxed environment contribution, the sandbox delivery carrier, and the engine-side encoded helper request use non-`Clone` zeroizing buffers; construction allocates the complete buffer before plaintext is copied so growth does not strand earlier secret-bearing allocations. Those buffers are cleared on drop using the `zeroize` crate's volatile-write/compiler-fence guarantee. This is heap-residue hardening, not a claim that the receiving payload, the operating system, an operator-supplied environment, a kernel pipe buffer, or the helper's whole address space contains no other copy.

### 8.4 Secret leakage limits
''',
)

# Dylint: guard the two concrete plaintext carrier types implicated by SEC-S1.
# This is intentionally narrow: provenance types contain the word Secret but
# hold only non-secret names/metadata and must remain cloneable.
p = Path("lints/giwri_lints/src/lib.rs")
text = p.read_text()
text = text.replace(
    "use rustc_hir::{Expr, ExprKind, LetStmt, PatKind, Stmt, StmtKind};",
    "use rustc_hir::{Expr, ExprKind, Item, LetStmt, PatKind, Stmt, StmtKind};",
)
needle = '''rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a call returning a verification report'''
insert = '''rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags the concrete plaintext carriers `SecretValue` and
    /// `DeliveredSecret` when their definition is backed by `String` or derives
    /// `Clone`.
    ///
    /// ### Why is this bad?
    ///
    /// PR #45 review finding SEC-S1 found that the resolved credential lived in
    /// an ordinary cloneable String. Growing or cloning that value leaves
    /// plaintext predecessor allocations outside the zeroization lifetime.
    pub SECRET_PLAINTEXT_CARRIER,
    Deny,
    "a GIWRI plaintext secret carrier is cloneable or String-backed"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a call returning a verification report'''
if needle not in text:
    raise SystemExit("dylint declaration insertion point not found")
text = text.replace(needle, insert, 1)
text = text.replace(
    '''    EFFECT_RESULT_SWALLOWED,
    DROPPED_VERIFICATION_REPORT,
]);''',
    '''    EFFECT_RESULT_SWALLOWED,
    DROPPED_VERIFICATION_REPORT,
    SECRET_PLAINTEXT_CARRIER,
]);''',
    1,
)
text = text.replace(
    '''        EFFECT_RESULT_SWALLOWED,
        DROPPED_VERIFICATION_REPORT,
    ]);''',
    '''        EFFECT_RESULT_SWALLOWED,
        DROPPED_VERIFICATION_REPORT,
        SECRET_PLAINTEXT_CARRIER,
    ]);''',
    1,
)
impl_needle = '''impl<'tcx> LateLintPass<'tcx> for GiwriLints {
    fn check_local'''
impl_insert = '''impl<'tcx> LateLintPass<'tcx> for GiwriLints {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        let name = item.ident.name.as_str();
        if name != "SecretValue" && name != "DeliveredSecret" {
            return;
        }
        let Ok(snippet) = cx.sess().source_map().span_to_snippet(item.span) else {
            return;
        };
        if snippet.contains("String") {
            span_lint_and_help(
                cx,
                SECRET_PLAINTEXT_CARRIER,
                item.span,
                "a plaintext secret carrier is backed by growable String storage",
                None,
                "use a fixed-capacity zeroizing byte carrier; a deliberate exception states its justification beside `#[cfg_attr(dylint_lib = \"giwri_lints\", allow(secret_plaintext_carrier))]`",
            );
        }
        // Item spans include the derive attributes in the pinned compiler used
        // by this dylint library. Keep this source-level check deliberately
        // narrow to the two concrete carrier names; generated Clone impls are
        // expansion spans and are a worse diagnostic anchor.
        if snippet.contains("derive") && snippet.contains("Clone") {
            span_lint_and_help(
                cx,
                SECRET_PLAINTEXT_CARRIER,
                item.span,
                "a plaintext secret carrier derives Clone",
                None,
                "remove Clone so every plaintext copy is explicit and reviewable",
            );
        }
    }

    fn check_local'''
if impl_needle not in text:
    raise SystemExit("dylint impl insertion point not found")
text = text.replace(impl_needle, impl_insert, 1)
p.write_text(text)

# Add the red/green UI specimen. compiletest generates the expected stderr when
# BLESS=1 in the staging workflow; the final repository retains both files.
Path("lints/giwri_lints/ui/secret_plaintext_carrier.rs").write_text('''#![allow(dead_code)]

#[derive(Clone)]
struct SecretValue(String);

#[cfg_attr(dylint_lib = "giwri_lints", allow(secret_plaintext_carrier))]
#[derive(Clone)]
struct DeliveredSecret(String);

fn main() {}
''')

# Update the plan to In Progress immediately; completion/check marks are applied
# only after the quality gates have actually passed.
plan = Path("agent-plans/2026-08-31-secret-value-zeroization-plan.md")
pt = plan.read_text().replace("**Status:** Not Started", "**Status:** In Progress", 1)
plan.write_text(pt)

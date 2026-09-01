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

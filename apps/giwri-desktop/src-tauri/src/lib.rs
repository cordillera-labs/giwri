//! Tauri host for the GIWRI desktop frontend.
//!
//! Library-first, binary-thin: `src/main.rs` is a one-line delegation to
//! [`run`], the same shape `giwri-cli` uses, so everything worth testing is
//! reachable from an ordinary `cargo test` without starting a window.
//!
//! # Authority boundary
//!
//! The Rust workspace owns canonical GIWRI state and operations. This crate
//! depends on workspace crates by path and calls their library functions; it
//! never spawns the `giwri` binary, which is a sibling client of the same
//! libraries rather than this shell's backend. Svelte owns presentation and
//! interaction state. Tauri transports structured requests, results, and
//! events between the two.
//!
//! # The substrate probe is disposable
//!
//! [`substrate_probe_facts`] and the `substrate_probe` command around it are
//! **scaffolding**. They exist as a dependency and linkage witness: proof that
//! this satellite crate builds, links a real GIWRI workspace crate, and can
//! answer the frontend across the Tauri boundary. They are **not** a
//! command-vocabulary decision and **not** a protocol decision. A later
//! protocol plan defines the real GUI-to-core request/result/event surface and
//! deletes this probe.
//!
//! The field is deliberately named `machine_protocol_version` rather than
//! `protocol_version`: it reports `giwri_protocol::PROTOCOL_VERSION`, the
//! version of the *machine-readable CLI protocol*, purely to witness that the
//! linkage works. It does not declare that protocol to be the future GUI host
//! protocol.
//!
//! # Security posture, and where it is written down
//!
//! `tauri.conf.json` and `capabilities/default.json` are JSON and so cannot
//! carry comments. The reasoning behind them lives here.
//!
//! ## Capability
//!
//! `capabilities/default.json` grants the `main` window an **empty**
//! permission set. It is deliberately not `core:default`, which aggregates the
//! app, event, image, menu, path, resources, tray, webview, and window APIs —
//! none of which this shell uses. A custom command registered through
//! `generate_handler!` declares no permission of its own, so it is callable
//! without being granted one; the empty set was verified sufficient by
//! `cargo check`, which fails on a capability file the Tauri build script
//! cannot resolve, and by the command's own registration compiling.
//!
//! ## Content-Security-Policy
//!
//! Two policies are set, neither of them `null` and neither admitting a remote
//! origin.
//!
//! `app.security.csp` is the production policy: `default-src 'self'` with
//! `script-src 'self'`, `style-src 'self'`, `img-src 'self' data:`,
//! `font-src 'self'`, `object-src 'none'`, `base-uri 'self'`,
//! `frame-ancestors 'none'`, and `form-action 'none'`. `connect-src` adds
//! `ipc:` and `http://ipc.localhost`, which is the IPC scheme the Tauri
//! webview posts `invoke` calls to; without them `invoke` is blocked by the
//! policy rather than failing visibly. Tauri rewrites a set `csp` at load,
//! injecting a nonce or hash for each script it owns, which is why no
//! `'unsafe-inline'` is needed for scripts here.
//!
//! `app.security.devCsp` is the development-only policy, applied when the
//! webview loads `build.devUrl` instead of the bundled `frontendDist`. It is
//! the same policy plus `http://localhost:5173` on the fetch directives and
//! `ws://localhost:5173` on `connect-src` for the Vite module server and its
//! HMR socket, plus `'unsafe-inline'` on `style-src` alone: Vite injects
//! component CSS as inline `<style>` elements in development, where the
//! production build emits a linked stylesheet. Keeping the two policies apart,
//! rather than widening one, means the development allowances cannot reach a
//! shipped build.
//!
//! ## The window icon is a placeholder, not artwork
//!
//! `icons/icon.png` is a 32x32 solid square. On Unix targets
//! `tauri::generate_context!` resolves a default window icon unconditionally
//! and fails to compile without one, so this file is a compilation
//! requirement rather than branding. Bundling stays off (`bundle.active` is
//! `false`); replacing it is a later design decision.

mod host_telemetry;
mod project_resolution;

use host_telemetry::{HostTelemetrySampler, host_telemetry_probe};
use project_resolution::{project_resolution_probe, ritual_catalog_probe, ritual_definition_probe};
use serde::Serialize;
use std::sync::Mutex;

/// The disposable scaffold shape the frontend's `HostBridge` reads.
///
/// Its three field names are part of a contract with
/// `apps/giwri-desktop/src/lib/host/bridge.ts`; the unit tests below assert
/// the serialized key set so a rename on this side is caught before the
/// frontend sees it. See the crate documentation: this is a linkage witness,
/// not a command-vocabulary or protocol decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubstrateProbe {
    /// `giwri_protocol::PROTOCOL_VERSION` as observed by this host. A linkage
    /// witness only; it does not define the GUI host protocol.
    pub machine_protocol_version: u32,
    /// This crate's own `CARGO_PKG_VERSION`.
    pub host_crate_version: &'static str,
    /// Which transport produced this probe. Always `"tauri"` here; the
    /// browser mock reports `"browser-mock"` from TypeScript.
    pub transport: &'static str,
}

/// The established facts this host can state about itself, as plain data.
///
/// A disposable scaffold; see the crate documentation. Kept separate from the
/// `substrate_probe` command so the facts are testable without a Tauri
/// runtime: `#[tauri::command]` generates macros under the function's own
/// name, so the two cannot share one Rust name.
#[must_use]
pub const fn substrate_probe_facts() -> SubstrateProbe {
    SubstrateProbe {
        machine_protocol_version: giwri_protocol::PROTOCOL_VERSION,
        host_crate_version: env!("CARGO_PKG_VERSION"),
        transport: "tauri",
    }
}

/// The `substrate_probe` Tauri command: a thin wrapper over
/// [`substrate_probe_facts`].
///
/// A disposable scaffold; see the crate documentation. The command name is the
/// string the frontend passes to `invoke`, so it is fixed by
/// `apps/giwri-desktop/src/lib/host/tauri.ts`.
///
/// Deliberately not `pub`: on a `pub` function `#[tauri::command]` adds
/// `#[macro_export]` to the two macros it generates, and a `#[macro_export]`
/// macro is defined at the crate root — which is where this function already
/// lives, so the module-scope `macro_rules!` and the crate-root export collide
/// (E0255). The command has exactly one caller, [`run`]'s `generate_handler!`,
/// so crate visibility is also the honest visibility.
#[tauri::command]
fn substrate_probe() -> SubstrateProbe {
    substrate_probe_facts()
}

/// Build and run the desktop host.
///
/// Not unit-tested: it blocks on a real window and a real webview, which no
/// headless gate can provide. `scripts/desktop-check.sh` compiles it; starting
/// it is a manual step documented in the app README.
///
/// # Panics
///
/// Panics if the Tauri runtime cannot be built or the app cannot start, which
/// is the only useful behavior for a desktop process whose window never opened.
pub fn run() {
    tauri::Builder::default()
        .manage(Mutex::new(HostTelemetrySampler::new()))
        .invoke_handler(tauri::generate_handler![
            substrate_probe,
            project_resolution_probe,
            ritual_catalog_probe,
            ritual_definition_probe,
            host_telemetry_probe
        ])
        .run(tauri::generate_context!())
        .expect("the GIWRI desktop host failed to start");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The probe reports the workspace's own protocol constant rather than a
    /// number typed into this crate, which is the whole point of the witness.
    #[test]
    fn the_probe_reports_the_workspace_protocol_version() {
        assert_eq!(
            substrate_probe_facts().machine_protocol_version,
            giwri_protocol::PROTOCOL_VERSION
        );
    }

    #[test]
    fn the_probe_reports_this_crates_own_version() {
        assert_eq!(
            substrate_probe_facts().host_crate_version,
            env!("CARGO_PKG_VERSION")
        );
    }

    #[test]
    fn the_probe_names_the_tauri_transport() {
        assert_eq!(substrate_probe_facts().transport, "tauri");
    }

    /// The serialized key set is the contract with `bridge.ts`. Asserting it
    /// here means a rename on the Rust side fails a gate rather than reaching
    /// the frontend as a silently absent field.
    #[test]
    fn the_serialized_shape_carries_exactly_the_three_agreed_keys() {
        let value = serde_json::to_value(substrate_probe_facts())
            .expect("the probe is a plain struct of serializable fields");
        let object = value
            .as_object()
            .expect("the probe serializes as an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "host_crate_version",
                "machine_protocol_version",
                "transport"
            ]
        );
    }

    /// The command wrapper must not drift from the facts it wraps.
    #[test]
    fn the_command_wrapper_returns_the_same_facts() {
        assert_eq!(substrate_probe(), substrate_probe_facts());
    }
}

//! `icons/icon.png` is a 32x32 solid square. On Unix targets
//! `tauri::generate_context!` resolves a default window icon unconditionally
//! and fails to compile without one, so this file is a compilation
//! requirement rather than branding. Bundling stays off (`bundle.active` is
//! `false`); replacing it is a later design decision.

mod project_resolution;

use project_resolution::{project_resolution_probe, ritual_catalog_probe, ritual_definition_probe};
use serde::Serialize;

/// The disposable scaffold shape the frontend's `HostBridge` reads.
///
/// Its three field names are part of a contract with
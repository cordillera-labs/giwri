//! Typed model and strict parser for GIWRI's authored surface.
//!
//! Two files are authored: `giwri.toml` project configuration, and Ritual
//! root documents carrying the three independently normalized semantic
//! domains. This crate turns their text into typed values and rejects
//! everything the surface does not define — unknown keys, unknown vocabulary,
//! non-canonical names, and non-portable paths — locating each rejection at
//! the authored key that failed.
//!
//! The surface is not the semantics. This crate performs parse and *local*
//! validation only: it never derives edges, resolves references, checks
//! reachability, detects cycles, or compares binding scopes across
//! constructs. Those are properties of an elaborated graph, and the types
//! here are shaped to be consumed by that later stage.

mod document;
mod error;
mod fault_overlay;
mod name;
mod project;
mod reader;
mod ritual;
mod scope;

pub use document::{RitualDocument, SCHEMA_VERSION};
pub use error::{DefinitionError, DefinitionErrorKind};
pub use fault_overlay::{FaultOverlay, FaultRule};
pub use name::{Name, NameError, RESERVED_PRODUCER_NAME, SlotRef, SlotRefError};
pub use project::{Capture, Project, ProjectConfig};
pub use ritual::{
    AccessMode, Binding, BindingKind, Disposition, Expansion, Gather, GatherSlot, InputEntry,
    InputSource, ItemBinding, OutputPolicy, ReusePolicy, Ritual, Runtime, SlotKind, Summon,
    SummonSlot,
};
pub use scope::{
    CapturePattern, CapturePatternError, ENGINE_RESERVED_CAPTURE_SEGMENTS, PathScope, ViewPath,
    ViewPathError,
};

//! Executable, fact-level reference model of
//! `agent-plans/2026-11-07-consumer-declared-admission.md`: revision 8.1 by
//! default (`Config::default()`), earlier revisions via `Config::rev8()`,
//! `Config::rev7()`, … `Config::rev3()`.
//!
//! Throwaway spike. See `FINDINGS.md`.
#![allow(clippy::too_many_lines, clippy::module_name_repetitions)]

pub mod checker;
pub mod cohort;
pub mod config;
pub mod engine;
pub mod explore;
pub mod model;
pub mod ritual;
pub mod specimens;

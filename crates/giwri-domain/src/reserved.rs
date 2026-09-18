//! The project-root names the engine keeps for itself.
//!
//! These are facts about every project root, true whether or not a `giwri.toml`
//! was ever authored: the engine's own store lives under one of them and the
//! repository it sits beside under the other, so Capture never traverses them
//! and configuration may not govern them. The authored surface re-exports the
//! array as vocabulary the files must respect; it does not define it, because
//! the engine states it on its own authority.

/// Engine-private project directories that Capture never traverses and that
/// configuration therefore may not mention.
pub const ENGINE_RESERVED_CAPTURE_SEGMENTS: [&str; 2] = [".giwri", ".git"];

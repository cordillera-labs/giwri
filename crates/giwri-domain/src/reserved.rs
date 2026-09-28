//! The project-root names the engine keeps for itself.
//!
//! These are facts about every project root, true whether or not a `giwri.toml`
//! was ever authored: the engine's own store lives under one of them and the
//! repository it sits beside under the other, so Capture never traverses them
//! and configuration may not govern them. The authored surface re-exports the
//! array as vocabulary the files must respect; it does not define it, because
//! the engine states it on its own authority.
//!
//! Each name is a constant of its own beside the array, because the two facts
//! are asked separately: the Git working-tree probe is asking about Git's
//! directory rather than about what a grant may name, and the engine's own
//! state root is where durable engine state is placed rather than a name a
//! boundary refuses.

/// The directory the engine keeps its own state in beneath a project root.
///
/// It is GIWRI's own name, chosen by GIWRI: the store, the caches and the
/// engine-private locks live beneath it, and [`EnginePrivateRoot`] is the
/// authority model's view of the same directory.
///
/// [`EnginePrivateRoot`]: crate::EnginePrivateRoot
pub const ENGINE_STATE_DIRECTORY: &str = ".giwri";

/// Git's administrative directory, as Git fixes it.
///
/// This is not a name GIWRI owns; it is one GIWRI respects. A project root is
/// very often a Git working tree, and the repository beside the work is neither
/// project content nor engine state, so Capture never traverses it and the Git
/// working-tree probe recognises a repository by it.
pub const GIT_DIRECTORY: &str = ".git";

/// Engine-private project directories that Capture never traverses and that
/// configuration therefore may not mention.
///
/// Two names, and this array is the pair of them rather than a third place
/// either one is written.
pub const ENGINE_RESERVED_CAPTURE_SEGMENTS: [&str; 2] = [ENGINE_STATE_DIRECTORY, GIT_DIRECTORY];

#[cfg(test)]
mod tests {
    use super::{ENGINE_RESERVED_CAPTURE_SEGMENTS, ENGINE_STATE_DIRECTORY, GIT_DIRECTORY};
    use crate::authority::EnginePrivateRoot;

    /// Two names, three constants, one spelling each: the array is the pair of
    /// them rather than a third place either name is written.
    #[test]
    fn the_reserved_array_is_built_from_the_two_named_directories() {
        assert_eq!(ENGINE_STATE_DIRECTORY, ".giwri");
        assert_eq!(GIT_DIRECTORY, ".git");
        assert_eq!(
            ENGINE_RESERVED_CAPTURE_SEGMENTS,
            [ENGINE_STATE_DIRECTORY, GIT_DIRECTORY]
        );
    }

    /// The engine's private root is the same directory the reserved array
    /// names, read from the same constant rather than spelled again.
    #[test]
    fn the_engine_private_root_is_the_engine_state_directory() {
        assert_eq!(
            EnginePrivateRoot::giwri_state().location().as_str(),
            ENGINE_STATE_DIRECTORY
        );
    }
}

//! At which depths a walk refuses GIWRI's engine-reserved names.
//!
//! The policy the descriptor-anchored walk carried and never decided. When the
//! walk moved to `giwri-threshold` this stayed, by the test that decides every
//! such question: does it know anything about GIWRI, or only about the kernel?
//! It consumes [`ENGINE_RESERVED_CAPTURE_SEGMENTS`], the one authored
//! vocabulary of engine-reserved names, and it knows what `.giwri` means to a
//! project — which is exactly what the operating-system boundary crate must
//! not know.

use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;

/// At which depths a walk refuses the engine-reserved names.
///
/// The names themselves are [`ENGINE_RESERVED_CAPTURE_SEGMENTS`] and are not
/// restated here. What differs between callers is only *where* the refusal
/// applies:
///
/// - [`Self::FirstSegment`] is the project-anchored reading, and matches the
///   authored Capture vocabulary exactly: a project-relative node whose first
///   segment is reserved has no [`giwri_definition::CapturePattern`] spelling
///   at all, so configuration cannot name it and the walk never enters it —
///   while a nested `sub/.git` is ordinary content, captured exactly as a
///   whole-project Capture captures it.
/// - [`Self::EveryDepth`] is the operator-anchored reading, for a walk whose
///   anchor may sit *above* a project rather than at one. There, a nested
///   `.giwri` is some project's engine-private state rather than content, and
///   entering it would be reading another project's storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservedNamePolicy {
    /// Refuse a reserved name only as a project-relative first segment.
    FirstSegment,
    /// Refuse a reserved name wherever it appears.
    EveryDepth,
}

impl ReservedNamePolicy {
    /// Whether this policy refuses `name` at a depth the authored pattern
    /// vocabulary does not already refuse on its own.
    ///
    /// The first segment needs no answer here: a reserved name there has no
    /// `CapturePattern`, and that rejection is what a project-anchored walk
    /// already reads as "never enter this". This method therefore adds exactly
    /// the nested refusals [`Self::EveryDepth`] contributes and nothing else,
    /// so neither policy states the reserved names twice.
    #[must_use]
    pub fn refuses_nested(self, name: &str) -> bool {
        self.refuses_nested_bytes(name.as_bytes())
    }

    /// The byte-oriented twin of [`Self::refuses_nested`].
    ///
    /// A path component walked off the filesystem, or spelled by a caller
    /// (Publish's destination, in particular), is raw OS bytes and is not
    /// guaranteed to be valid UTF-8. `ENGINE_RESERVED_CAPTURE_SEGMENTS` is
    /// itself ASCII, so a component that is not valid UTF-8 can never equal
    /// one of them and this correctly answers `false` rather than needing a
    /// lossy conversion. This is the one comparison against the reserved
    /// vocabulary in the crate; [`Self::refuses_nested`] delegates to it so a
    /// byte-oriented and a `str`-oriented caller never drift apart.
    #[must_use]
    pub fn refuses_nested_bytes(self, name: &[u8]) -> bool {
        matches!(self, Self::EveryDepth)
            && ENGINE_RESERVED_CAPTURE_SEGMENTS
                .iter()
                .any(|reserved| reserved.as_bytes() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::ReservedNamePolicy;

    /// The project-anchored policy refuses at least everything the authored
    /// Capture vocabulary refuses. `EnginePrivateRoot::classifies` knows only
    /// `.giwri`, so the pin is written against the wider capture vocabulary and
    /// notes the classifier's narrower scope rather than asserting equality.
    #[test]
    fn the_reserved_name_policy_agrees_with_the_authored_capture_vocabulary() {
        use giwri_definition::{CapturePattern, CapturePatternError};

        for name in giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS {
            assert_eq!(
                CapturePattern::new(name).expect_err("a reserved name has no authored spelling"),
                CapturePatternError::EngineReserved(name),
                "{name} has no authored spelling at the first segment"
            );
            assert!(
                !ReservedNamePolicy::FirstSegment.refuses_nested(name),
                "the first segment is already refused by the pattern vocabulary"
            );
            assert!(ReservedNamePolicy::EveryDepth.refuses_nested(name));
        }

        // The engine-private-root classifier is narrower: it knows only the
        // engine's own state directory, so it is a subset of the vocabulary
        // above rather than an equal of it.
        let engine = giwri_domain::EnginePrivateRoot::giwri_state();
        assert_eq!(
            engine.location().as_str(),
            giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS[0]
        );
        assert!(
            giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS.len() > 1,
            "the capture vocabulary is a strict superset of the classifier's"
        );

        assert!(!ReservedNamePolicy::EveryDepth.refuses_nested("src"));
        assert!(!ReservedNamePolicy::FirstSegment.refuses_nested("src"));
    }

    /// The byte-slice entry point is the one Publish can call with a raw OS
    /// path component that need not be valid UTF-8, and it must agree with
    /// the `str` entry point everywhere the `str` one is answerable, plus
    /// answer `false` rather than panic on bytes no `str` could represent.
    #[test]
    fn the_byte_slice_reserved_name_check_agrees_with_the_str_one_and_never_panics() {
        for name in giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS {
            assert_eq!(
                ReservedNamePolicy::EveryDepth.refuses_nested(name),
                ReservedNamePolicy::EveryDepth.refuses_nested_bytes(name.as_bytes()),
            );
            assert_eq!(
                ReservedNamePolicy::FirstSegment.refuses_nested(name),
                ReservedNamePolicy::FirstSegment.refuses_nested_bytes(name.as_bytes()),
            );
        }
        assert_eq!(
            ReservedNamePolicy::EveryDepth.refuses_nested("src"),
            ReservedNamePolicy::EveryDepth.refuses_nested_bytes(b"src"),
        );

        // An incomplete two-byte UTF-8 lead: not valid UTF-8, so no `str` can
        // name it, but a filesystem component can be exactly these bytes.
        // Built from a non-`const` array rather than written as one literal
        // so `rustc`'s literal-UTF-8 lint judges the runtime value rather
        // than complaining about a `str::from_utf8` call it can prove fails
        // at compile time.
        let lead: u8 = 0xC3;
        let non_utf8 = [lead, b'('];
        assert!(std::str::from_utf8(&non_utf8).is_err());
        assert!(!ReservedNamePolicy::EveryDepth.refuses_nested_bytes(&non_utf8));
        assert!(!ReservedNamePolicy::FirstSegment.refuses_nested_bytes(&non_utf8));
    }
}

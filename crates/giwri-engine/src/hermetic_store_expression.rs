//! The Nix expression GIWRI writes for a package-set Runtime source.
//!
//! `agent-plans/2026-12-04-nix-runtime-definitions.md` §2.2. An installable is
//! Nix's own text and GIWRI carries it; a package set is GIWRI's, and so is the
//! expression it becomes. That expression is rendered here, deterministically,
//! from the authored set and the recorded nixpkgs pin, and nowhere else.
//!
//! # What purity rests on
//!
//! `nix build --file` evaluates impurely: `builtins.getEnv` and
//! `builtins.currentSystem` both answer without `--impure`. So the purity of a
//! rendered expression is not Nix's to give, and rests on two guarantees GIWRI
//! makes together:
//!
//! - **this template**, which spells no `getEnv`, no `<…>` search-path lookup,
//!   and no path literal, and passes nixpkgs an explicit `config` and
//!   `overlays`, so the account's own nixpkgs configuration is never read; and
//! - **the tooling's cleared environment**
//!   (`crate::hermetic_store_tooling`), which passes the child only `HOME` and
//!   `NIX_SSL_CERT_FILE`, so the environment nixpkgs itself consults is empty.
//!
//! The one impure input that remains is deliberate: the platform is
//! `builtins.currentSystem`, which is the same Nix's `system` the result
//! already records verbatim.
//!
//! # Determinism, and why a template change cannot rewrite history
//!
//! Packages arrive as a sorted set and are emitted only as string literals of
//! characters the grammar admits (`giwri_grammar::NixAttributePath`), so the
//! same definition and pin render the same bytes on every machine. The header
//! carries [`EXPRESSION_LAYOUT`]. A later layout renders new bytes for the same
//! definition — and that is all it does: every result names the exact bytes it
//! evaluated (`provider_input`), so no earlier result is reinterpreted.

use giwri_grammar::{NixPackageSet, NixpkgsRevision};

/// The layout of the expression [`render`] writes. Stated in the header, and
/// in every result, so bytes from two layouts are never mistaken for one.
pub(crate) const EXPRESSION_LAYOUT: u32 = 1;

/// Where a pinned nixpkgs revision's source is fetched from (owner decision O2:
/// the GitHub archive, with no mirror setting).
const ARCHIVE_PREFIX: &str = "https://github.com/NixOS/nixpkgs/archive/";

/// The archive URL one revision's source is fetched from.
pub(crate) fn archive_url(revision: &NixpkgsRevision) -> String {
    format!("{ARCHIVE_PREFIX}{}.tar.gz", revision.as_str())
}

/// The store name a revision's source is fetched under, by `nix-prefetch-url`
/// and by the rendered `fetchTarball` alike.
///
/// It names the revision rather than being Nix's default `source`, so a
/// recorded hash can only be satisfied by that revision's archive: two
/// revisions' sources never share a store path, and a pin copied from one
/// revision to another names a path no fetch of the other can produce.
pub(crate) fn source_name(revision: &NixpkgsRevision) -> String {
    format!("nixpkgs-{}", revision.as_str())
}

/// The characters Nix's base-32 encoding of a hash uses.
const BASE32_ALPHABET: &[u8] = b"0123456789abcdfghijklmnpqrsvwxyz";

/// How many base-32 characters a `sha256` is.
const SHA256_BASE32_LENGTH: usize = 52;

/// A nixpkgs source pin: the `sha256` of the unpacked archive, in Nix's
/// base-32 spelling.
///
/// One validator for both places a pin comes from, because both are about to
/// be rendered into code: what a fresh `nix-prefetch-url` printed, and what a
/// merged-in history recorded. Neither is trusted to be well formed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct NixpkgsPin(String);

impl NixpkgsPin {
    /// Parses `text` as exactly one 52-character base-32 `sha256`.
    ///
    /// 52 characters carry 260 bits for 256, so the leading character holds a
    /// single bit and is `0` or `1`; Nix refuses anything else, and so does
    /// this.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let well_formed = bytes.len() == SHA256_BASE32_LENGTH
            && matches!(bytes[0], b'0' | b'1')
            && bytes.iter().all(|byte| BASE32_ALPHABET.contains(byte));
        well_formed.then(|| Self(text.to_owned()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// The expression `set` becomes, fetching its nixpkgs as `pin`.
pub(crate) fn render(set: &NixPackageSet, pin: &NixpkgsPin) -> String {
    let mut paths = String::new();
    for package in set.packages() {
        paths.push_str("    [");
        for component in package.components() {
            paths.push_str(" \"");
            paths.push_str(component);
            paths.push('"');
        }
        paths.push_str(" ]\n");
    }
    format!(
        "# GIWRI Nix package set, expression layout {EXPRESSION_LAYOUT}.\n\
         let\n  \
           pkgs = import (builtins.fetchTarball {{\n    \
             name = \"{name}\";\n    \
             url = \"{url}\";\n    \
             sha256 = \"{pin}\";\n  \
           }}) {{\n    \
             system = builtins.currentSystem;\n    \
             config = {{ }};\n    \
             overlays = [ ];\n  \
           }};\n\
         in\n\
         pkgs.buildEnv {{\n  \
           name = \"giwri-runtime\";\n  \
           paths = map (path: pkgs.lib.getAttrFromPath path pkgs) [\n\
         {paths}  ];\n\
         }}\n",
        name = source_name(set.nixpkgs()),
        url = archive_url(set.nixpkgs()),
        pin = pin.as_str(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::NixAttributePath;
    use std::collections::BTreeSet;

    const REVISION: &str = "478c8314389ef60a6286b825d8ab363ab62f73bd";
    const PIN: &str = "0bbh1j40p71hp1z3n9857zy0hdf5m4q2xnlml139xc7kks5xrjp6";

    fn set(packages: &[&str]) -> NixPackageSet {
        NixPackageSet::new(
            NixpkgsRevision::parse(REVISION).expect("a revision"),
            packages
                .iter()
                .map(|package| NixAttributePath::parse(package).expect("a path"))
                .collect(),
        )
        .expect("a bounded set")
    }

    fn pin() -> NixpkgsPin {
        NixpkgsPin::parse(PIN).expect("the measured pin")
    }

    /// The bytes are pinned: this is the expression Step 0 measured realizing
    /// a `buildEnv` with `bin/`, and every result names bytes like these.
    #[test]
    fn the_rendered_expression_is_pinned() {
        assert_eq!(
            render(
                &set(&["coreutils", "python3Packages.numpy", "bashInteractive"]),
                &pin()
            ),
            "# GIWRI Nix package set, expression layout 1.\n\
             let\n\
             \x20 pkgs = import (builtins.fetchTarball {\n\
             \x20   name = \"nixpkgs-478c8314389ef60a6286b825d8ab363ab62f73bd\";\n\
             \x20   url = \"https://github.com/NixOS/nixpkgs/archive/\
             478c8314389ef60a6286b825d8ab363ab62f73bd.tar.gz\";\n\
             \x20   sha256 = \"0bbh1j40p71hp1z3n9857zy0hdf5m4q2xnlml139xc7kks5xrjp6\";\n\
             \x20 }) {\n\
             \x20   system = builtins.currentSystem;\n\
             \x20   config = { };\n\
             \x20   overlays = [ ];\n\
             \x20 };\n\
             in\n\
             pkgs.buildEnv {\n\
             \x20 name = \"giwri-runtime\";\n\
             \x20 paths = map (path: pkgs.lib.getAttrFromPath path pkgs) [\n\
             \x20   [ \"bashInteractive\" ]\n\
             \x20   [ \"coreutils\" ]\n\
             \x20   [ \"python3Packages\" \"numpy\" ]\n\
             \x20 ];\n\
             }\n"
        );
    }

    /// Equal definitions render alike, however they were authored.
    #[test]
    fn equal_definitions_render_alike() {
        assert_eq!(
            render(&set(&["git", "coreutils", "a.b"]), &pin()),
            render(&set(&["a.b", "git", "coreutils"]), &pin())
        );
        assert_ne!(
            render(&set(&["git"]), &pin()),
            render(&set(&["coreutils"]), &pin())
        );
    }

    /// Everything outside a string literal and a comment, which is where
    /// authored text could become code.
    fn code_positions(rendered: &str) -> String {
        let mut code = String::new();
        for line in rendered.lines() {
            if line.trim_start().starts_with('#') {
                continue;
            }
            let mut quoted = false;
            for character in line.chars() {
                if character == '"' {
                    quoted = !quoted;
                    code.push('"');
                } else if !quoted {
                    code.push(character);
                }
            }
            code.push('\n');
        }
        code
    }

    /// Every string literal in the rendering, in order.
    fn literals(rendered: &str) -> Vec<String> {
        rendered
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(|line| {
                line.split('"')
                    .skip(1)
                    .step_by(2)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The template reaches for nothing outside itself: no environment lookup,
    /// no search-path lookup, and no path literal, in code position.
    #[test]
    fn the_template_reaches_for_nothing_outside_itself() {
        let code = code_positions(&render(&set(&["coreutils"]), &pin()));
        assert!(!code.contains("getEnv"), "{code}");
        assert!(!code.contains('<'), "no <…> lookup: {code}");
        assert!(!code.contains('/'), "no path literal: {code}");
        assert!(!code.contains('~'), "no home path: {code}");
        assert!(code.contains("config = { };"), "{code}");
        assert!(code.contains("overlays = [ ];"), "{code}");
    }

    /// A small deterministic generator, so the property below is measured over
    /// many spellings rather than a handful chosen by hand.
    struct Spellings(u64);

    impl Spellings {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn pick(&mut self, from: &[u8]) -> char {
            char::from(
                from[usize::try_from(self.next() % u64::try_from(from.len()).expect("small"))
                    .expect("small")],
            )
        }

        fn component(&mut self) -> String {
            const FIRST: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_";
            const REST: &[u8] =
                b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_'-";
            let length = usize::try_from(self.next() % 12).expect("small");
            std::iter::once(self.pick(FIRST))
                .chain((0..length).map(|_| self.pick(REST)))
                .collect()
        }

        fn path(&mut self) -> String {
            let components = 1 + usize::try_from(self.next() % 3).expect("small");
            (0..components)
                .map(|_| self.component())
                .collect::<Vec<_>>()
                .join(".")
        }
    }

    /// Whatever the grammar admits, no `"`, `\`, or `${` reaches code
    /// position: each package component is one literal holding exactly that
    /// component, and the code around the literals is the template's alone.
    #[test]
    fn no_admitted_package_reaches_code_position() {
        let template = code_positions(&render(&set(&["a"]), &pin()));
        let mut spellings = Spellings(0x9E37_79B9_7F4A_7C15);
        for _ in 0..200 {
            let packages: BTreeSet<String> = (0..8).map(|_| spellings.path()).collect();
            let authored: Vec<&str> = packages.iter().map(String::as_str).collect();
            let rendered = render(&set(&authored), &pin());

            for literal in literals(&rendered) {
                assert!(!literal.contains('"'), "{literal}");
                assert!(!literal.contains('\\'), "{literal}");
                assert!(!literal.contains("${"), "{literal}");
            }
            let components: Vec<String> = authored
                .iter()
                .flat_map(|path| path.split('.').map(str::to_owned))
                .collect();
            let literals = literals(&rendered);
            assert_eq!(
                literals[literals.len() - components.len()..],
                components[..],
                "each component is exactly one literal, in sorted order"
            );
            // The code around the literals differs from the one-package
            // template only by the number of list lines and literals.
            let code = code_positions(&rendered);
            let normalized: String = code
                .lines()
                .filter(|line| !line.trim_start().starts_with("[ \""))
                .collect::<Vec<_>>()
                .join("\n");
            let expected: String = template
                .lines()
                .filter(|line| !line.trim_start().starts_with("[ \""))
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(normalized, expected);
        }
    }

    /// One validator for a fresh prefetch line and a recorded pin alike.
    #[test]
    fn a_pin_is_exactly_one_base32_sha256() {
        assert_eq!(pin().as_str(), PIN);
        assert!(NixpkgsPin::parse(&format!("1{}", &PIN[1..])).is_some());
        for refused in [
            "",
            &PIN[1..],
            &format!("{PIN}0"),
            &format!("2{}", &PIN[1..]),
            &PIN.replace('b', "e"),
            &PIN.to_uppercase(),
            &format!("{} ", &PIN[..51]),
            "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        ] {
            assert_eq!(NixpkgsPin::parse(refused), None, "{refused}");
        }
    }

    /// The store name a revision's source is fetched under names that
    /// revision, so a pin recorded for one revision can only ever be satisfied
    /// by that revision's archive: two revisions never share a store path, even
    /// if a pin were copied from one to the other.
    #[test]
    fn the_source_store_name_names_its_revision() {
        let revision = NixpkgsRevision::parse(REVISION).expect("a revision");
        assert_eq!(source_name(&revision), format!("nixpkgs-{REVISION}"));
        let other = NixpkgsRevision::parse(&"0".repeat(40)).expect("a revision");
        assert_ne!(source_name(&revision), source_name(&other));
    }

    #[test]
    fn the_archive_is_the_revisions_github_tarball() {
        assert_eq!(
            archive_url(&NixpkgsRevision::parse(REVISION).expect("a revision")),
            format!("https://github.com/NixOS/nixpkgs/archive/{REVISION}.tar.gz")
        );
    }
}

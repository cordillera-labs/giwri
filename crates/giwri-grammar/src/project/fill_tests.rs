//! `fill` on a `[ritual.<alias>]` binding: which bound Ritual fills each of
//! the bound parent's Alcoves.

use super::*;

const HEAD: &str = concat!(
    crate::schema_line!(),
    "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
    "[capture]\ninclude = [\"rituals/\"]\n",
    "[ritual.build]\npath = \"rituals/build.ritual.toml\"\n",
    "grimoire = \"grimoire:01890000-0000-7000-8000-000000000001\"\n",
    "[ritual.test]\npath = \"rituals/test.ritual.toml\"\n",
    "grimoire = \"grimoire:01890000-0000-7000-8000-000000000002\"\n",
    "[ritual.sdlc]\npath = \"rituals/sdlc.ritual.toml\"\n",
    "grimoire = \"grimoire:01890000-0000-7000-8000-000000000003\"\n",
);

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

#[test]
fn a_fill_map_names_other_bound_aliases_by_alcove() {
    let config = ProjectConfig::parse(&format!(
        "{HEAD}fill = {{ build = \"build\", check = \"test\" }}\n"
    ))
    .unwrap();
    let sdlc = &config.rituals["sdlc"];
    assert_eq!(
        sdlc.fill,
        BTreeMap::from([
            (name("build"), "build".to_owned()),
            (name("check"), "test".to_owned()),
        ])
    );
    assert!(config.rituals["build"].fill.is_empty());
}

#[test]
fn a_binding_without_fill_is_unchanged() {
    let config = ProjectConfig::parse(HEAD).unwrap();
    assert!(
        config
            .rituals
            .values()
            .all(|binding| binding.fill.is_empty())
    );
}

#[test]
fn a_fill_naming_no_other_bound_alias_is_refused_at_its_key() {
    for (fill, location) in [
        ("{ build = \"nothing\" }", "ritual.sdlc.fill.build"),
        ("{ build = \"sdlc\" }", "ritual.sdlc.fill.build"),
        ("{ \"a.b\" = \"build\" }", "ritual.sdlc.fill.a.b"),
    ] {
        let error = ProjectConfig::parse(&format!("{HEAD}fill = {fill}\n")).unwrap_err();
        assert_eq!(error.location(), location, "{fill}");
        assert!(
            matches!(error.kind(), DefinitionErrorKind::InvalidFill(_)),
            "{fill}: {:?}",
            error.kind()
        );
    }
    let typed = ProjectConfig::parse(&format!("{HEAD}fill = {{ build = 1 }}\n")).unwrap_err();
    assert_eq!(typed.location(), "ritual.sdlc.fill.build");
}

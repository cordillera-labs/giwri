//! The rules only an author is held to: a slot whose value is a file is not
//! at a directory the engine makes, and a Gather declares no slots.

use super::*;

fn plain_with(body: &str) -> Composition {
    composed(
        &format!(
            "{}[ritual]\nname = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.a]\ncommand = [\"true\"]\n{body}",
            giwri_grammar::schema_line!()
        ),
        &[],
    )
}

fn slot_at(scope: &str, path: &str, slot: &str, kind: &str) -> Composition {
    plain_with(&format!(
        "binding = [{{ kind = \"{scope}\", path = \"{path}\" }}]\nslots.v = {{ path = \"{slot}\", kind = \"{kind}\" }}\n"
    ))
}

#[test]
fn a_file_valued_slot_at_a_fresh_directory_is_refused() {
    for scope in ["create", "scratch"] {
        for kind in ["file", "json", "collection"] {
            for (path, slot) in [
                ("/result.json", "/result.json"),
                ("/result.json/", "/result.json"),
                ("/out/v/inner", "/out/v"),
            ] {
                let refusal = slot_at(scope, path, slot, kind)
                    .check_authoring()
                    .unwrap_err();
                assert_eq!(
                    located(&refusal),
                    (
                        "admission:SlotAtFreshDirectory".to_owned(),
                        Component::Root,
                        "ritual.summon.a.slots.v".to_owned()
                    ),
                    "{scope} {path} {slot} {kind}"
                );
            }
        }
    }
    assert_eq!(
        slot_at("create", "/result.json", "/result.json", "file")
            .check_authoring()
            .unwrap_err()
            .message(),
        "slot 'v' is a file at '/result.json', and the create binding at '/result.json' makes a \
         directory there; bind the directory that will hold it instead, for example \
         '/out/' with the slot at '/out/result.json'"
    );
}

#[test]
fn a_slot_inside_a_fresh_directory_or_a_tree_at_it_is_accepted() {
    for composition in [
        slot_at("create", "/out/", "/out/v.json", "json"),
        slot_at("create", "/out/", "/out/", "tree"),
        slot_at("create", "/output", "/out", "file"),
        plain_with("slots.v = { stream = \"stdout\", kind = \"file\" }\n"),
        // An edited input is the value it was bound to, so a file stays one.
        composed(
            concat!(
                giwri_grammar::schema_line!(),
                "[ritual]\nname = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n",
                "[ritual.summon.a]\ncommand = [\"true\"]\nslots.v = { stream = \"stdout\", kind = \"file\" }\n",
                "[ritual.summon.b]\ncommand = [\"true\"]\n",
                "input = [{ from = \"a.v\", target = \"/v\", access = \"read\" }]\n",
                "binding = [{ kind = \"edit\", path = \"/v\" }]\nslots.v = { path = \"/v\", kind = \"file\" }\n",
            ),
            &[],
        ),
        composed(PARENT, &[("build", BUILD)]),
    ] {
        assert_eq!(composition.check_authoring(), Ok(()));
    }
}

#[test]
fn the_refusal_is_located_in_the_component_that_wrote_the_slot() {
    let broken = TEST
        .replace("path = \"/out/\"", "path = \"/report.txt\"")
        .replace("/out/report.txt", "/report.txt");
    let refusal = composed(&two_alcoves(), &[("build", BUILD), ("test", &broken)])
        .check_authoring()
        .unwrap_err();
    assert_eq!(
        (refusal.component().clone(), refusal.location()),
        (
            Component::Fill(name("test")),
            "ritual.summon.unit.slots.report"
        )
    );
}

/// A parent is recorded where nothing fills its Alcoves, and a plain Ritual
/// is recorded the same way: both are authored text.
#[test]
fn recording_holds_a_ritual_to_it_with_or_without_alcoves() {
    let parent = PARENT.replace(
        "slots.work = { path = \"/out/work\", kind = \"tree\" }\n",
        "slots.work = { path = \"/out/work\", kind = \"tree\" }\nslots.note = { path = \"/out\", kind = \"file\" }\n",
    );
    assert_ne!(parent, PARENT);
    for (text, location) in [
        (parent.as_str(), "ritual.summon.implement.slots.note"),
        (
            &BUILD.replace(
                "slots.log = { stream = \"stderr\", kind = \"file\" }",
                "slots.log = { path = \"/dist\", kind = \"file\" }",
            ),
            "ritual.summon.compile.slots.log",
        ),
    ] {
        let refusal = Composition::check_parent(text).unwrap_err();
        assert_eq!(refusal.location(), location, "{refusal}");
    }
}

/// A fill body with a population, and the line a Gather no longer has.
const GATHERED: &str = concat!(
    "[ritual.summon.list]\ncommand = [\"true\"]\nafter = [\"unit\"]\nslots.items = { stream = \"stdout\", kind = \"collection\" }\n",
    "[ritual.expansion.parts]\ntemplate = \"part\"\ncollection = \"list.items\"\nkey = \"id\"\n",
    "[ritual.summon.part]\ncommand = [\"true\"]\ninput = [{ from = \"expansion.item\", target = \"/item\", access = \"read\" }]\nslots.v = { stream = \"stdout\", kind = \"file\" }\n",
    "[ritual.gather.all]\nexpansion = \"parts\"\nmember-slot = \"v\"\n",
);
const DECLARED: &str = "slots.population = { kind = \"collection\" }\n";

/// The line says nothing, so it changes no identity, and a composition reads
/// it; an author is told to delete it, in whichever document has it.
#[test]
fn a_gather_that_declares_its_output_is_refused_where_it_was_written() {
    let plain = format!(
        "{}[ritual]\nname = \"r\"\nentries = [\"unit\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.unit]\ncommand = [\"true\"]\n{GATHERED}",
        giwri_grammar::schema_line!()
    );
    let spelled = format!("{plain}{DECLARED}");
    let (without, with) = (composed(&plain, &[]), composed(&spelled, &[]));
    assert_eq!(without.flattened_definition(), with.flattened_definition());
    assert_eq!(without.check_authoring(), Ok(()));
    let refusal = with.check_authoring().unwrap_err();
    assert_eq!(
        (located(&refusal), refusal.message().as_str()),
        (
            (
                "admission:GatherSlotsDeclared".to_owned(),
                Component::Root,
                "ritual.gather.all.slots".to_owned()
            ),
            "every Gather has the one output 'population' without declaring it; delete this line"
        )
    );
    assert_eq!(
        Composition::check_parent(&spelled).unwrap_err().location(),
        "ritual.gather.all.slots"
    );
    assert!(Composition::check_parent(&plain).is_ok());

    let test = format!("{TEST}{GATHERED}{DECLARED}");
    let refusal = composed(&two_alcoves(), &[("build", BUILD), ("test", &test)])
        .check_authoring()
        .unwrap_err();
    assert_eq!(
        (refusal.component().clone(), refusal.location()),
        (Component::Fill(name("test")), "ritual.gather.all.slots")
    );
}

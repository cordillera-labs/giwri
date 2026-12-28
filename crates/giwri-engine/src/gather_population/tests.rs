use super::*;
use crate::expansion_records::tests::refuses_any_damage;

/// The two worked examples of `docs/gather-population-record-encoding.md`,
/// whose digests were computed by another BLAKE3 implementation.
const WORKED: &str = r#"{"member":[{"disposition":"cancelled","disposition_detail":{"code":"group_stop","terminal_evidence":{"started":false}},"evidence":{"log":null,"result":null},"item":{"input":"c.json","scenario_id":"gamma"},"key":"gamma","outcomes":null,"resolution":{"log":null,"result":null}},{"disposition":"execution_failed","disposition_detail":{"code":"nonzero_exit","terminal_evidence":{"exit_code":2}},"evidence":{"log":"file-content:b3:fc6b091882f8efdfb1690ca05efeb57a15865e15aada58ad6923fdc8d8bb748d","result":null},"item":{"input":"b.json","scenario_id":"beta"},"key":"beta","outcomes":null,"resolution":{"log":null,"result":null}},{"disposition":"resolved","disposition_detail":null,"evidence":{"log":null,"result":null},"item":{"input":"a.json","scenario_id":"alpha"},"key":"alpha","outcomes":["pass"],"resolution":{"log":"file-content:b3:08256c83190c091c11986bc1bfb86f5f984a32e1ecde1863364549a732e1ad01","result":"json-value:b3:d1efd668b9dce64b9f5d3c327fc7cccbb9e8a25d6b1c31f19bb6a3fbd13798f5"}}],"outcomes":[],"schema":2}"#;
const WORKED_DIGEST: &str =
    "gather-population:b3:cfbc387b8a7993a96b26bb12093d8268c4a71a6f430b7f0e1c176a3b31996665";
const EMPTY: &str = r#"{"member":[],"outcomes":["none"],"schema":2}"#;
const EMPTY_DIGEST: &str =
    "gather-population:b3:f6c6e517acdeb6b3b444baf3260f60fd9d010379a96d975434df37748ca5f211";

fn name(text: &str) -> Name {
    Name::new(text).unwrap()
}

fn item(input: &str, key: &str) -> CanonicalJson {
    CanonicalJson::parse(format!(r#"{{"input":"{input}","scenario_id":"{key}"}}"#).as_bytes())
        .unwrap()
}

fn one(
    key: &str,
    input: &str,
    fate: MemberFate,
    log: Option<&[u8]>,
    result: Option<&[u8]>,
) -> PopulationMember {
    PopulationMember {
        key: key.to_owned(),
        item: item(input, key),
        fate,
        slots: BTreeMap::from([
            (
                name("log"),
                log.map(|bytes| ContentDigest::compute(DigestDomain::FileContent, bytes)),
            ),
            (
                name("result"),
                result.map(|bytes| ContentDigest::compute(DigestDomain::JsonValue, bytes)),
            ),
        ]),
    }
}

fn worked() -> Vec<PopulationMember> {
    vec![
        one(
            "alpha",
            "a.json",
            MemberFate::Resolved(vec![name("pass")]),
            Some(b"alpha log\n"),
            Some(br#"{"score":3}"#),
        ),
        one(
            "beta",
            "b.json",
            MemberFate::Failed(DispositionDetail::nonzero_exit(2)),
            Some(b"beta failed\n"),
            None,
        ),
        one(
            "gamma",
            "c.json",
            MemberFate::Cancelled { started: false },
            None,
            None,
        ),
    ]
}

#[test]
fn the_worked_examples_reproduce_byte_for_byte() {
    let mut members = worked();
    for _ in 0..members.len() {
        members.rotate_left(1);
        let population = GatherPopulation::new(members.clone(), Vec::new()).unwrap();
        assert_eq!(population.to_canonical_bytes(), WORKED.as_bytes());
        assert_eq!(population.digest().to_string(), WORKED_DIGEST);
        assert_eq!(GatherPopulation::decode(WORKED.as_bytes()), Ok(population));
    }
    let empty = GatherPopulation::new(Vec::new(), vec![name("none")]).unwrap();
    assert_eq!(empty.to_canonical_bytes(), EMPTY.as_bytes());
    assert_eq!(empty.digest().to_string(), EMPTY_DIGEST);
    let decoded = GatherPopulation::decode(EMPTY.as_bytes()).unwrap();
    assert_eq!(decoded.members(), []);
    assert_eq!(decoded.outcomes(), [name("none")]);
    refuses_any_damage(WORKED.as_bytes(), GatherPopulation::decode);
    refuses_any_damage(EMPTY.as_bytes(), GatherPopulation::decode);
}

#[test]
fn a_started_cancellation_is_another_fact() {
    let fate = MemberFate::Cancelled { started: true };
    let population =
        GatherPopulation::new(vec![one("a", "a", fate, None, None)], Vec::new()).unwrap();
    let bytes = population.to_canonical_bytes();
    assert!(
        String::from_utf8(bytes.clone())
            .unwrap()
            .contains(r#""started":true"#)
    );
    assert_eq!(GatherPopulation::decode(&bytes), Ok(population));
}

#[test]
fn a_population_that_contradicts_itself_is_refused() {
    let refused = |change: &dyn Fn(&mut Vec<PopulationMember>)| {
        let mut members = worked();
        change(&mut members);
        assert!(GatherPopulation::new(members, Vec::new()).is_err());
    };
    refused(&|members| members[1].key = "alpha".to_owned());
    refused(&|members| {
        members[1].slots.remove(&name("log"));
    });
    refused(&|members| {
        members[0].slots.insert(
            name("log"),
            Some(ContentDigest::compute(DigestDomain::Waking, b"")),
        );
    });
    refused(&|members| members[0].fate = MemberFate::Resolved(vec![name("b"), name("a")]));
    refused(&|members| {
        members[1].fate = MemberFate::Failed(DispositionDetail::mapped_key_invalid(0));
    });
    assert!(GatherPopulation::new(Vec::new(), vec![name("a"), name("a")]).is_err());
}

#[test]
fn bytes_no_encoder_writes_are_refused() {
    let gamma = r#""disposition":"cancelled""#;
    let stop = r#"{"code":"group_stop","terminal_evidence":{"started":false}}"#;
    let null = r#""disposition_detail":null"#;
    for (from, to) in [
        // Another layout, an unknown member, a missing one.
        (r#""schema":2"#, r#""schema":1"#),
        (r#""schema":2"#, r#""schema":2,"site":"x""#),
        (r#""outcomes":[],"#, ""),
        (r#""outcomes":[],"#, r#""outcomes":[7],"#),
        // Classes this population cannot carry.
        (gamma, r#""disposition":"skipped""#),
        (gamma, r#""disposition":"input_conflicted""#),
        (gamma, r#""disposition":"publish_ambiguous""#),
        (gamma, r#""disposition":"publish_conflict""#),
        // A detail of another class, and a class with no detail.
        (gamma, r#""disposition":"execution_failed""#),
        (stop, r#"{"code":"timeout","terminal_evidence":null}"#),
        (r#""code":"nonzero_exit""#, r#""code":"unheard_of""#),
        // Labels on a member that did not resolve, and none on one that did.
        (
            r#""key":"beta","outcomes":null"#,
            r#""key":"beta","outcomes":[]"#,
        ),
        (r#""outcomes":["pass"]"#, r#""outcomes":null"#),
        // A value in the wrong map, a wrong slot set, and unreadable values.
        (
            r#""resolution":{"log":null,"result":null}"#,
            r#""resolution":{"log":"tree:b3:00","result":null}"#,
        ),
        (
            r#""evidence":{"log":null,"result":null},"item":{"input":"a.json""#,
            r#""evidence":{"log":null},"item":{"input":"a.json""#,
        ),
        (
            r#""resolution":{"log":null"#,
            r#""resolution":{"Not A Name":null"#,
        ),
        (r#""key":"gamma""#, r#""key":7"#),
    ] {
        let text = WORKED.replacen(from, to, 1);
        assert_ne!(text, WORKED, "{from}");
        assert!(GatherPopulation::decode(text.as_bytes()).is_err(), "{to}");
    }
    let publish = WORKED
        .replacen(gamma, r#""disposition":"publish_ambiguous""#, 1)
        .replacen(&format!(r#""disposition_detail":{stop}"#), null, 1);
    assert!(GatherPopulation::decode(publish.as_bytes()).is_err());
    let value = CanonicalJson::parse(WORKED.as_bytes()).unwrap();
    let members = value.members().unwrap()[0].1.items().unwrap();
    let reversed = body_with_schema(
        GatherPopulation::SCHEMA,
        vec![
            member(
                "member",
                CanonicalJson::array(members.iter().rev().cloned()),
            ),
            member("outcomes", names_value(&[])),
        ],
    );
    assert!(GatherPopulation::decode(&reversed).is_err());
}

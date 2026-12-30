//! The one walk reaches every reference a Ritual holds, and every mapper's
//! refusal propagates from wherever it was raised.

use super::*;
use crate::composition::rename::{self, Mapper, Site, map_ritual};
use giwri_grammar::{AdmissionValuePath, ReportKind, ReportQualifier, SlotRef};

/// Every reference kind the grammar has, in one unvalidated fill.
const VISITED: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"f\"\nentries = [\"s\"]\n",
    "[ritual.summon.s]\ncommand = [\"true\"]\nstdin = { from = \"contract.source\" }\n",
    "max_visits = { from = \"invocation.n\" }\n",
    "after = [\"p\"]\n",
    "when = { producer = \"g\", outcome = \"x\" }\n",
    "again = { all = [{ producer = \"g\", outcome = \"x\" }, { value = \"s.v.ok\", eq = true }, { any = [{ exhausted = \"s\" }] }] }\n",
    "state.t = { kind = \"tree\", initial = \"contract.source\", previous = \"s.out\" }\n",
    "input = [\n",
    "  { evidence-from = \"s.out\", target = \"/e\", access = \"read\" },\n",
    "  { from = \"s.iteration.number\", env = \"N\", when = { producer = \"s\", disposition = \"resolved\" } },\n",
    "  { from = \"s.state.t\", target = \"/t\", access = \"read\" },\n",
    "  { from = \"s.disposition\", target = \"/d.json\", access = \"read\" },\n",
    "  { from = \"invocation.n\", env = \"M\" },\n",
    "  { from = \"contract.source\", target = \"/c\", access = \"read\", optional = true },\n",
    "]\n",
    "[ritual.expansion.e]\ntemplate = \"s\"\ncollection = \"s.items\"\nkey = \"k\"\n",
    "[ritual.gather.g]\nexpansion = \"e\"\nmember-slot = \"out\"\n",
    "[ritual.group.h]\nmembers = [\"s\"]\noutcomes.x = { all = \"x\" }\n",
    "[ritual.summon.p]\npublish = { from = \"s.out\", destination = \"out/\" }\n",
    "[ritual.contract]\noutcomes = []\nresult = \"s\"\n",
    "input.source = { kind = \"tree\", standalone = \"project.capture\" }\n",
    "[ritual.acknowledge]\ns = { side_branch_per_visit = true, unhandled_failure = [\"execution_failed\"], timing_dependent_input = [\"s.out\", \"not a path\"] }\n",
);

fn visited() -> ConsumerRitualDocument {
    ConsumerRitualDocument::parse(VISITED).unwrap()
}

/// Every site the walk reaches, in order.
#[derive(Default)]
struct Record(Vec<String>);

impl Mapper for Record {
    type Error = ();

    fn path(&mut self, path: &AdmissionValuePath, site: &Site) -> Result<AdmissionValuePath, ()> {
        self.0.push(site.location.clone());
        Ok(path.clone())
    }
    fn slot(&mut self, slot: &SlotRef, site: &Site) -> Result<SlotRef, ()> {
        self.0.push(site.location.clone());
        Ok(slot.clone())
    }
    fn producer(&mut self, name: &Name, site: &Site) -> Result<Name, ()> {
        self.0.push(site.location.clone());
        Ok(name.clone())
    }
    fn exhausted(&mut self, name: &Name, site: &Site) -> Result<Name, ()> {
        self.0.push(site.location.clone());
        Ok(name.clone())
    }
    fn construct(&mut self, name: &Name, site: &Site) -> Result<Name, ()> {
        self.0.push(site.location.clone());
        Ok(name.clone())
    }
}

/// Refuses the `n`th reference the walk reaches, wherever it is.
struct FailAt(usize);

impl FailAt {
    fn step(&mut self, site: &Site) -> Result<(), String> {
        if self.0 == 0 {
            return Err(site.location.clone());
        }
        self.0 -= 1;
        Ok(())
    }
}

impl Mapper for FailAt {
    type Error = String;

    fn path(
        &mut self,
        path: &AdmissionValuePath,
        site: &Site,
    ) -> Result<AdmissionValuePath, String> {
        self.step(site).map(|()| path.clone())
    }
    fn slot(&mut self, slot: &SlotRef, site: &Site) -> Result<SlotRef, String> {
        self.step(site).map(|()| slot.clone())
    }
    fn producer(&mut self, name: &Name, site: &Site) -> Result<Name, String> {
        self.step(site).map(|()| name.clone())
    }
    fn exhausted(&mut self, name: &Name, site: &Site) -> Result<Name, String> {
        self.step(site).map(|()| name.clone())
    }
    fn construct(&mut self, name: &Name, site: &Site) -> Result<Name, String> {
        self.step(site).map(|()| name.clone())
    }
}

/// Keeps every reference through the trait's defaults.
struct Keep;

impl Mapper for Keep {
    type Error = ();

    fn path(&mut self, path: &AdmissionValuePath, _: &Site) -> Result<AdmissionValuePath, ()> {
        Ok(path.clone())
    }
}

#[test]
fn a_refusal_at_any_site_is_the_walks_refusal_located_there() {
    let document = visited();
    let mut record = Record::default();
    map_ritual(document.ritual(), &mut record).unwrap();
    let sites = record.0;
    assert!(sites.len() > 20, "{sites:?}");
    for (index, site) in sites.iter().enumerate() {
        assert_eq!(
            map_ritual(document.ritual(), &mut FailAt(index))
                .err()
                .as_ref(),
            Some(site)
        );
    }
    assert!(map_ritual(document.ritual(), &mut FailAt(sites.len())).is_ok());
}

#[test]
fn the_default_mapper_keeps_every_reference() {
    let document = visited();
    assert_eq!(
        &map_ritual(document.ritual(), &mut Keep).unwrap(),
        document.ritual()
    );
}

#[test]
fn namespacing_renames_every_producer_a_path_can_name() {
    let document = visited();
    let renamed = rename::namespaced_fill(&name("a"), document.ritual(), &BTreeMap::new());
    let inputs: Vec<String> = renamed.summons[&name("a/s")]
        .control
        .inputs
        .iter()
        .map(|input| format!("{:?}", input.source))
        .collect();
    let rendered = inputs.join(" ");
    for spelled in ["\"a/s\"", "Invocation"] {
        assert!(rendered.contains(spelled), "{rendered}");
    }
    assert!(!rendered.contains("Name(\"s\")"), "{rendered}");
    // An unbound contract read is kept as written, namespaced.
    assert!(rendered.contains("\"a/contract\""), "{rendered}");
}

#[test]
fn standalone_substitution_replaces_only_bound_contract_reads() {
    let document = visited();
    let capture = AdmissionValuePath::parse("project.capture").unwrap();
    let substituted = rename::substituted(
        document.ritual(),
        &BTreeMap::from([(name("source"), capture.clone())]),
    );
    let s = &substituted.summons[&name("s")];
    assert_eq!(s.control.stdin.as_ref().unwrap().source, capture);
    let unbound = rename::substituted(document.ritual(), &BTreeMap::new());
    assert_eq!(&unbound, document.ritual());
}

#[test]
fn only_a_named_timing_qualifier_is_mapped_as_a_read() {
    let site = Site {
        location: "ritual.acknowledge.s".to_owned(),
        role: rename::Role::Qualifier,
    };
    let whole = ReportQualifier::Whole;
    for kind in [
        ReportKind::TimingDependentInput,
        ReportKind::UnhandledFailure,
    ] {
        assert_eq!(
            rename::map_qualifier(kind, &whole, &site, &mut FailAt(0)),
            Ok(whole.clone())
        );
    }
}

#[test]
fn a_fill_local_check_reads_a_gathers_slots_and_labels() {
    // No contract read, so the checks reach the result and the outputs.
    let text = VISITED.replace("contract.source", "s.out");
    let document = ConsumerRitualDocument::parse(&text).unwrap();
    assert!(matches!(
        document.composition(),
        Some(giwri_grammar::CompositionDeclarations::Contract(_))
    ));
    if let Some(giwri_grammar::CompositionDeclarations::Contract(contract)) = document.composition()
    {
        let mut gathered = contract.clone();
        gathered.result = name("g");
        gathered.contract.outcomes.insert(name("x"));
        assert_eq!(
            checks_code(document.ritual(), &gathered),
            Some("invalid_contract"),
            "a gather declaring no outcome label is not the contract's"
        );
        let mut output = contract.clone();
        output.output_from.insert(
            name("pop"),
            SlotRef {
                producer: name("g"),
                slot: name("population"),
            },
        );
        output.contract.outputs.insert(
            name("pop"),
            giwri_grammar::ValueContract::opaque(giwri_grammar::SlotKind::Tree),
        );
        for (slot, why) in [
            (
                "population",
                "'g.population' is a Gather's population, which only an input of the same Ritual can read",
            ),
            ("other", "'g.other' is no slot of a producer of this Ritual"),
        ] {
            output.output_from.get_mut(&name("pop")).unwrap().slot = name(slot);
            let fault = crate::composition::checks::fill_local(document.ritual(), &output)
                .err()
                .unwrap();
            assert_eq!(
                (fault.code.keyword(), fault.message.as_str()),
                ("invalid_contract", why)
            );
        }
    }
}

fn checks_code(
    ritual: &ConsumerRitual,
    contract: &giwri_grammar::ImportedContract,
) -> Option<&'static str> {
    crate::composition::checks::fill_local(ritual, contract)
        .err()
        .map(|fault| fault.code.keyword())
}

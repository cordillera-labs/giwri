use giwri_engine::{EnvironmentContribution, ProviderText};

/// Durable provider text may seed a live environment contribution without
/// changing its spelling, and equality remains symmetric across the durable
/// and live representations. This exercises both directional `PartialEq`
/// implementations rather than leaving one as an untested convenience path.
#[test]
fn provider_text_and_live_environment_text_compare_symmetrically() {
    let provider = ProviderText::new("PATH").expect("bounded provider text");
    let contribution = EnvironmentContribution::new("PATH", "/usr/bin:/bin");

    assert!(contribution.name().eq(&provider));
    assert!(provider.eq(contribution.name()));
}

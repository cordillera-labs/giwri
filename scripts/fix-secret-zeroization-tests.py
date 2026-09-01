#!/usr/bin/env python3
from pathlib import Path


def replace(path: str, old: str, new: str) -> None:
    p = Path(path)
    text = p.read_text()
    if old not in text:
        raise SystemExit(f"expected text not found in {path}: {old[:140]!r}")
    p.write_text(text.replace(old, new, 1))

# Protocol tests keep the encoded request in its zeroizing wrapper rather than
# converting it back into an ordinary String merely for test convenience.
replace(
    "crates/giwri-sandbox/src/protocol.rs",
    'assert_eq!(decoded, spec, "encoded: {text}");',
    'assert_eq!(decoded, spec, "encoded: {}", text.as_str());',
)
replace(
    "crates/giwri-sandbox/src/protocol.rs",
    '''    fn valid_request() -> String {
        encode_request(&full_spec(), SetupStage::NamespaceCreation).unwrap()
    }
''',
    '''    fn valid_request() -> Zeroizing<String> {
        encode_request(&full_spec(), SetupStage::NamespaceCreation).unwrap()
    }
''',
)

# Spec tests stop asserting the old implicit Clone affordance. The value and
# delivery guarantees are checked through exposure, equality, fixed capacity,
# and the ZeroizeOnDrop compile bound instead.
replace(
    "crates/giwri-sandbox/src/spec.rs",
    '''        built.validate().unwrap();
        assert_eq!(built.clone(), built);
        assert_ne!(built, spec());
''',
    '''        built.validate().unwrap();
        assert_ne!(built, spec());
''',
)
replace(
    "crates/giwri-sandbox/src/spec.rs",
    '''        let delivery = delivering(&[("github-token", "ghp_live")], &[("API_KEY", "sk_live")]);
        let built = spec().delivering(delivery.clone());
''',
    '''        let delivery = delivering(&[("github-token", "ghp_live")], &[("API_KEY", "sk_live")]);
        let built = spec().delivering(delivery);
''',
)
replace(
    "crates/giwri-sandbox/src/spec.rs",
    '''        assert!(format!("{:?}", secret("ghp_live")).contains("<redacted>"));
        assert_eq!(delivery.clone(), delivery);
        assert_ne!(delivery, SecretDelivery::none());
        assert_eq!(secret("a"), secret("a"));
''',
    '''        let carried = secret("ghp_live");
        assert!(format!("{carried:?}").contains("<redacted>"));
        assert_eq!(carried.buffer_capacity(), carried.expose_for_delivery().len());
        fn requires_zeroize_on_drop<T: ZeroizeOnDrop>(_: &T) {}
        requires_zeroize_on_drop(&carried);
        assert_ne!(built.secrets(), &SecretDelivery::none());
        assert_eq!(secret("a"), secret("a"));
''',
)

# Waking tests record a deliberately explicit observation copy rather than
# making SandboxSpec/SecretDelivery cloneable for the sake of a test double.
p = Path("crates/giwri-exec/src/waking.rs")
text = p.read_text()
old = '''    #[derive(Debug)]
    struct Watched {
        timeline: Timeline,
        behaviour: Behaviour,
        kind: SandboxKind,
        inner: Unsandboxed,
        /// The last specification this sandbox was asked to realize, so a test
        /// can assert what the payload would have been given without having to
        /// run one on a host that cannot sandbox.
        last: Mutex<Option<SandboxSpec>>,
    }
'''
new = '''    #[derive(Debug)]
    struct ObservedSpec {
        environment: BTreeMap<String, String>,
        secrets: SandboxSecretDelivery,
    }

    impl ObservedSpec {
        fn of(spec: &SandboxSpec) -> Self {
            let files = spec
                .secrets()
                .files()
                .iter()
                .map(|(name, value)| {
                    (
                        name.clone(),
                        DeliveredSecret::new(value.expose_for_delivery()),
                    )
                })
                .collect();
            let environment = spec
                .secrets()
                .environment()
                .iter()
                .map(|(name, value)| {
                    (
                        name.clone(),
                        DeliveredSecret::new(value.expose_for_delivery()),
                    )
                })
                .collect();
            let secrets = match spec.secrets().facility() {
                Some(facility) => SandboxSecretDelivery::none()
                    .into_facility(facility.clone(), files)
                    .telling(environment),
                None => SandboxSecretDelivery::none().telling(environment),
            };
            Self {
                environment: spec.environment().clone(),
                secrets,
            }
        }

        fn environment(&self) -> &BTreeMap<String, String> {
            &self.environment
        }

        fn secrets(&self) -> &SandboxSecretDelivery {
            &self.secrets
        }
    }

    #[derive(Debug)]
    struct Watched {
        timeline: Timeline,
        behaviour: Behaviour,
        kind: SandboxKind,
        inner: Unsandboxed,
        /// The last specification this sandbox was asked to realize, copied
        /// explicitly into a test-only observation shape. Secret copying here
        /// is intentional test instrumentation, never a production Clone path.
        last: Mutex<Option<ObservedSpec>>,
    }
'''
if old not in text:
    raise SystemExit("Watched struct insertion point not found")
text = text.replace(old, new, 1)
text = text.replace(
    '''        fn last(&self) -> SandboxSpec {
            self.last
                .lock()
                .expect("the capture is not poisoned")
                .clone()
                .expect("a launch was reached")
        }
''',
    '''        fn last(&self) -> std::sync::MutexGuard<'_, Option<ObservedSpec>> {
            self.last.lock().expect("the capture is not poisoned")
        }
''',
    1,
)
text = text.replace(
    '''            *self.last.lock().expect("the capture is not poisoned") = Some(spec.clone());
''',
    '''            *self.last.lock().expect("the capture is not poisoned") = Some(ObservedSpec::of(spec));
''',
    1,
)
text = text.replace(
    '''        let told = sandbox.last();
        let environment = told.environment();
''',
    '''        let told = sandbox.last();
        let environment = told.as_ref().expect("a launch was reached").environment();
''',
    1,
)
text = text.replace(
    '''        let spec = sandbox.last();

        assert_eq!(
            spec.secrets()
''',
    '''        let spec = sandbox.last();
        let spec = spec.as_ref().expect("a launch was reached");

        assert_eq!(
            spec.secrets()
''',
    1,
)
p.write_text(text)

# Runtime conformance keeps a borrowable vector of explicit observation copies,
# preserving the existing assertions without granting Clone to secret carriers.
p = Path("crates/giwri-exec/src/runtime_conformance.rs")
text = p.read_text()
old = '''#[derive(Debug)]
struct Recording {
    kind: SandboxKind,
    launches: bool,
    inner: Unsandboxed,
    specs: Mutex<Vec<SandboxSpec>>,
}
'''
new = '''#[derive(Debug)]
struct ObservedSpec {
    environment: BTreeMap<String, String>,
    secrets: giwri_sandbox::SecretDelivery,
}

impl ObservedSpec {
    fn of(spec: &SandboxSpec) -> Self {
        let files = spec
            .secrets()
            .files()
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    giwri_sandbox::DeliveredSecret::new(value.expose_for_delivery()),
                )
            })
            .collect();
        let environment = spec
            .secrets()
            .environment()
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    giwri_sandbox::DeliveredSecret::new(value.expose_for_delivery()),
                )
            })
            .collect();
        let secrets = match spec.secrets().facility() {
            Some(facility) => giwri_sandbox::SecretDelivery::none()
                .into_facility(facility.clone(), files)
                .telling(environment),
            None => giwri_sandbox::SecretDelivery::none().telling(environment),
        };
        Self {
            environment: spec.environment().clone(),
            secrets,
        }
    }

    fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }

    fn secrets(&self) -> &giwri_sandbox::SecretDelivery {
        &self.secrets
    }
}

#[derive(Debug)]
struct Recording {
    kind: SandboxKind,
    launches: bool,
    inner: Unsandboxed,
    specs: Mutex<Vec<ObservedSpec>>,
}
'''
if old not in text:
    raise SystemExit("Recording struct insertion point not found")
text = text.replace(old, new, 1)
text = text.replace(
    '''    fn specs(&self) -> Vec<SandboxSpec> {
        self.specs
            .lock()
            .expect("the capture is not poisoned")
            .clone()
    }
''',
    '''    fn specs(&self) -> std::sync::MutexGuard<'_, Vec<ObservedSpec>> {
        self.specs.lock().expect("the capture is not poisoned")
    }
''',
    1,
)
text = text.replace(
    '''            .push(spec.clone());
''',
    '''            .push(ObservedSpec::of(spec));
''',
    1,
)
p.write_text(text)

# Hermetic conformance owns the sandbox delivery at this point; consume it.
replace(
    "crates/giwri-exec/src/hermetic_least_authority_conformance.rs",
    '''    sandbox_spec(
        &view,
        &plan,
        root.join("sandbox"),
        projections,
        &environment,
        delivered.delivery().clone(),
    )
''',
    '''    let delivery = delivered.into_delivery();
    sandbox_spec(
        &view,
        &plan,
        root.join("sandbox"),
        projections,
        &environment,
        delivery,
    )
''',
)

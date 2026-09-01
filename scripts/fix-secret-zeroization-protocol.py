#!/usr/bin/env python3
from pathlib import Path

p = Path("crates/giwri-sandbox/src/protocol.rs")
text = p.read_text()
start = text.index("pub fn encode_request(")
end = text.index("/// Reads a request back", start)
replacement = r'''pub fn encode_request(
    spec: &SandboxSpec,
    stage: SetupStage,
) -> Result<Zeroizing<String>, SandboxError> {
    spec.validate()?;
    let mut text = Zeroizing::new(String::new());

    fn line(text: &mut String, value: &str) {
        text.push_str(value);
        text.push('\n');
    }

    fn escaped_into(text: &mut String, value: &str) {
        for character in value.chars() {
            match character {
                '\\' => text.push_str("\\\\"),
                ' ' => text.push_str("\\s"),
                '\n' => text.push_str("\\n"),
                '\r' => text.push_str("\\r"),
                '\t' => text.push_str("\\t"),
                other => text.push(other),
            }
        }
    }

    line(&mut text, &header_line(REQUEST_HEADER));
    line(&mut text, &format!("stage {}", stage.keyword()));
    line(
        &mut text,
        &format!("root {}", escape(&spec.sandbox_root().to_string_lossy())),
    );
    // Before the scopes, because the wire order is the order the helper applies
    // them and the realization's base userspace is what everything else is
    // layered over.
    for projection in spec.runtime() {
        line(
            &mut text,
            &format!(
                "runtime {} {}",
                escape(&projection.target().to_string_lossy()),
                escape(&projection.source().to_string_lossy()),
            ),
        );
    }
    for scope in spec.scopes() {
        line(
            &mut text,
            &format!(
                "scope {} {} {}",
                scope.writability().keyword(),
                escape(&scope.view_path().to_authored()),
                escape(&scope.host_path().to_string_lossy()),
            ),
        );
    }
    line(
        &mut text,
        &format!("network {}", spec.network().keyword()),
    );
    line(
        &mut text,
        &format!(
            "timeout-ms {}",
            u64::try_from(spec.timeout().as_millis()).unwrap_or(u64::MAX)
        ),
    );
    for (ceiling, value) in spec.ceilings() {
        line(
            &mut text,
            &format!("rlimit {} {value}", ceiling.keyword()),
        );
    }
    for (name, value) in spec.environment() {
        line(
            &mut text,
            &format!("env {} {}", escape(name), escape(value)),
        );
    }
    if let Some(facility) = spec.secrets().facility() {
        line(
            &mut text,
            &format!("secret-facility {}", escape(&facility.to_authored())),
        );
    }
    // These two lines are deliberately assembled directly into the final
    // zeroizing request. `escape()` returns an ordinary String, and using it in
    // `format!` here would leave an unzeroized escaped copy behind before the
    // final request was even written to the helper pipe.
    for (name, value) in spec.secrets().files() {
        text.push_str("secret-file ");
        escaped_into(&mut text, name);
        text.push(' ');
        escaped_into(&mut text, value.expose_for_delivery());
        text.push('\n');
    }
    for (name, value) in spec.secrets().environment() {
        text.push_str("secret-env ");
        escaped_into(&mut text, name);
        text.push(' ');
        escaped_into(&mut text, value.expose_for_delivery());
        text.push('\n');
    }
    line(
        &mut text,
        &format!("workdir {}", escape(&spec.working_directory().to_authored())),
    );
    line(&mut text, &encode_routing("stdout", spec.stdout()));
    line(&mut text, &encode_routing("stderr", spec.stderr()));
    for argument in spec.argv() {
        line(&mut text, &format!("arg {}", escape(argument)));
    }
    Ok(text)
}

'''
text = text[:start] + replacement + text[end:]

# Make the UI corpus prove the two independent properties instead of allowing
# one String-backed diagnostic to hide a broken Clone check.
ui = Path("lints/giwri_lints/ui/secret_plaintext_carrier.rs")
ui.write_text(r'''#![allow(dead_code)]

mod clone_case {
    #[derive(Clone)]
    struct SecretValue(Vec<u8>);
}

mod string_case {
    struct DeliveredSecret(String);
}

mod sanctioned_case {
    #[cfg_attr(dylint_lib = "giwri_lints", allow(secret_plaintext_carrier))]
    #[derive(Clone)]
    struct SecretValue(String);
}

fn main() {}
''')

p.write_text(text)

#[derive(Clone)]
struct ClonedSecretValue(Vec<u8>);

struct StringSecretValue(String);

// The lint resolves the field's type, so neither a fully-qualified path nor a
// type alias spells its way past the check.
struct QualifiedSecretValue(std::string::String);

type Plain = String;

struct AliasedSecretValue(Plain);

struct OsStringSecretValue(std::ffi::OsString);

// A real violation under the sanctioned exception: it is the diagnostic the
// attribute is suppressing that makes the suppression tested.
#[allow(secret_value_hygiene)]
#[derive(Clone)]
struct ReviewedSecretValue(String);

fn main() {
    let _ = ClonedSecretValue(Vec::new());
    let _ = StringSecretValue(String::new());
    let _ = QualifiedSecretValue(String::new());
    let _ = AliasedSecretValue(String::new());
    let _ = OsStringSecretValue(std::ffi::OsString::new());
    let _ = ReviewedSecretValue(String::new());
}

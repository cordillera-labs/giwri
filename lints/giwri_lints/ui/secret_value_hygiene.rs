#[derive(Clone)]
struct ClonedSecretValue(Vec<u8>);

struct StringSecretValue(String);

#[allow(secret_value_hygiene)]
struct ReviewedSecretValue(Vec<u8>);

fn main() {
    let _ = ClonedSecretValue(Vec::new());
    let _ = StringSecretValue(String::new());
    let _ = ReviewedSecretValue(Vec::new());
}

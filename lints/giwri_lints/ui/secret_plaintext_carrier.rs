#![allow(dead_code)]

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

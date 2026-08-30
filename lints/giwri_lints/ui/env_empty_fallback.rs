fn main() {
    // Absent configuration silently becomes present-and-empty: flagged.
    let _a = std::env::var("GIWRI_FIXTURE").unwrap_or_default();

    // The same defect spelled with an explicit empty String: flagged.
    let _b = std::env::var("GIWRI_FIXTURE").unwrap_or(String::new());

    // And spelled through an empty literal conversion: flagged.
    let _c = std::env::var("GIWRI_FIXTURE").unwrap_or("".to_string());

    // `var_os` has the same failure mode: flagged.
    let _d = std::env::var_os("GIWRI_FIXTURE").unwrap_or_default();

    // A real fallback value states a policy and is not flagged.
    let _e = std::env::var("GIWRI_FIXTURE").unwrap_or("default".to_string());

    // Explicitly handling absence is not flagged.
    let _f = std::env::var("GIWRI_FIXTURE").ok();

    // unwrap_or_default on something that is not an environment read is not
    // this lint's business.
    let _g = "5".parse::<i32>().unwrap_or_default();
}

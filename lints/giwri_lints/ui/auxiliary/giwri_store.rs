//! Stand-in for the real `giwri-store` crate: the lint recognizes these types
//! by crate name and item name, which this auxiliary reproduces exactly.
#[derive(Debug)]
pub struct StoreError;

#[derive(Debug)]
pub struct VerificationReport;

pub fn preserve() -> Result<(), StoreError> {
    Err(StoreError)
}

pub fn verify() -> VerificationReport {
    VerificationReport
}

pub fn contains() -> Result<bool, StoreError> {
    Ok(true)
}

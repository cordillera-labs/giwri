//! Reusable cache mounts: named, persistent directories beneath
//! `.giwri/cache/<name>`, outside the CAS, that a Summon sees as a private
//! copy-on-write view and that are republished as a new generation when the
//! Summon exits normally.

#[cfg(test)]
mod tests;

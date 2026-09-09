//! Touching the operating system correctly.
//!
//! A threshold is the warded crossing between one domain and another, and that
//! is this crate's whole subject: the small number of rules that have to hold
//! at the moment GIWRI reaches through to the kernel, kept in one place so that
//! reaching correctly is the only way to reach at all.
//!
//! # Mechanism, not policy
//!
//! What a tree means belongs to the store. When a ceiling fires, what a breach
//! is worth, and which backend ends a Waking by which means, belong to the
//! engine and the sandbox. What belongs here is how to touch the operating
//! system without losing: how a child is started so a busy image is waited out
//! rather than reported as a fault, how a group is ended so a descendant that
//! forked away is reached too, and how the question "has it ended?" is asked
//! without destroying the identifier the next step needs. A caller keeps every
//! decision about *when* and *whether*; this crate owns only *how*.
//!
//! The distinction is what keeps the crate from becoming the dumping ground its
//! position invites. A mechanism belongs here when getting it wrong is a defect
//! of the same kind wherever it happens — and GIWRI has five of those on record,
//! each found separately, related to one another by nothing except being at this
//! boundary.
//!
//! # Where it sits
//!
//! Beside `giwri-domain`, not beneath it. The two are different subjects rather
//! than different layers: `giwri-domain` carries GIWRI's vocabulary and no I/O
//! at all, deliberately, so that a foreign-target check needs no cross
//! toolchain; this crate carries `nix` and `std::process` and could not live
//! there without ending that property. Neither depends on the other, and a
//! reader expecting a stack will otherwise assume an edge that is not there.

#[cfg(target_os = "linux")]
pub mod process;

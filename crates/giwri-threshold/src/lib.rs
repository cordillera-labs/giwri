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
//! # Two subjects, one kind of defect
//!
//! A filesystem name and a process identifier are the same sort of thing: a
//! handle on something the kernel owns, which stops naming what it named the
//! moment somebody else acts. A path re-resolved between the question and the
//! action can be redirected by a symbolic link swapped in underneath it; an
//! identifier reaped between the check and the signal can be reused by an
//! unrelated process. Both are answered the same way — hold a descriptor and
//! act through the one you hold — and getting either wrong is a defect of the
//! same kind wherever it happens, which is the test for belonging here.
//!
//! So [`anchored_walk`] carries the descriptor-anchored filesystem walk, and
//! [`process`] carries the child, the group and the question of whether one has
//! ended. Neither knows what a tree means or what a Waking is; both know how to
//! reach through without losing hold of what they reached for.
//! [`process_relative`] is where the two meet: a descriptor's name is good only
//! inside the process holding it, and every start in [`process`] refuses to
//! hand one to another program.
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
pub mod anchored_walk;
#[cfg(target_os = "linux")]
pub mod process;
pub mod process_relative;

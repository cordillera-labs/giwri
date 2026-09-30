use super::{Collision, PlannedEntry, PlannedNode, PublishFailure, Refusal, Refused};
use crate::reserved_name_policy::ReservedNamePolicy;
use giwri_threshold::anchored_walk::{Directory, NodeState};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Component, Path, PathBuf};

/// Refuses a destination whose spelling disqualifies it, before anything
/// external is observed.
///
/// Two questions are asked of the same one pass over the segments, because
/// both are questions about the text the caller wrote rather than about what
/// is on the filesystem — and an attempt refused here is a destination in
/// exactly the state its owner left it.
///
/// **A `.` or `..` segment.** The anchored walk resolves one component at a
/// time against a held descriptor, and `..` asked of a descriptor means that
/// directory's *parent* — a step that leaves the inspected chain and defeats
/// the walk's no-re-resolution guarantee. A lexical `.` segment likewise makes
/// the spelled path and the descended chain different statements about the
/// same destination.
///
/// **An engine-reserved segment.** `docs/boundary-summon-semantics.md` §5
/// makes `.giwri`, `.git`, and the engine state beneath them invalid Publish
/// destinations outright, and §5.1 fixes the depth the refusal applies at: a
/// standalone destination is the operator-anchored reading — its anchor is the
/// filesystem root or the working directory, never one project's root — so a
/// reserved name at *any* depth is somebody's engine-private or repository
/// state rather than content, and creating beneath it would mutate state no
/// Publish was granted. Whether the reserved directory is already there is
/// beside the point, which is why this is answered from the spelling: an
/// absent `.giwri` would otherwise be synthesized on the way to a leaf.
///
/// The names are [`giwri_domain::ENGINE_RESERVED_CAPTURE_SEGMENTS`] — the
/// one authored vocabulary the Capture walk also consumes, via
/// [`ReservedNamePolicy::EveryDepth`] — matched as whole segments, so an
/// ordinary `.gitignore` stays ordinary. The component-level decision is
/// asked of that shared policy rather than restated here, so Capture and
/// Publish cannot silently diverge on which names are reserved; only the
/// `.`/`..` lexical check and the refusal construction below are
/// Publish-specific, because they answer a question `ReservedNamePolicy`
/// never has to: whether the *spelling itself* — not its meaning to the
/// anchored walk — is one this operation refuses.
fn refuse_unpublishable_spelling(destination: &Path) -> Result<(), PublishFailure> {
    let refuse = |message: &str| {
        Err(PublishFailure::Destination(Refusal {
            path: destination.to_path_buf(),
            message: message.to_owned(),
        }))
    };
    for segment in destination
        .as_os_str()
        .as_bytes()
        .split(|byte| *byte == b'/')
    {
        if segment == b"." || segment == b".." {
            return refuse("destination spells a `.` or `..` segment");
        }
        // A standalone Publish destination is the operator-anchored reading
        // `ReservedNamePolicy::EveryDepth` documents: its anchor is never one
        // project's root, so a reserved name at any depth is engine-private
        // or repository state, not content.
        if ReservedNamePolicy::EveryDepth.refuses_nested_bytes(segment) {
            return refuse("destination spells an engine-reserved segment");
        }
    }
    Ok(())
}

/// The destination root and every ancestor of it, outermost first.
///
/// §13.1 permits creating destination paths that do not exist, and a
/// destination whose parent is missing is exactly such a path. An empty
/// component — the tail of a relative path's ancestors — names nothing and is
/// dropped.
fn required_directories(destination: &Path) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = destination
        .ancestors()
        .filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .collect();
    directories.reverse();
    directories
}

/// One node the attempt must reach or create, named relative to its parent.
///
/// A step never carries a path the walk resolves. It carries the one component
/// the kernel is asked for, the step whose held descriptor that component is
/// asked of, and — separately, for the record alone — the path the caller
/// spelled. Evidence therefore stays byte-identical to the destination the
/// caller wrote while resolution stops being a path lookup at all.
#[derive(Debug)]
pub(super) struct Step {
    /// The path this attempt records for the node, exactly as spelled.
    pub(super) recorded: PathBuf,
    /// The single component naming the node inside its parent.
    pub(super) name: OsString,
    /// The step holding this node's parent, or `None` for a child of the anchor.
    pub(super) parent: Option<usize>,
    /// What the source requires here, and the value it is made of.
    pub(super) node: PlannedNode,
}

/// What the pre-flight found at one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Presence {
    /// A directory the attempt may descend and add entries beside.
    Directory,
    /// Nothing is there, so nothing beneath it is either.
    Absent,
    /// Either this node collided, or something above it did. Nothing beneath is
    /// inspected: on a filesystem its own answer would not be an answer at all,
    /// since resolving through a non-directory is a refusal rather than an
    /// absence. The obstruction is reported once, where it actually is.
    Obstructed,
}

/// The descriptors the pre-flight opened, indexed by step, and what it found.
///
/// This is the whole of the race-closing: the creation walk writes through
/// these held descriptors rather than re-resolving the paths the pre-flight
/// inspected, so a component replaced between the two still refers to the
/// directory that was inspected.
pub(super) struct Descent {
    pub(super) open: Vec<Option<Directory>>,
    pub(super) presence: Vec<Presence>,
    /// What each step was observed to be, or `None` where an obstruction above
    /// it meant it was never inspected.
    pub(super) found: Vec<Option<NodeState>>,
}

/// The destination chain, resolved from its anchor, as every mode reaches it.
///
/// The three publication entry points differ in what they do at a destination,
/// not in how they *reach* one: the same refusal of `.`/`..` spelling, the same
/// ancestor chain, the same anchor, and the same parents-before-children step
/// list. Stating that once is what keeps a change to path handling reaching
/// every mode rather than two of three.
pub(super) struct Approach {
    /// Where descent starts: `/` for an absolute destination, the process
    /// working directory for a relative one.
    pub(super) anchor: Directory,
    /// The ancestor chain and the plan, parents before children.
    pub(super) steps: Vec<Step>,
    /// How many leading steps are the ancestor chain rather than the plan.
    pub(super) chain: usize,
}

/// The destination `destination` names, and the steps `plan` needs beneath it.
///
/// # Errors
///
/// Returns [`PublishFailure::Destination`] for a `.`/`..` spelling, or when the
/// anchor itself cannot be opened.
pub(super) fn approach(
    destination: &Path,
    plan: &[PlannedEntry],
) -> Result<Approach, PublishFailure> {
    refuse_unpublishable_spelling(destination)?;
    let ancestors = required_directories(destination);
    let (anchor, anchored) = anchor_for(destination)
        .refused_at(destination)
        .map_err(PublishFailure::Destination)?;
    let chain = &ancestors[anchored.min(ancestors.len())..];
    Ok(Approach {
        anchor,
        steps: plan_steps(destination, chain, plan),
        chain: chain.len(),
    })
}

/// The anchor a destination is resolved from, and how many of its ancestors the
/// anchor already accounts for.
///
/// An absolute destination is resolved from `/` and a relative one from the
/// process working directory — exactly the two anchors the operating system
/// itself uses, so a standalone `giwri publish --to` means what it has always
/// meant. The anchor is not descended into: it is where descent starts.
fn anchor_for(destination: &Path) -> io::Result<(Directory, usize)> {
    if destination.is_absolute() {
        // `/` is the first of `required_directories`' ancestors and is the
        // anchor rather than a step, so it is skipped.
        Ok((Directory::filesystem_root()?, 1))
    } else {
        Ok((Directory::current()?, 0))
    }
}

/// The single component `path` ends in, or `None` when `path` is a root that
/// names no component at all.
fn final_component(path: &Path) -> Option<OsString> {
    match path.components().next_back()? {
        Component::RootDir | Component::Prefix(_) => None,
        named => Some(named.as_os_str().to_os_string()),
    }
}

/// The ancestor chain and the plan, as one parents-before-children step list.
///
/// Ancestors form a chain from the anchor down to the destination; every
/// planned entry hangs off the destination or off a planned directory above it,
/// which the tree's own canonical order guarantees has already been listed.
fn plan_steps(destination: &Path, ancestors: &[PathBuf], plan: &[PlannedEntry]) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut deepest = None;
    for ancestor in ancestors {
        let Some(name) = final_component(ancestor) else {
            continue;
        };
        steps.push(Step {
            recorded: ancestor.clone(),
            name,
            parent: deepest,
            node: PlannedNode::Directory,
        });
        deepest = Some(steps.len() - 1);
    }

    let mut directories: BTreeMap<PathBuf, Option<usize>> = BTreeMap::new();
    directories.insert(PathBuf::new(), deepest);
    for entry in plan {
        // Both lookups are total for a plan `plan_tree` built: a tree entry
        // name is never empty, and a planned entry's parent directory is always
        // listed before it in the tree's own canonical order.
        let within = entry
            .path
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf);
        let parent = directories.get(&within).copied().flatten();
        steps.push(Step {
            recorded: destination.join(&entry.path),
            name: final_component(&entry.path).unwrap_or_default(),
            parent,
            node: entry.node.clone(),
        });
        if entry.node.needed() == NodeState::Directory {
            directories.insert(entry.path.clone(), Some(steps.len() - 1));
        }
    }
    steps
}

/// The descriptor for step `index`, opened now if the walk has not needed it
/// before.
///
/// The blame for a refusal is the *child* the descriptor was wanted for, which
/// is where a path-based walk would have met the same refusal: a directory that
/// cannot be searched is discovered by asking about something inside it.
///
/// A step is only ever opened after it was observed to be a directory, and
/// observing it required its own parent to be open, so the parent descriptor
/// this reaches for is always already held.
pub(super) fn descriptor<'a>(
    anchor: &'a Directory,
    steps: &[Step],
    open: &'a mut [Option<Directory>],
    index: Option<usize>,
    blame: &Path,
) -> Result<&'a Directory, Refusal> {
    let Some(index) = index else {
        return Ok(anchor);
    };
    if open[index].is_none() {
        let parent = match steps[index].parent {
            None => anchor,
            Some(above) => open[above]
                .as_ref()
                .expect("a node observed as a directory had its parent open"),
        };
        open[index] = Some(parent.descend(&steps[index].name).refused_at(blame)?);
    }
    Ok(open[index]
        .as_ref()
        .expect("the descriptor was just opened"))
}

/// Every destination path the attempt would have had to overwrite, and the
/// descriptors it opened on the way.
///
/// An existing directory where a directory is planned is not a collision: the
/// attempt coexists with it. Everything else is.
pub(super) fn preflight(
    anchor: &Directory,
    steps: &[Step],
) -> Result<(Descent, Vec<Collision>), PublishFailure> {
    let mut open: Vec<Option<Directory>> = steps.iter().map(|_| None).collect();
    let mut presence = vec![Presence::Obstructed; steps.len()];
    let mut found = vec![None; steps.len()];
    let mut collisions = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        if step
            .parent
            .is_some_and(|above| presence[above] != Presence::Directory)
        {
            continue;
        }
        let parent = descriptor(anchor, steps, &mut open, step.parent, &step.recorded)
            .map_err(PublishFailure::Destination)?;
        let observed = parent
            .observe(&step.name)
            .refused_at(&step.recorded)
            .map_err(PublishFailure::Destination)?;
        found[index] = Some(observed);
        match observed {
            NodeState::Absent => presence[index] = Presence::Absent,
            NodeState::Directory if step.node.needed() == NodeState::Directory => {
                presence[index] = Presence::Directory;
            }
            occupied => collisions.push(Collision {
                path: step.recorded.clone(),
                found: occupied,
                needed: step.node.needed(),
            }),
        }
    }
    Ok((
        Descent {
            open,
            presence,
            found,
        },
        collisions,
    ))
}

/// What stood at the destination itself, as the pre-flight saw it.
///
/// The destination is the deepest ancestor step, unless the chain is empty —
/// which happens exactly when the destination *is* the anchor, as publishing to
/// `/` does. A destination the walk never reached, because something above it
/// obstructed the descent, holds nothing: a name that does not resolve names
/// nothing that could be overwritten.
pub(super) fn destination_state(
    anchor: &Directory,
    descent: &Descent,
    chain: usize,
) -> io::Result<NodeState> {
    match chain.checked_sub(1) {
        None => anchor.observe_self(),
        Some(deepest) => Ok(descent.found[deepest].unwrap_or(NodeState::Absent)),
    }
}

#[cfg(test)]
mod tests;

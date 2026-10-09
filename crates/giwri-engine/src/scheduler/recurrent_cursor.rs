//! The single cursor lifecycle transition after local dispatch or worker completion.
//!
//! Whether a decision settles immediately or asynchronously, the same
//! readiness and retirement rules advance a recurrent visit.
use super::{CursorKey, RecurrentCursor};
use std::collections::{BTreeMap, VecDeque};

pub(super) fn advance_recurrent_cursor<'graph>(
    cursors: &mut BTreeMap<CursorKey, RecurrentCursor<'graph>>,
    ready: &mut VecDeque<CursorKey>,
    key: CursorKey,
    batch_count: usize,
    completed_worker: bool,
) {
    let cursor = cursors
        .get_mut(&key)
        .expect("the current cursor remains live");
    if completed_worker {
        cursor.outstanding -= 1;
    }
    if cursor.jobs.is_empty() && cursor.outstanding == 0 {
        cursor.next_batch += 1;
    }
    let ready_again = !cursor.jobs.is_empty()
        || (cursor.outstanding == 0 && cursor.next_batch < batch_count);
    let finished = cursor.jobs.is_empty()
        && cursor.outstanding == 0
        && cursor.next_batch >= batch_count;
    if finished {
        cursors.remove(&key);
    } else if ready_again && !cursor.queued {
        cursor.queued = true;
        ready.push_back(key);
    }
}

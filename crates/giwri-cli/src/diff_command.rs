//! `giwri diff`: a bounded report over two retained tree identities.

mod text_diff;

use crate::cli_error::GiwriError;
use crate::content_substrate::storage_error;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::{ContentDigest, ContentRef, DigestDomain, DigestError, TreeEntryKind};
use giwri_engine::ProjectAnchor;
use giwri_store::{
    ComparedEntry, ContentStore, LocalObjectStore, StoreError, StoreErrorKind, TreeChange,
};
use serde::Serialize;
use std::fmt::Write as _;
use text_diff::FileDiff;

#[derive(Serialize)]
struct Limits {
    paths: usize,
    path_bytes: usize,
    text_bytes_per_side: usize,
    text_lines_per_side: usize,
    target_bytes_per_side: usize,
}

const LIMITS: Limits = Limits {
    paths: 100,
    path_bytes: 4096,
    text_bytes_per_side: text_diff::MAX_TEXT_BYTES,
    text_lines_per_side: text_diff::MAX_TEXT_LINES,
    target_bytes_per_side: 1024,
};

#[derive(Serialize)]
struct DiffPayload {
    version: u8,
    before: String,
    after: String,
    limits: Limits,
    changes: Vec<Change>,
    omitted_paths: usize,
    omitted_details: usize,
    truncated: bool,
}

#[derive(Serialize)]
struct Change {
    path: String,
    status: &'static str,
    before: Option<Entry>,
    after: Option<Entry>,
    content: Option<FileDiff>,
}

#[derive(Serialize)]
struct Entry {
    kind: &'static str,
    digest: String,
    target: Option<Target>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Target {
    Utf8 { value: String },
    Bytes { value: Vec<u8> },
    Omitted { bytes: usize },
}

impl Entry {
    fn from_compared(entry: ComparedEntry) -> Self {
        Self {
            kind: entry.kind.as_str(),
            digest: entry.digest.to_string(),
            target: (entry.kind == TreeEntryKind::Symlink).then(|| target(entry.bytes)),
        }
    }

    fn target_omitted(&self) -> bool {
        matches!(self.target, Some(Target::Omitted { .. }))
    }
}

fn target(bytes: Vec<u8>) -> Target {
    if bytes.len() > LIMITS.target_bytes_per_side {
        return Target::Omitted { bytes: bytes.len() };
    }
    match String::from_utf8(bytes) {
        Ok(value) => Target::Utf8 { value },
        Err(error) => Target::Bytes {
            value: error.into_bytes(),
        },
    }
}

fn regular_file(entry: &ComparedEntry) -> bool {
    matches!(
        entry.kind,
        TreeEntryKind::File | TreeEntryKind::ExecutableFile
    )
}

impl DiffPayload {
    fn record(&mut self, change: TreeChange) {
        if self.changes.len() >= LIMITS.paths || change.path.len() > LIMITS.path_bytes {
            self.omitted_paths += 1;
            self.truncated = true;
            return;
        }
        let before_file = change.before.as_ref().filter(|entry| regular_file(entry));
        let after_file = change.after.as_ref().filter(|entry| regular_file(entry));
        let content = (before_file.map(|entry| entry.digest)
            != after_file.map(|entry| entry.digest))
        .then(|| {
            text_diff::compare(
                before_file.map_or(&[], |entry| entry.bytes.as_slice()),
                after_file.map_or(&[], |entry| entry.bytes.as_slice()),
            )
        });
        let status = if change.before.is_none() {
            "added"
        } else if change.after.is_none() {
            "deleted"
        } else {
            "modified"
        };
        let before = change.before.map(Entry::from_compared);
        let after = change.after.map(Entry::from_compared);
        let omitted_details = usize::from(matches!(content, Some(FileDiff::Omitted { .. })))
            + usize::from(before.as_ref().is_some_and(Entry::target_omitted))
            + usize::from(after.as_ref().is_some_and(Entry::target_omitted));
        self.omitted_details += omitted_details;
        self.truncated |= omitted_details > 0;
        self.changes.push(Change {
            path: change.path,
            status,
            before,
            after,
            content,
        });
    }
}

fn tree_ref(operand: &'static str, value: &str) -> Result<ContentDigest, GiwriError> {
    // A bare reference is scoped to Tree by the operand. A canonical
    // reference retains its explicit domain for compare_trees to check.
    let reference: ContentRef = value.parse().map_err(|error: DigestError| {
        GiwriError::from(ExecError::new(
            operand,
            ExecErrorKind::MalformedContentRef {
                operand,
                message: error.to_string(),
            },
        ))
    })?;
    Ok(reference.canonical().unwrap_or_else(|| {
        ContentDigest::from_blake3_bytes(DigestDomain::Tree, *reference.bytes())
    }))
}

/// Compares two trees already preserved in the initialized project.
///
/// This opens only the existing object store. It does not create or update
/// history, the content index, or any object, and it never reads the mutable
/// project files being compared.
pub(crate) fn run_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    before: &str,
    after: &str,
) -> Result<String, GiwriError> {
    let before = tree_ref("<before>", before)?;
    let after = tree_ref("<after>", after)?;
    let objects = LocalObjectStore::open_existing(&anchored.descriptor_path())
        .map_err(|error| storage_error(anchored.path(), &error))?
        .ok_or_else(|| StoreError::new(before.to_string(), StoreErrorKind::MissingContent))
        .map_err(|error| storage_error(anchored.path(), &error))?;
    let mut payload = DiffPayload {
        version: 1,
        before: before.to_string(),
        after: after.to_string(),
        limits: LIMITS,
        changes: Vec::new(),
        omitted_paths: 0,
        omitted_details: 0,
        truncated: false,
    };
    ContentStore::new(objects)
        .compare_trees(before, after, |change| payload.record(change))
        .map_err(|error| storage_error(anchored.path(), &error))?;
    Ok(crate::execute::render_success(
        json,
        Vec::new(),
        payload,
        render,
    ))
}

fn render(payload: &DiffPayload) -> String {
    if payload.changes.is_empty() && !payload.truncated {
        return "No changes.".to_owned();
    }
    let mut report = String::new();
    for change in &payload.changes {
        let _ = writeln!(report, "{} {:?}", change.status, change.path);
        for (label, entry) in [("before", &change.before), ("after", &change.after)] {
            if let Some(entry) = entry {
                render_entry(&mut report, label, entry);
            }
        }
        if let Some(content) = &change.content {
            render_content(&mut report, content);
        }
    }
    if payload.truncated {
        let _ = writeln!(
            report,
            "Diff truncated ({} paths and {} details omitted). Limits: {} paths, {} bytes per path, {} bytes and {} lines of text per side, {} target bytes per side.",
            payload.omitted_paths,
            payload.omitted_details,
            payload.limits.paths,
            payload.limits.path_bytes,
            payload.limits.text_bytes_per_side,
            payload.limits.text_lines_per_side,
            payload.limits.target_bytes_per_side,
        );
    }
    if report.ends_with('\n') {
        report.pop();
    }
    report
}

fn render_entry(report: &mut String, label: &str, entry: &Entry) {
    let _ = write!(report, "  {label} {} {}", entry.kind, entry.digest);
    match &entry.target {
        Some(Target::Utf8 { value }) => {
            let _ = write!(report, " -> {value:?}");
        }
        Some(Target::Bytes { value }) => {
            let _ = write!(report, " -> bytes {value:02x?}");
        }
        Some(Target::Omitted { bytes }) => {
            let _ = write!(report, " -> target omitted ({bytes} bytes)");
        }
        None => {}
    }
    report.push('\n');
}

fn render_content(report: &mut String, content: &FileDiff) {
    match content {
        FileDiff::Text { lines } => {
            for line in lines {
                report.push(line.operation.prefix());
                report.extend(line.text.chars().flat_map(char::escape_debug));
                report.push('\n');
                if !line.newline {
                    report.push_str("\\ No newline at end of file\n");
                }
            }
        }
        FileDiff::Binary => report.push_str("  binary content changed\n"),
        FileDiff::Omitted { reason } => {
            let _ = writeln!(report, "  content omitted ({reason})");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_empty_diff_has_a_clean_terminal_line() {
        let payload = DiffPayload {
            version: 1,
            before: "tree:b3:before".to_owned(),
            after: "tree:b3:after".to_owned(),
            limits: LIMITS,
            changes: Vec::new(),
            omitted_paths: 1,
            omitted_details: 0,
            truncated: true,
        };

        let report = render(&payload);
        assert!(report.starts_with("Diff truncated (1 paths"));
        assert!(!report.ends_with('\n'));
    }
}

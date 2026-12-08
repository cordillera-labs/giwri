//! A bounded line comparison for stored file payloads.

use serde::Serialize;

pub(super) const MAX_TEXT_BYTES: usize = 4096;
pub(super) const MAX_TEXT_LINES: usize = 128;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum FileDiff {
    Text { lines: Vec<Line> },
    Binary,
    Omitted { reason: &'static str },
}

#[derive(Serialize)]
pub(super) struct Line {
    pub(super) operation: Operation,
    pub(super) text: String,
    pub(super) newline: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Operation {
    Context,
    Delete,
    Insert,
}

impl Operation {
    pub(super) fn prefix(&self) -> char {
        match self {
            Self::Context => ' ',
            Self::Delete => '-',
            Self::Insert => '+',
        }
    }
}

fn text(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes).ok().filter(|value| {
        value
            .chars()
            .all(|character| !character.is_control() || matches!(character, '\n' | '\r' | '\t'))
    })
}

pub(super) fn compare(before: &[u8], after: &[u8]) -> FileDiff {
    let (Some(before), Some(after)) = (text(before), text(after)) else {
        return FileDiff::Binary;
    };
    if before.len().max(after.len()) > MAX_TEXT_BYTES {
        return FileDiff::Omitted {
            reason: "text exceeds byte limit",
        };
    }
    let before: Vec<_> = before.split_inclusive('\n').collect();
    let after: Vec<_> = after.split_inclusive('\n').collect();
    if before.len().max(after.len()) > MAX_TEXT_LINES {
        return FileDiff::Omitted {
            reason: "text exceeds line limit",
        };
    }
    FileDiff::Text {
        lines: edited_lines(&before, &after),
    }
}

fn edited_lines(before: &[&str], after: &[&str]) -> Vec<Line> {
    // Length of the longest common subsequence from each pair of positions.
    // Ties in the edit walk favor deletion for deterministic output.
    let mut common = vec![vec![0; after.len() + 1]; before.len() + 1];
    for (old, left) in before.iter().enumerate().rev() {
        for (new, right) in after.iter().enumerate().rev() {
            common[old][new] = if left == right {
                1 + common[old + 1][new + 1]
            } else {
                common[old + 1][new].max(common[old][new + 1])
            };
        }
    }

    let (mut old, mut new) = (0, 0);
    let mut lines = Vec::new();
    while old < before.len() || new < after.len() {
        let (operation, line) = if old < before.len() && before.get(old) == after.get(new) {
            old += 1;
            new += 1;
            (Operation::Context, before[old - 1])
        } else if old < before.len()
            && (new == after.len() || common[old + 1][new] >= common[old][new + 1])
        {
            old += 1;
            (Operation::Delete, before[old - 1])
        } else {
            new += 1;
            (Operation::Insert, after[new - 1])
        };
        let (text, newline) = line
            .strip_suffix('\n')
            .map_or((line, false), |body| (body, true));
        lines.push(Line {
            operation,
            text: text.to_owned(),
            newline,
        });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn produces_stable_edit_lines_and_tracks_missing_final_newline() {
        let FileDiff::Text { lines } = compare(b"same\nold", b"same\nnew\n") else {
            panic!("text input is represented as text edits");
        };
        assert_eq!(lines.len(), 3);
        assert!(matches!(lines[0].operation, Operation::Context));
        assert_eq!(lines[0].text, "same");
        assert!(lines[0].newline);
        assert!(matches!(lines[1].operation, Operation::Delete));
        assert_eq!(lines[1].text, "old");
        assert!(!lines[1].newline);
        assert!(matches!(lines[2].operation, Operation::Insert));
        assert_eq!(lines[2].text, "new");
        assert!(lines[2].newline);
    }

    #[test]
    fn identifies_binary_control_and_oversized_text() {
        assert!(matches!(compare(b"\xff", b"text"), FileDiff::Binary));
        assert!(matches!(compare(b"\x1b", b"text"), FileDiff::Binary));
        assert!(matches!(
            compare(&vec![b'x'; MAX_TEXT_BYTES + 1], b"text"),
            FileDiff::Omitted {
                reason: "text exceeds byte limit"
            }
        ));
        let too_many_lines = b"\n".repeat(MAX_TEXT_LINES + 1);
        assert!(matches!(
            compare(&too_many_lines, b"text"),
            FileDiff::Omitted {
                reason: "text exceeds line limit"
            }
        ));
    }
}

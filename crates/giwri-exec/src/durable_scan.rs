//! The one walk that reads every durable byte a specimen wrote.
//!
//! Several conformance specimens make the same negative claim in different
//! words — a credential, a cache URL, or a secret value reached no durable
//! file — and every one of them needs the identical thing underneath: walk the
//! tree the engine actually wrote, read each file whole, hand the bytes to the
//! claim, and refuse to report silence as cleanliness. Four near-copies of that
//! walk had drifted apart, and the copies that drifted were the ones missing
//! the guard, so they could have passed over an empty tree and proved nothing.
//!
//! This is that walk, once. A claim states what it is looking for; how the
//! bytes are found is not the claim's business.

use std::path::Path;

/// Hands the bytes of every file beneath `root` to `scan`, named by its path.
///
/// The walk is total: every directory is descended, every file is read whole,
/// and an unreadable entry stops the specimen rather than being passed over —
/// a scan that silently skipped a file would report "clean" without having
/// looked at it.
///
/// # Panics
///
/// When `root` cannot be walked, when a file beneath it cannot be read, or
/// when the walk read no file at all: a negative claim backed by nothing read
/// is silence rather than a clean bill, and it says so instead of passing.
pub(crate) fn scan_durable_tree(root: &Path, scan: &impl Fn(&str, &[u8])) {
    let mut unread = vec![root.to_path_buf()];
    let mut read = 0_usize;
    while let Some(directory) = unread.pop() {
        for entry in std::fs::read_dir(&directory).expect("a readable directory") {
            let path = entry.expect("a readable entry").path();
            if path.is_dir() {
                unread.push(path);
            } else {
                let held = std::fs::read(&path).expect("a readable file");
                scan(&format!("the durable file {}", path.display()), &held);
                read += 1;
            }
        }
    }
    assert!(
        read > 0,
        "the scan read nothing, so its silence proves nothing"
    );
}

#[cfg(test)]
mod tests {
    use super::scan_durable_tree;
    use std::sync::Mutex;

    /// What every file beneath a root was named and what it held, in the order
    /// the walk happened to read them.
    type Read = Mutex<Vec<(String, Vec<u8>)>>;

    /// One scan, shared by the test that expects it to be given something and
    /// the test that expects it never to be reached at all.
    fn recording(read: &Read) -> impl Fn(&str, &[u8]) {
        move |named: &str, held: &[u8]| {
            read.lock()
                .expect("the record")
                .push((named.to_owned(), held.to_vec()));
        }
    }

    /// Every file is reached, however deep, and each is handed its own bytes.
    #[test]
    fn every_file_beneath_the_root_is_read_whole() {
        let root = tempfile::tempdir().expect("a temporary tree");
        std::fs::write(root.path().join("shallow"), b"one").expect("a writable tree");
        let deep = root.path().join("a").join("b");
        std::fs::create_dir_all(&deep).expect("a writable tree");
        std::fs::write(deep.join("deep"), b"two").expect("a writable tree");

        let read = Read::new(Vec::new());
        scan_durable_tree(root.path(), &recording(&read));

        let mut seen = read.into_inner().expect("the record");
        seen.sort();
        assert_eq!(seen.len(), 2, "both files were read: {seen:?}");
        assert!(
            seen.iter()
                .any(|(named, held)| named.ends_with("/deep") && held == b"two"),
            "the nested file was read whole: {seen:?}"
        );
    }

    /// The guard the drifted copies had lost: an empty tree is silence, and
    /// silence is not a clean bill.
    #[test]
    #[should_panic(expected = "proves nothing")]
    fn a_tree_that_held_nothing_refuses_to_report_clean() {
        let root = tempfile::tempdir().expect("a temporary tree");
        let read = Read::new(Vec::new());
        scan_durable_tree(root.path(), &recording(&read));
    }
}

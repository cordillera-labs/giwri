//! The graceful first step used before a supervised process-group kill.
use giwri_threshold::process::{GroupLeader, start_leading_group};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::Duration;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// Keeps the process group under test owned and guarantees cleanup on panic.
struct LeaderGuard(Option<GroupLeader>);

impl LeaderGuard {
    fn new(leader: GroupLeader) -> Self {
        Self(Some(leader))
    }

    fn leader(&self) -> &GroupLeader {
        self.0.as_ref().expect("leader is still owned")
    }

    fn reap(mut self) {
        let leader = self.0.take().expect("leader is still owned");
        leader.reap().expect("the leader is collected");
    }
}

impl Drop for LeaderGuard {
    fn drop(&mut self) {
        if let Some(leader) = self.0.take() {
            // Also runs on assertion failure, so neither the leader nor its
            // same-group child can outlive this test.
            leader.group().end();
            // Best effort: panicking in a drop that may already be unwinding
            // would abort and hide the assertion that failed.
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = leader.reap();
        }
    }
}

fn output_reader(mut output: impl Read + Send + 'static) -> (Receiver<u8>, JoinHandle<()>) {
    let (send, receive) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let mut byte = [0_u8; 1];
        while output.read_exact(&mut byte).is_ok() {
            if send.send(byte[0]).is_err() {
                return;
            }
        }
    });
    (receive, thread)
}

fn read_pair(receive: &Receiver<u8>) -> [u8; 2] {
    let mut bytes = [0; 2];
    for byte in &mut bytes {
        *byte = receive
            .recv_timeout(HANDSHAKE_TIMEOUT)
            .expect("both group members complete the handshake");
    }
    bytes
}

#[test]
fn terminate_sends_sigterm_to_the_owned_process_group() {
    let script = concat!(
        // `stop=0` precedes the ready byte: the test signals as soon as it has
        // read `p`, and a trap that ran before the assignment would be undone,
        // leaving the leader spinning and `reap` waiting forever.
        "stop=0; trap 'printf P; stop=1' TERM; ",
        "(trap 'printf C; exit 0' TERM; printf c; while :; do :; done) & ",
        "child=$!; printf p; ",
        "while [ \"$stop\" -eq 0 ]; do :; done; wait \"$child\""
    );
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let leader = start_leading_group(command).expect("shell starts");
    let mut leader = LeaderGuard::new(leader);
    let output = leader
        .0
        .as_mut()
        .expect("leader is still owned")
        .take_stdout()
        .expect("stdout is piped for the handshake");
    let (receive, reader) = output_reader(output);

    let mut ready = read_pair(&receive);
    ready.sort_unstable();
    assert_eq!(ready, *b"cp", "leader and child both started in the group");

    leader.leader().group().terminate();
    let mut terminated = read_pair(&receive);
    terminated.sort_unstable();
    assert_eq!(
        terminated, *b"CP",
        "SIGTERM reached both the group leader and its child"
    );
    leader.reap();
    reader
        .join()
        .expect("the output reader exits after both processes");
}

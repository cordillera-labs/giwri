# Capture diff interrupted-run recovery material

This directory preserves partial files found in GIWRI's disk-backed scratch for the interrupted implementation run on 2026-12-08. The source files are fragments staged by the agent; they have not been reviewed, integrated, or validated and are not authoritative implementation output.

The source GraphInstance is `graph_instance:01a2525a-0db0-73c2-8f05-0091055466ae`; its first implementation Activation is `activation:01a2525a-0e14-7273-910e-89113a020b0d`. GIWRI records its Waking as ambiguous with `ambiguous_retry = unsafe`, no WakingResult, and no surviving stdio fragment. Automatic replay is therefore prohibited. The Codex session data and Waking output slots did not survive, so this material cannot resume the prior process.

`logs/giwri-diff-red-store.log` shows a pre-implementation compile/test attempt failing because `ContentStore::compare_trees` was not implemented. The CLI attempt was interrupted during compilation. The two rules-check logs show setup failures (`/dev/fd/63` unavailable and a missing Git worktree), not passing rule checks. Treat these as diagnostics only.

The archived files intentionally exclude the temporary validation Git repository, build tree, Codex home, and credentials. Review the snippets against the current committed tree and the approved plan before reusing any of them. A fresh GIWRI invocation is required to continue the work.

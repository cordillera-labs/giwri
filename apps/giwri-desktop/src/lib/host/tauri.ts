import { invoke } from "@tauri-apps/api/core";
import type { HostBridge, SubstrateProbe } from "./bridge";

/**
 * Tauri transport implementation of {@link HostBridge}. `substrate_probe`
 * is a disposable scaffold command registered by the `giwri-desktop`
 * satellite crate (`src-tauri/src/lib.rs`), not a command-vocabulary
 * decision; a later protocol plan replaces it.
 */
export const tauriBridge: HostBridge = {
  async substrateProbe(): Promise<SubstrateProbe> {
    return invoke<SubstrateProbe>("substrate_probe");
  },
};

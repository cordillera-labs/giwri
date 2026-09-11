import { invoke } from "@tauri-apps/api/core";
import type { HostBridge, ProjectResolutionProbe, SubstrateProbe } from "./bridge";

type HostProjectResolutionProbe = Omit<ProjectResolutionProbe, "transport">;

/**
 * Tauri transport implementation of {@link HostBridge}. These commands are
 * provisional shell probes, not a frozen GUI protocol.
 */
export const tauriBridge: HostBridge = {
  async substrateProbe(): Promise<SubstrateProbe> {
    return invoke<SubstrateProbe>("substrate_probe");
  },

  async projectResolutionProbe(): Promise<ProjectResolutionProbe> {
    const probe = await invoke<HostProjectResolutionProbe>("project_resolution_probe");
    return { ...probe, transport: "tauri" };
  },
};

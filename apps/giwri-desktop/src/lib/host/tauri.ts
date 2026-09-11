import { invoke } from "@tauri-apps/api/core";
import type {
  HostBridge,
  ProjectResolutionProbe,
  RitualCatalogProbe,
  SubstrateProbe,
} from "./bridge";

type HostProjectResolutionProbe = Omit<ProjectResolutionProbe, "transport">;
type HostRitualCatalogProbe = Omit<RitualCatalogProbe, "transport">;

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

  async ritualCatalogProbe(): Promise<RitualCatalogProbe> {
    const probe = await invoke<HostRitualCatalogProbe>("ritual_catalog_probe");
    return { ...probe, transport: "tauri" };
  },
};

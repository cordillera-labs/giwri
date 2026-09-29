import { invoke } from "@tauri-apps/api/core";
import type {
  HostBridge,
  HostTelemetryProbe,
  ProjectResolutionProbe,
  RitualCatalogProbe,
  RitualDefinitionProbe,
  SubstrateProbe,
} from "./bridge";

type HostProjectResolutionProbe = Omit<ProjectResolutionProbe, "transport">;
type HostTelemetryProbeResult = Omit<HostTelemetryProbe, "transport">;
type HostRitualCatalogProbe = Omit<RitualCatalogProbe, "transport">;
type HostRitualDefinitionProbe = Omit<RitualDefinitionProbe, "transport">;

/**
 * Tauri transport implementation of {@link HostBridge}. These commands are
 * provisional shell probes, not a frozen GUI protocol.
 */
export const tauriBridge: HostBridge = {
  async substrateProbe(): Promise<SubstrateProbe> {
    return invoke<SubstrateProbe>("substrate_probe");
  },

  async hostTelemetryProbe(): Promise<HostTelemetryProbe> {
    const probe = await invoke<HostTelemetryProbeResult>(
      "host_telemetry_probe",
    );
    return { ...probe, transport: "tauri" };
  },

  async projectResolutionProbe(): Promise<ProjectResolutionProbe> {
    const probe = await invoke<HostProjectResolutionProbe>(
      "project_resolution_probe",
    );
    return { ...probe, transport: "tauri" };
  },

  async ritualCatalogProbe(): Promise<RitualCatalogProbe> {
    const probe = await invoke<HostRitualCatalogProbe>("ritual_catalog_probe");
    return { ...probe, transport: "tauri" };
  },

  async ritualDefinitionProbe(alias: string): Promise<RitualDefinitionProbe> {
    const probe = await invoke<HostRitualDefinitionProbe>(
      "ritual_definition_probe",
      { alias },
    );
    return { ...probe, transport: "tauri" };
  },
};

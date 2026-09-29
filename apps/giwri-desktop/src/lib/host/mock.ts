import type {
  HostBridge,
  HostTelemetryProbe,
  ProjectResolutionProbe,
  RitualCatalogProbe,
  RitualDefinitionProbe,
  SubstrateProbe,
} from "./bridge";

/**
 * Browser-only placeholder implementation of {@link HostBridge}, used when
 * `pnpm dev` runs in a plain browser tab with no Tauri host behind it. It
 * never fabricates host facts it did not receive.
 */
export const mockBridge: HostBridge = {
  async substrateProbe(): Promise<SubstrateProbe> {
    return {
      machine_protocol_version: null,
      host_crate_version: "browser-mock",
      transport: "browser-mock",
    };
  },

  async hostTelemetryProbe(): Promise<HostTelemetryProbe> {
    return {
      available: false,
      scope: "host",
      sampled_at_ms: Date.now(),
      sample_interval_ms: 0,
      cpu_utilization_pct: null,
      memory_total_bytes: null,
      memory_available_bytes: null,
      network_rx_bytes_per_sec: null,
      network_tx_bytes_per_sec: null,
      gpu_utilization_pct: null,
      gpu_source: null,
      workers: null,
      message: "Host resource telemetry requires the Tauri host.",
      transport: "browser-mock",
    };
  },

  async projectResolutionProbe(): Promise<ProjectResolutionProbe> {
    return {
      resolved: false,
      root: null,
      location: null,
      message: "Project resolution requires the Tauri host.",
      transport: "browser-mock",
    };
  },

  async ritualCatalogProbe(): Promise<RitualCatalogProbe> {
    return {
      available: false,
      project_name: null,
      rituals: [],
      location: null,
      message: "Tracked Ritual bindings require the Tauri host.",
      transport: "browser-mock",
    };
  },

  async ritualDefinitionProbe(alias: string): Promise<RitualDefinitionProbe> {
    return {
      available: false,
      alias,
      path: null,
      nodes: [],
      edges: [],
      relations: [],
      expansions: [],
      gathers: [],
      location: null,
      message: "Ritual definition projection requires the Tauri host.",
      transport: "browser-mock",
    };
  },
};

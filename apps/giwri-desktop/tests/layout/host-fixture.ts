import type { Page } from "@playwright/test";

/**
 * Test-only host facts for the `boundary-summons` example
 * (examples/boundary-summons), shaped exactly as the Tauri host commands return
 * them. They are installed at the Tauri invoke boundary inside the test
 * browser, so the frontend runs its real Tauri transport. This is a fixture,
 * not mock host behaviour: the shipped browser mock still refuses host facts.
 */
export const boundarySummonsHost = {
  substrate_probe: {
    machine_protocol_version: 1,
    host_crate_version: "layout-witness",
  },
  host_telemetry_probe: {
    available: true,
    scope: "host",
    sampled_at_ms: 0,
    sample_interval_ms: 1000,
    cpu_utilization_pct: 23,
    memory_total_bytes: 16_000_000_000,
    memory_available_bytes: 9_000_000_000,
    network_rx_bytes_per_sec: 12_000,
    network_tx_bytes_per_sec: 4_000,
    gpu_utilization_pct: null,
    gpu_source: null,
    workers: 4,
    message: null,
  },
  project_resolution_probe: {
    resolved: true,
    root: "/tmp/layout-witness/viewer-project",
    location: null,
    message: null,
  },
  ritual_catalog_probe: {
    available: true,
    project_name: "boundary-summons screenshot fixture",
    rituals: [{ alias: "viewer", path: "ritual.toml" }],
    location: null,
    message: null,
  },
  ritual_definition_probe: {
    available: true,
    alias: "viewer",
    path: "ritual.toml",
    nodes: [
      { name: "build-report", rank: 0, is_entry: true, is_template: false },
      {
        name: "reobserve-source",
        rank: 1,
        is_entry: false,
        is_template: false,
      },
      { name: "vigil-report", rank: 2, is_entry: false, is_template: false },
      { name: "publish-report", rank: 3, is_entry: false, is_template: false },
    ],
    edges: [
      {
        producer: "build-report",
        consumer: "reobserve-source",
        order_only: true,
      },
      { producer: "build-report", consumer: "vigil-report", order_only: false },
      {
        producer: "reobserve-source",
        consumer: "vigil-report",
        order_only: true,
      },
      {
        producer: "build-report",
        consumer: "publish-report",
        order_only: false,
      },
      {
        producer: "vigil-report",
        consumer: "publish-report",
        order_only: true,
      },
    ],
    relations: [],
    expansions: [],
    gathers: [],
    location: null,
    message: null,
  },
} as const;

export async function installFixtureHost(page: Page): Promise<void> {
  await page.addInitScript(
    (facts: Record<string, unknown>) => {
      const scope = window as unknown as Record<string, unknown>;
      scope.isTauri = true;
      scope.__TAURI_INTERNALS__ = {
        invoke: async (command: string) => {
          if (!(command in facts)) throw new Error(`no fixture for ${command}`);
          return structuredClone(facts[command]);
        },
        transformCallback: () => 0,
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main" },
        },
      };
    },
    boundarySummonsHost as unknown as Record<string, unknown>,
  );
}

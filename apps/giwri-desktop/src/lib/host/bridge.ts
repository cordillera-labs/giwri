import { isTauri } from "@tauri-apps/api/core";
import { tauriBridge } from "./tauri";
import { mockBridge } from "./mock";

/**
 * The disposable scaffold shape reported by `substrate_probe`.
 *
 * This is a linkage witness, not the future GUI-host command vocabulary: it
 * proves the desktop shell can call into the Tauri host and the Tauri host
 * can consume an established GIWRI workspace fact
 * (`giwri_protocol::PROTOCOL_VERSION`). A later protocol plan defines the
 * real GUI<->core request/result/event surface and this probe goes away.
 */
export interface SubstrateProbe {
  machine_protocol_version: number | null;
  host_crate_version: string;
  transport: "tauri" | "browser-mock";
}


/**
 * Read-only whole-machine resource telemetry. Raw host measurements cross this
 * boundary; visualization-specific normalization belongs to instruments such
 * as the Hypillary. Optional channels mean "not measured", never zero.
 */
export interface HostTelemetryProbe {
  available: boolean;
  scope: "host";
  sampled_at_ms: number;
  sample_interval_ms: number;
  cpu_utilization_pct: number | null;
  memory_total_bytes: number | null;
  memory_available_bytes: number | null;
  network_rx_bytes_per_sec: number | null;
  network_tx_bytes_per_sec: number | null;
  gpu_utilization_pct: number | null;
  gpu_source: string | null;
  workers: number | null;
  message: string | null;
  transport: "tauri" | "browser-mock";
}

/**
 * Read-only implicit project-resolution facts. In Tauri this is produced by
 * the canonical `giwri_cli::resolve_project(None)` operation; browser mode
 * reports that host resolution is unavailable rather than fabricating state.
 */
export interface ProjectResolutionProbe {
  resolved: boolean;
  root: string | null;
  location: string | null;
  message: string | null;
  transport: "tauri" | "browser-mock";
}

/** One tracked Ritual alias authored in the resolved project's `giwri.toml`. */
export interface RitualCatalogEntry {
  alias: string;
  path: string;
}

/**
 * Read-only project-authored Ritual bindings. This is not filesystem
 * discovery: only canonical `[ritual.<alias>]` bindings are reported.
 */
export interface RitualCatalogProbe {
  available: boolean;
  project_name: string | null;
  rituals: RitualCatalogEntry[];
  location: string | null;
  message: string | null;
  transport: "tauri" | "browser-mock";
}

/** One validated Summon in the selected Ritual's canonical static plan. */
export interface RitualDefinitionNode {
  name: string;
  rank: number;
  is_entry: boolean;
  is_template: boolean;
}

/** One canonical derived producer-to-consumer edge. */
export interface RitualDefinitionEdge {
  producer: string;
  consumer: string;
  order_only: boolean;
}

/** One canonical expansion-wiring relation. */
export interface RitualDefinitionRelation {
  producer: string;
  consumer: string;
  kind: string;
}

/**
 * Read-only static graph projection for one tracked Ritual. It deliberately
 * contains no execution state, history, or empirical measurements.
 */
export interface RitualDefinitionProbe {
  available: boolean;
  alias: string;
  path: string | null;
  nodes: RitualDefinitionNode[];
  edges: RitualDefinitionEdge[];
  relations: RitualDefinitionRelation[];
  expansions: string[];
  gathers: string[];
  location: string | null;
  message: string | null;
  transport: "tauri" | "browser-mock";
}

/** The one place the frontend reaches the host: request/result today, events later. */
export interface HostBridge {
  substrateProbe(): Promise<SubstrateProbe>;
  hostTelemetryProbe(): Promise<HostTelemetryProbe>;
  projectResolutionProbe(): Promise<ProjectResolutionProbe>;
  ritualCatalogProbe(): Promise<RitualCatalogProbe>;
  ritualDefinitionProbe(alias: string): Promise<RitualDefinitionProbe>;
  // Event subscription enters here once a protocol plan defines it; none
  // exists yet, so no subscribe/unsubscribe method is declared.
}

/**
 * Select the transport. Uses the public `isTauri()` API from
 * `@tauri-apps/api/core`; deliberately does not probe private
 * implementation globals such as `window.__TAURI_INTERNALS__`.
 */
export function selectHostBridge(): HostBridge {
  return isTauri() ? tauriBridge : mockBridge;
}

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

/** The one place the frontend reaches the host: request/result today, events later. */
export interface HostBridge {
  substrateProbe(): Promise<SubstrateProbe>;
  projectResolutionProbe(): Promise<ProjectResolutionProbe>;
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

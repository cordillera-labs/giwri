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
  /**
   * `giwri_protocol::PROTOCOL_VERSION` as observed by the Tauri host, or
   * `null` in the browser mock, which never fabricates a value it did not
   * receive from the host.
   */
  machine_protocol_version: number | null;
  /** `CARGO_PKG_VERSION` of the `giwri-desktop` Tauri host crate, or the mock's own stand-in. */
  host_crate_version: string;
  /** Which transport produced this probe. */
  transport: "tauri" | "browser-mock";
}

/** The one place the frontend reaches the host: request/result today, events later. */
export interface HostBridge {
  substrateProbe(): Promise<SubstrateProbe>;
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

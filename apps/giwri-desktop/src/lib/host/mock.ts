import type { HostBridge, SubstrateProbe } from "./bridge";

/**
 * Browser-only placeholder implementation of {@link HostBridge}, used when
 * `pnpm dev` runs in a plain browser tab with no Tauri host behind it. It
 * never fabricates a `machine_protocol_version` it did not receive, so that
 * field is always `null` here.
 */
export const mockBridge: HostBridge = {
  async substrateProbe(): Promise<SubstrateProbe> {
    return {
      machine_protocol_version: null,
      host_crate_version: "browser-mock",
      transport: "browser-mock",
    };
  },
};

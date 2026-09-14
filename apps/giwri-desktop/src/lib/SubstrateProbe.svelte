<script lang="ts">
  import { onMount } from "svelte";
  import { selectHostBridge } from "./host/bridge";
  import type { SubstrateProbe } from "./host/bridge";

  let probe: SubstrateProbe | undefined = $state(undefined);
  let error: string | undefined = $state(undefined);

  onMount(async () => {
    try {
      probe = await selectHostBridge().substrateProbe();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
  });
</script>

<div class="substrate-probe">
  {#if error}
    <p>substrate probe failed: {error}</p>
  {:else if probe}
    <dl>
      <dt>machine_protocol_version</dt>
      <dd>{probe.machine_protocol_version ?? "null"}</dd>
      <dt>host_crate_version</dt>
      <dd>{probe.host_crate_version}</dd>
      <dt>transport</dt>
      <dd>{probe.transport}</dd>
    </dl>
  {:else}
    <p>probing host…</p>
  {/if}
</div>

<style>
  .substrate-probe {
    border: 1px solid currentColor;
    padding: 0.75rem 1rem;
  }

  dl {
    margin: 0;
  }

  dt {
    font-weight: 600;
  }

  dd {
    margin: 0 0 0.5rem 0;
  }
</style>

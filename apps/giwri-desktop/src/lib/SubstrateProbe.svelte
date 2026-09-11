<script lang="ts">
  import { onMount } from "svelte";
  import { selectHostBridge } from "./host/bridge";
  import type { ProjectResolutionProbe, SubstrateProbe } from "./host/bridge";

  let probe: SubstrateProbe | undefined = $state(undefined);
  let project: ProjectResolutionProbe | undefined = $state(undefined);
  let error: string | undefined = $state(undefined);

  onMount(async () => {
    try {
      const bridge = selectHostBridge();
      [probe, project] = await Promise.all([
        bridge.substrateProbe(),
        bridge.projectResolutionProbe(),
      ]);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
  });
</script>

<div class="substrate-probe">
  {#if error}
    <p>host probe failed: {error}</p>
  {:else if probe && project}
    <dl>
      <dt>machine_protocol_version</dt>
      <dd>{probe.machine_protocol_version ?? "null"}</dd>
      <dt>host_crate_version</dt>
      <dd>{probe.host_crate_version}</dd>
      <dt>transport</dt>
      <dd>{probe.transport}</dd>
      <dt>implicit_project_resolution</dt>
      <dd>{project.resolved ? "resolved" : project.transport === "tauri" ? "unresolved" : "host unavailable"}</dd>
      {#if project.root}
        <dt>project_root</dt>
        <dd>{project.root}</dd>
      {:else if project.message}
        <dt>resolution_message</dt>
        <dd>{project.message}</dd>
      {/if}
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
    overflow-wrap: anywhere;
  }
</style>

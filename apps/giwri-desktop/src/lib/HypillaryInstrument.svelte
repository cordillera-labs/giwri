<script lang="ts">
  import { onMount } from "svelte";
  import { selectHostBridge } from "./host/bridge";
  import type { HostTelemetryProbe } from "./host/bridge";
  import {
    formatByteRate,
    HypillaryRenderer,
    projectHostTelemetry,
  } from "./hypillary";

  let {
    groundedVocabulary = false,
    onDismiss,
  }: {
    groundedVocabulary?: boolean;
    onDismiss: () => void;
  } = $props();

  let canvas: HTMLCanvasElement | undefined = $state(undefined);
  let telemetry: HostTelemetryProbe | undefined = $state(undefined);
  let error: string | undefined = $state(undefined);

  const projection = $derived(
    telemetry ? projectHostTelemetry(telemetry) : undefined,
  );

  onMount(() => {
    if (!canvas) return;

    const renderer = new HypillaryRenderer(canvas);
    const bridge = selectHostBridge();
    let stopped = false;
    let timer: number | undefined;

    async function sample() {
      try {
        const next = await bridge.hostTelemetryProbe();
        if (stopped) return;
        telemetry = next;
        error = undefined;
        renderer.setTelemetry(projectHostTelemetry(next));
      } catch (cause) {
        if (stopped) return;
        error = cause instanceof Error ? cause.message : String(cause);
      } finally {
        if (!stopped) timer = window.setTimeout(sample, 500);
      }
    }

    void sample();

    return () => {
      stopped = true;
      if (timer !== undefined) window.clearTimeout(timer);
      renderer.dispose();
    };
  });

  function percent(value: number | null | undefined): string {
    return value === null || value === undefined
      ? "UNBOUND"
      : value.toFixed(0) + "%";
  }

  function bytes(value: number | null | undefined): string {
    if (value === null || value === undefined) return "UNBOUND";
    const gibibytes = value / 1024 ** 3;
    return gibibytes >= 1
      ? gibibytes.toFixed(1) + " GiB"
      : (value / 1024 ** 2).toFixed(0) + " MiB";
  }
</script>

<aside
  id="hypillary-instrument"
  class="hypillary-instrument"
  aria-label={(groundedVocabulary ? "Resource sphere" : "Hypillary") +
    " host resource telemetry"}
>
  <header>
    <div>
      <span class="eyebrow">HOST RESOURCE INSTRUMENT / LIVE</span>
      <strong>{groundedVocabulary ? "RESOURCE SPHERE" : "HYPILLARY"}</strong>
      <small>4D TELEMETRY PROJECTION · HOST SCOPE</small>
    </div>
    <button type="button" onclick={onDismiss}>DISMISS</button>
  </header>

  <div class="hypillary-stage">
    <canvas
      bind:this={canvas}
      aria-label="Four-dimensional telemetry sphere. Drag to orbit and use the mouse wheel to zoom."
    ></canvas>
    <div class="stage-register" aria-hidden="true">
      <span>S³ → ℝ³</span>
      <span>XY · XZ · YZ · XW · YW · ZW</span>
    </div>
    {#if telemetry?.gpu_utilization_pct === null}
      <span class="colour-unbound">CPU↔GPU COLOUR FIELD / GPU UNBOUND</span>
    {/if}
  </div>

  {#if error}
    <div class="telemetry-refusal">
      <strong>TELEMETRY REFUSED</strong>
      <span>{error}</span>
    </div>
  {:else if telemetry && !telemetry.available}
    <div class="telemetry-refusal">
      <strong>HOST CHANNEL UNAVAILABLE</strong>
      <span>{telemetry.message ?? "No host resource telemetry is available."}</span>
    </div>
  {:else}
    <div class="telemetry-grid">
      <div>
        <span>CPU</span>
        <strong>{percent(projection?.cpu)}</strong>
        <small>XY / XZ / YZ</small>
      </div>
      <div>
        <span>MEMORY</span>
        <strong>{percent(projection?.memory)}</strong>
        <small>{bytes(telemetry?.memory_available_bytes)} available</small>
      </div>
      <div>
        <span>NETWORK</span>
        <strong>{percent(projection?.network)}</strong>
        <small>{formatByteRate(projection?.networkBytesPerSecond ?? null)}</small>
      </div>
      <div class:unbound={projection?.gpu === null || projection?.gpu === undefined}>
        <span>GPU</span>
        <strong>{percent(projection?.gpu)}</strong>
        <small>{telemetry?.gpu_source ?? "no trusted utilization counter"}</small>
      </div>
      <div class="unbound">
        <span>WORKERS</span>
        <strong>{projection?.workers ?? "UNBOUND"}</strong>
        <small>GIWRI runtime channel pending</small>
      </div>
    </div>
  {/if}

  <footer>
    <span>MEM = 100 × (1 − available / total)</span>
    <span>NET = log activity · 1 GiB/s reference</span>
    <span>
      SAMPLE {telemetry?.sample_interval_ms ?? "—"} ms ·
      {telemetry?.transport ?? "probing"}
    </span>
  </footer>
</aside>

<style>
  .hypillary-instrument {
    position: absolute;
    z-index: 18;
    right: 92px;
    bottom: 66px;
    width: min(500px, 48vw);
    padding: 12px 14px 12px 17px;
    color: var(--giwri-color-text);
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 52%, transparent);
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 48%, transparent);
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 18%, transparent);
    background:
      linear-gradient(
        90deg,
        color-mix(in srgb, var(--giwri-color-plate) 96%, transparent),
        color-mix(in srgb, var(--giwri-color-field) 90%, transparent) 72%,
        transparent
      );
    box-shadow:
      inset 3px 0
        color-mix(in srgb, var(--giwri-color-inspection) 18%, transparent),
      -18px 22px 42px rgb(0 0 0 / 0.28);
    font-family: "Arial Narrow", "Roboto Condensed", system-ui, sans-serif;
  }

  .hypillary-instrument::before {
    content: "";
    position: absolute;
    right: -70px;
    top: 27px;
    width: 70px;
    height: 1px;
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-inspection) 54%, transparent),
      color-mix(in srgb, var(--giwri-color-authority) 14%, transparent)
    );
  }

  .hypillary-instrument::after {
    content: "";
    position: absolute;
    right: -76px;
    top: 23px;
    width: 8px;
    height: 8px;
    border: 1px solid
      color-mix(
        in srgb,
        var(--giwri-color-inspection) 68%,
        var(--giwri-color-authority)
      );
    background: var(--giwri-color-field);
    transform: rotate(45deg);
  }

  header {
    display: flex;
    align-items: start;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 9px;
  }

  header > div {
    display: grid;
    gap: 1px;
  }

  .eyebrow {
    color: var(--giwri-color-inspection);
    font-size: 0.48rem;
    font-weight: 700;
    letter-spacing: 0.22em;
  }

  header strong {
    color: color-mix(
      in srgb,
      var(--giwri-color-authority) 86%,
      var(--giwri-color-text)
    );
    font-size: 1.24rem;
    font-weight: 900;
    letter-spacing: 0.16em;
    line-height: 1;
  }

  header small,
  footer,
  .telemetry-grid small {
    color: var(--giwri-color-text-muted);
    font:
      0.4rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.08em;
  }

  header button {
    border: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 28%, transparent);
    background: transparent;
    color: var(--giwri-color-text-muted);
    padding: 5px 8px;
    font-size: 0.5rem;
    letter-spacing: 0.14em;
    cursor: pointer;
  }

  .hypillary-stage {
    position: relative;
    height: 226px;
    overflow: hidden;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 16%, transparent);
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 16%, transparent);
    background:
      radial-gradient(
        circle at 50% 48%,
        color-mix(in srgb, var(--giwri-color-historical) 9%, transparent),
        transparent 48%
      ),
      color-mix(in srgb, var(--giwri-color-field) 94%, transparent);
  }

  canvas {
    width: 100%;
    height: 100%;
    display: block;
    touch-action: none;
  }

  .stage-register {
    position: absolute;
    inset: 7px 8px auto;
    display: flex;
    justify-content: space-between;
    gap: 12px;
    pointer-events: none;
    color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 48%,
      transparent
    );
    font:
      0.38rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.1em;
  }

  .colour-unbound {
    position: absolute;
    right: 8px;
    bottom: 7px;
    color: color-mix(
      in srgb,
      var(--giwri-color-authority) 68%,
      var(--giwri-color-text-muted)
    );
    font:
      0.38rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.09em;
    pointer-events: none;
  }

  .telemetry-grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    margin-top: 9px;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 14%, transparent);
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 12%, transparent);
  }

  .telemetry-grid > div {
    min-width: 0;
    padding: 7px 8px 8px;
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 10%, transparent);
  }

  .telemetry-grid > div:first-child {
    border-left: 0;
  }

  .telemetry-grid span {
    display: block;
    color: var(--giwri-color-inspection);
    font-size: 0.42rem;
    letter-spacing: 0.16em;
  }

  .telemetry-grid strong {
    display: block;
    margin: 2px 0 1px;
    color: var(--giwri-color-text);
    font:
      0.78rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    font-weight: 700;
  }

  .telemetry-grid small {
    display: block;
    min-height: 1.9em;
    overflow-wrap: anywhere;
  }

  .telemetry-grid .unbound strong {
    color: color-mix(
      in srgb,
      var(--giwri-color-authority) 58%,
      var(--giwri-color-text-muted)
    );
  }

  .telemetry-refusal {
    display: grid;
    gap: 4px;
    margin-top: 8px;
    padding: 9px 10px;
    border-left: 2px solid var(--giwri-color-severe);
    background: color-mix(
      in srgb,
      var(--giwri-color-severe) 5%,
      transparent
    );
    font:
      0.5rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
  }

  .telemetry-refusal strong {
    color: var(--giwri-color-severe);
    letter-spacing: 0.12em;
  }

  .telemetry-refusal span {
    color: var(--giwri-color-text-muted);
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 6px 14px;
    margin-top: 7px;
    text-transform: uppercase;
  }

  :global(.profile-host[data-intensity="subdued"]) .hypillary-instrument {
    border-color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 34%,
      transparent
    );
    background: color-mix(
      in srgb,
      var(--giwri-color-field) 97%,
      var(--giwri-color-plate) 3%
    );
    box-shadow: none;
  }

  :global(.profile-host[data-intensity="deranged"]) .hypillary-instrument {
    border-top-color: color-mix(
      in srgb,
      var(--giwri-color-authority) 42%,
      var(--giwri-color-historical)
    );
    border-left-color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 48%,
      var(--giwri-color-historical)
    );
  }

  :global(.profile-host[data-intensity="deranged"]) .hypillary-instrument::before {
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-inspection) 42%, transparent),
      color-mix(in srgb, var(--giwri-color-historical) 18%, transparent)
    );
  }
</style>

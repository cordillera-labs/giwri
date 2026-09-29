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
  <span class="instrument-overprint" aria-hidden="true">
    {groundedVocabulary ? "RESOURCE" : "HYPILLARY"}
  </span>

  <header>
    <div class="identity">
      <span class="eyebrow">HOST RESOURCE INSTRUMENT / LIVE</span>
      <strong>{groundedVocabulary ? "RESOURCE SPHERE" : "HYPILLARY"}</strong>
      <small>4D TELEMETRY PROJECTION · HOST SCOPE</small>
    </div>
    <div class="header-register" aria-hidden="true">
      <span>H-04</span>
      <span>S³ / ℝ³</span>
    </div>
    <button type="button" onclick={onDismiss}>DISMISS</button>
  </header>

  <div class="instrument-body">
    <div class="hypillary-stage">
      <span class="aperture-frame" aria-hidden="true"></span>
      <span class="aperture-axis axis-x" aria-hidden="true"></span>
      <span class="aperture-axis axis-y" aria-hidden="true"></span>
      <span class="memory-envelope" aria-hidden="true">
        <b>MEMORY ENVELOPE</b>
      </span>
      {#if projection?.gpu !== null && projection?.gpu !== undefined}
        <span class="zw-axis" aria-hidden="true"><b>ZW / GPU</b></span>
      {/if}
      <canvas
        bind:this={canvas}
        aria-label="Four-dimensional telemetry sphere. Drag to orbit and use the mouse wheel to zoom."
      ></canvas>
      <div class="stage-register" aria-hidden="true">
        <span>S³ → ℝ³</span>
        <span>XY · XZ · YZ · XW · YW · ZW</span>
      </div>
      <span class="interaction-register" aria-hidden="true"
        >DRAG ORBIT · WHEEL ZOOM</span
      >
      {#if telemetry?.gpu_utilization_pct === null}
        <span class="colour-unbound">CPU↔GPU FIELD · GPU UNBOUND</span>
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
        <span
          >{telemetry.message ??
            "No host resource telemetry is available."}</span
        >
      </div>
    {:else}
      <div
        class="telemetry-spine"
        aria-label="Host resource telemetry channels"
      >
        <div class="telemetry-channel">
          <span>CPU / ROTATION</span>
          <strong>{percent(projection?.cpu)}</strong>
          <span class="meter" aria-hidden="true"
            ><i style={`width: ${projection?.cpu ?? 0}%`}></i></span
          >
          <small>XY · XZ · YZ</small>
        </div>
        <div class="telemetry-channel">
          <span>MEMORY / ENVELOPE</span>
          <strong>{percent(projection?.memory)}</strong>
          <span class="meter" aria-hidden="true"
            ><i style={`width: ${projection?.memory ?? 0}%`}></i></span
          >
          <small>{bytes(telemetry?.memory_available_bytes)} available</small>
        </div>
        <div class="telemetry-channel">
          <span>NETWORK / WAVE</span>
          <strong>{percent(projection?.network)}</strong>
          <span class="meter" aria-hidden="true"
            ><i style={`width: ${projection?.network ?? 0}%`}></i></span
          >
          <small
            >{formatByteRate(projection?.networkBytesPerSecond ?? null)}</small
          >
        </div>
        <div
          class="telemetry-channel"
          class:unbound={projection?.gpu === null ||
            projection?.gpu === undefined}
        >
          <span>GPU / ZW TWIST</span>
          <strong>{percent(projection?.gpu)}</strong>
          <span class="meter" aria-hidden="true"
            ><i style={`width: ${projection?.gpu ?? 0}%`}></i></span
          >
          <small
            >{telemetry?.gpu_source ?? "no trusted utilization counter"}</small
          >
        </div>
        <div class="telemetry-channel unbound workers">
          <span>WORKERS / FIBERS</span>
          <strong>{projection?.workers ?? "UNBOUND"}</strong>
          <small>GIWRI runtime channel pending</small>
        </div>
      </div>
    {/if}
  </div>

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
    right: 86px;
    bottom: 62px;
    width: min(590px, 54vw);
    min-width: 520px;
    padding: 14px 16px 11px 20px;
    overflow: visible;
    color: var(--giwri-color-text);
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 58%, transparent);
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 52%, transparent);
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 17%, transparent);
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-plate) 97%, transparent),
      color-mix(in srgb, var(--giwri-color-field) 93%, transparent) 76%,
      transparent
    );
    box-shadow:
      inset 4px 0
        color-mix(in srgb, var(--giwri-color-inspection) 14%, transparent),
      -18px 22px 42px rgb(0 0 0 / 0.28);
    font-family: "Arial Narrow", "Roboto Condensed", system-ui, sans-serif;
  }

  .hypillary-instrument::before {
    content: "";
    position: absolute;
    right: -66px;
    top: 31px;
    width: 66px;
    height: 1px;
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-inspection) 66%, transparent),
      color-mix(in srgb, var(--giwri-color-authority) 16%, transparent)
    );
  }

  .hypillary-instrument::after {
    content: "";
    position: absolute;
    right: -72px;
    top: 27px;
    width: 8px;
    height: 8px;
    border: 1px solid
      color-mix(
        in srgb,
        var(--giwri-color-inspection) 72%,
        var(--giwri-color-authority)
      );
    background: var(--giwri-color-field);
    transform: rotate(45deg);
  }

  .instrument-overprint {
    position: absolute;
    z-index: 0;
    left: 12px;
    top: 54px;
    color: color-mix(in srgb, var(--giwri-color-authority) 5%, transparent);
    font-size: clamp(3.4rem, 5.6vw, 5.2rem);
    font-weight: 950;
    letter-spacing: -0.055em;
    line-height: 0.8;
    pointer-events: none;
    user-select: none;
  }

  header {
    position: relative;
    z-index: 3;
    display: grid;
    grid-template-columns: 1fr auto auto;
    align-items: start;
    gap: 12px;
    min-height: 44px;
    margin-bottom: 8px;
    padding-right: 2px;
  }

  .identity {
    display: grid;
    gap: 1px;
  }

  .eyebrow {
    color: var(--giwri-color-inspection);
    font-size: 0.46rem;
    font-weight: 800;
    letter-spacing: 0.24em;
  }

  header strong {
    color: color-mix(
      in srgb,
      var(--giwri-color-authority) 86%,
      var(--giwri-color-text)
    );
    font-size: 1.34rem;
    font-weight: 950;
    letter-spacing: 0.15em;
    line-height: 1;
  }

  header small,
  footer,
  .telemetry-channel small {
    color: var(--giwri-color-text-muted);
    font:
      0.39rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.075em;
  }

  .header-register {
    display: grid;
    min-width: 54px;
    padding-left: 9px;
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 22%, transparent);
    color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 74%,
      var(--giwri-color-text-muted)
    );
    font:
      0.4rem/1.45 ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.12em;
  }

  header button {
    border: 0;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 34%, transparent);
    border-right: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 18%, transparent);
    background: linear-gradient(
      270deg,
      color-mix(in srgb, var(--giwri-color-plate) 64%, transparent),
      transparent
    );
    color: var(--giwri-color-text-muted);
    padding: 6px 8px 5px 12px;
    font-size: 0.48rem;
    letter-spacing: 0.14em;
    cursor: pointer;
  }

  .instrument-body {
    position: relative;
    z-index: 2;
    display: grid;
    grid-template-columns: minmax(0, 1fr) 168px;
    gap: 10px;
    align-items: stretch;
  }

  .hypillary-stage {
    position: relative;
    height: 326px;
    overflow: hidden;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 24%, transparent);
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 13%, transparent);
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 20%, transparent);
    background: linear-gradient(
      180deg,
      color-mix(in srgb, var(--giwri-color-plate) 42%, transparent),
      color-mix(in srgb, var(--giwri-color-field) 95%, transparent)
    );
  }

  .memory-envelope {
    position: absolute;
    z-index: 2;
    left: 50%;
    top: 50%;
    width: min(66%, 228px);
    aspect-ratio: 1;
    translate: -50% -50%;
    border: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 48%, transparent);
    border-radius: 50%;
    pointer-events: none;
  }

  .memory-envelope::after {
    content: "";
    position: absolute;
    left: 100%;
    top: 50%;
    width: 38px;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 32%, transparent);
  }

  .memory-envelope b {
    position: absolute;
    left: calc(100% + 42px);
    top: calc(50% - 5px);
    white-space: nowrap;
    color: color-mix(
      in srgb,
      var(--giwri-color-authority) 68%,
      var(--giwri-color-text-muted)
    );
    font:
      0.34rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    font-weight: 500;
    letter-spacing: 0.09em;
  }

  .zw-axis {
    position: absolute;
    z-index: 2;
    left: 50%;
    top: 50%;
    width: min(58%, 204px);
    translate: -50% -50%;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-historical) 34%, transparent);
    transform: rotate(-34deg);
    transform-origin: center;
    pointer-events: none;
  }

  .zw-axis b {
    position: absolute;
    right: 0;
    top: -12px;
    color: color-mix(
      in srgb,
      var(--giwri-color-historical) 62%,
      var(--giwri-color-text-muted)
    );
    font:
      0.32rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    font-weight: 500;
    letter-spacing: 0.08em;
    transform: rotate(34deg);
  }

  .aperture-frame {
    position: absolute;
    z-index: 2;
    inset: 20px 24px;
    pointer-events: none;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 16%, transparent);
    border-right: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 16%, transparent);
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 10%, transparent);
    clip-path: polygon(
      0 0,
      calc(100% - 16px) 0,
      100% 16px,
      100% 100%,
      16px 100%,
      0 calc(100% - 16px)
    );
  }

  .aperture-axis {
    position: absolute;
    z-index: 2;
    left: 50%;
    top: 50%;
    pointer-events: none;
    opacity: 0.38;
  }

  .axis-x {
    width: 72%;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 24%, transparent);
    translate: -50% 0;
  }

  .axis-y {
    height: 72%;
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 18%, transparent);
    translate: 0 -50%;
  }

  canvas {
    position: relative;
    z-index: 3;
    width: 100%;
    height: 100%;
    display: block;
    touch-action: none;
  }

  .stage-register {
    position: absolute;
    z-index: 5;
    inset: 8px 9px auto;
    display: flex;
    justify-content: space-between;
    gap: 12px;
    pointer-events: none;
    color: color-mix(in srgb, var(--giwri-color-inspection) 62%, transparent);
    font:
      0.37rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.1em;
  }

  .interaction-register {
    position: absolute;
    z-index: 5;
    left: 9px;
    bottom: 8px;
    color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 48%,
      var(--giwri-color-text-muted)
    );
    font:
      0.34rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.09em;
    pointer-events: none;
  }

  .colour-unbound {
    position: absolute;
    z-index: 5;
    right: 30px;
    bottom: 8px;
    color: color-mix(
      in srgb,
      var(--giwri-color-authority) 68%,
      var(--giwri-color-text-muted)
    );
    font:
      0.36rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.09em;
    pointer-events: none;
  }

  .telemetry-spine {
    display: grid;
    grid-template-rows: repeat(5, minmax(0, 1fr));
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 24%, transparent);
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 18%, transparent);
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-plate) 70%, transparent),
      transparent
    );
  }

  .telemetry-channel {
    min-width: 0;
    padding: 8px 7px 7px 11px;
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-text) 7%, transparent);
  }

  .telemetry-channel > span:first-child {
    display: block;
    color: var(--giwri-color-inspection);
    font-size: 0.39rem;
    font-weight: 800;
    letter-spacing: 0.13em;
  }

  .telemetry-channel strong {
    display: block;
    margin: 2px 0 2px;
    color: var(--giwri-color-text);
    font:
      0.88rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    font-weight: 750;
    letter-spacing: -0.02em;
  }

  .telemetry-channel small {
    display: block;
    min-height: 1.9em;
    overflow-wrap: anywhere;
  }

  .telemetry-channel.unbound strong {
    color: color-mix(
      in srgb,
      var(--giwri-color-authority) 58%,
      var(--giwri-color-text-muted)
    );
  }

  .meter {
    display: block;
    width: 100%;
    height: 3px;
    margin: 4px 0 5px;
    overflow: hidden;
    background: color-mix(
      in srgb,
      var(--giwri-color-inspection) 9%,
      transparent
    );
  }

  .meter i {
    display: block;
    height: 100%;
    max-width: 100%;
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-inspection) 78%, transparent),
      color-mix(in srgb, var(--giwri-color-selected) 72%, transparent)
    );
  }

  .workers {
    border-bottom-color: transparent;
  }

  .telemetry-refusal {
    grid-column: 2;
    display: grid;
    align-content: start;
    gap: 5px;
    padding: 12px 10px;
    border-left: 2px solid var(--giwri-color-severe);
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-severe) 22%, transparent);
    background: color-mix(in srgb, var(--giwri-color-severe) 5%, transparent);
    font:
      0.48rem ui-monospace,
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
    position: relative;
    z-index: 2;
    display: grid;
    grid-template-columns: 1fr 1fr auto;
    gap: 6px 12px;
    margin-top: 8px;
    padding-top: 6px;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 14%, transparent);
    text-transform: uppercase;
  }

  :global(.profile-host[data-intensity="subdued"]) .hypillary-instrument {
    right: 84px;
    min-width: 500px;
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

  :global(.profile-host[data-intensity="subdued"]) .instrument-overprint {
    display: none;
  }

  :global(.profile-host[data-intensity="subdued"]) .memory-envelope {
    border-color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 34%,
      transparent
    );
  }

  :global(.profile-host[data-intensity="subdued"]) .aperture-frame {
    clip-path: none;
  }

  :global(.profile-host[data-intensity="deranged"]) .hypillary-instrument {
    right: 78px;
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

  :global(.profile-host[data-intensity="deranged"]) .instrument-overprint {
    left: -8px;
    top: 63px;
    color: color-mix(in srgb, var(--giwri-color-historical) 8%, transparent);
    transform: rotate(-4deg);
  }

  :global(.profile-host[data-intensity="deranged"]) .telemetry-spine {
    transform: translateY(7px);
    border-left-color: color-mix(
      in srgb,
      var(--giwri-color-historical) 34%,
      var(--giwri-color-inspection)
    );
  }

  :global(.profile-host[data-intensity="deranged"])
    .hypillary-instrument::before {
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-inspection) 42%, transparent),
      color-mix(in srgb, var(--giwri-color-historical) 18%, transparent)
    );
  }

  @media (max-width: 1180px) {
    .hypillary-instrument {
      width: 560px;
      min-width: 0;
      right: 72px;
    }

    .instrument-body {
      grid-template-columns: minmax(0, 1fr) 154px;
    }

    .hypillary-stage {
      height: 302px;
    }
  }
</style>

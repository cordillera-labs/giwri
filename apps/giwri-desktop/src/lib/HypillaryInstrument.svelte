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

      <div class="channel-callout callout-cpu">
        <span>CPU / ROTATION</span>
        <strong>{percent(projection?.cpu)}</strong>
        <span class="channel-meter" aria-hidden="true"
          ><i style={`width: ${projection?.cpu ?? 0}%`}></i></span
        >
        <small>XY · XZ · YZ</small>
      </div>

      <div class="channel-callout callout-memory">
        <span>MEMORY / ENVELOPE</span>
        <strong>{percent(projection?.memory)}</strong>
        <span class="channel-meter" aria-hidden="true"
          ><i style={`width: ${projection?.memory ?? 0}%`}></i></span
        >
        <small>fixed boundary</small>
      </div>

      <div class="channel-callout callout-network">
        <span>NETWORK / WAVE</span>
        <strong>{percent(projection?.network)}</strong>
        <span class="channel-meter" aria-hidden="true"
          ><i style={`width: ${projection?.network ?? 0}%`}></i></span
        >
        <small>travelling deformation</small>
      </div>

      <div
        class="channel-callout callout-gpu"
        class:unbound={projection?.gpu === null ||
          projection?.gpu === undefined}
      >
        <span>GPU / ZW TWIST</span>
        <strong>{percent(projection?.gpu)}</strong>
        <span class="channel-meter" aria-hidden="true"
          ><i style={`width: ${projection?.gpu ?? 0}%`}></i></span
        >
        <small>{projection?.gpu === null || projection?.gpu === undefined
            ? "channel unbound"
            : "ZW rotation · fibre twist"}</small>
      </div>

      <div class="channel-callout callout-workers unbound">
        <span>WORKERS / FIBERS</span>
        <strong>{projection?.workers ?? "UNBOUND"}</strong>
        <small>runtime source pending</small>
      </div>

      <span class="interaction-register" aria-hidden="true"
        >DRAG ORBIT · WHEEL ZOOM</span
      >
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
      <div class="telemetry-ledger" aria-label="Exact host telemetry facts">
        <span class="ledger-heading">HOST FACTS</span>
        <div class="ledger-row">
          <span>MEM AVAIL</span>
          <strong>{bytes(telemetry?.memory_available_bytes)}</strong>
        </div>
        <div class="ledger-row">
          <span>NET RAW</span>
          <strong
            >{formatByteRate(projection?.networkBytesPerSecond ?? null)}</strong
          >
        </div>
        <div class="ledger-row">
          <span>GPU SOURCE</span>
          <strong>{telemetry?.gpu_source ?? "UNBOUND"}</strong>
        </div>
        <div class="ledger-row">
          <span>WORKERS</span>
          <strong>{projection?.workers ?? "UNBOUND"}</strong>
        </div>
        <div class="ledger-row">
          <span>SAMPLE</span>
          <strong>{telemetry?.sample_interval_ms ?? "—"} ms</strong>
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
    width: min(640px, 58vw);
    min-width: 560px;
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
      color-mix(in srgb, var(--giwri-color-field) 94%, transparent) 72%,
      color-mix(
        in srgb,
        var(--giwri-color-plate) 88%,
        var(--giwri-color-field) 12%
      )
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
  footer {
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
    grid-template-columns: minmax(0, 1fr) 118px;
    gap: 8px;
    align-items: stretch;
  }

  .hypillary-stage {
    position: relative;
    height: 350px;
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

  .zw-axis {
    position: absolute;
    z-index: 2;
    left: 50%;
    top: 50%;
    width: min(52%, 210px);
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
    opacity: 0.32;
  }

  .axis-x {
    width: 58%;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 20%, transparent);
    translate: -50% 0;
  }

  .axis-y {
    height: 58%;
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 16%, transparent);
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
    z-index: 7;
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

  .channel-callout {
    position: absolute;
    z-index: 7;
    width: 118px;
    min-height: 47px;
    padding: 4px 5px 4px 7px;
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 42%, transparent);
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-field) 86%, transparent),
      color-mix(in srgb, var(--giwri-color-field) 38%, transparent) 72%,
      transparent
    );
    pointer-events: none;
    font-family:
      ui-monospace, SFMono-Regular, Menlo, monospace;
  }

  .channel-callout > span:first-child {
    display: block;
    color: var(--giwri-color-inspection);
    font-size: 0.34rem;
    font-weight: 800;
    letter-spacing: 0.1em;
    white-space: nowrap;
  }

  .channel-callout strong {
    display: block;
    margin: 1px 0 2px;
    color: var(--giwri-color-text);
    font-size: 0.72rem;
    font-weight: 750;
    letter-spacing: -0.015em;
  }

  .channel-callout small {
    display: block;
    color: var(--giwri-color-text-muted);
    font-size: 0.31rem;
    line-height: 1.25;
    letter-spacing: 0.055em;
  }

  .channel-callout.unbound strong {
    color: color-mix(
      in srgb,
      var(--giwri-color-authority) 62%,
      var(--giwri-color-text-muted)
    );
  }

  .channel-meter {
    display: block;
    width: 76%;
    height: 2px;
    margin: 2px 0 3px;
    overflow: hidden;
    background: color-mix(
      in srgb,
      var(--giwri-color-inspection) 9%,
      transparent
    );
  }

  .channel-meter i {
    display: block;
    height: 100%;
    max-width: 100%;
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-inspection) 78%, transparent),
      color-mix(in srgb, var(--giwri-color-selected) 72%, transparent)
    );
  }

  .callout-cpu {
    left: 9px;
    top: 33px;
  }

  .callout-cpu::after,
  .callout-network::after {
    content: "";
    position: absolute;
    left: 100%;
    top: 18px;
    width: 26px;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 22%, transparent);
  }

  .callout-gpu {
    right: 9px;
    top: 33px;
    padding-right: 7px;
    border-left: 0;
    border-right: 1px solid
      color-mix(in srgb, var(--giwri-color-historical) 36%, transparent);
    background: linear-gradient(
      270deg,
      color-mix(in srgb, var(--giwri-color-field) 86%, transparent),
      color-mix(in srgb, var(--giwri-color-field) 38%, transparent) 72%,
      transparent
    );
    text-align: right;
  }

  .callout-gpu .channel-meter,
  .callout-workers .channel-meter {
    margin-left: auto;
  }

  .callout-gpu::before,
  .callout-workers::before {
    content: "";
    position: absolute;
    right: 100%;
    top: 18px;
    width: 26px;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-historical) 22%, transparent);
  }

  .callout-memory {
    left: calc(50% + 116px);
    top: 50%;
    width: 116px;
    translate: 0 -50%;
    border-left-color: color-mix(
      in srgb,
      var(--giwri-color-authority) 54%,
      transparent
    );
    background: linear-gradient(
      90deg,
      color-mix(in srgb, var(--giwri-color-field) 90%, transparent),
      transparent
    );
  }

  .callout-memory::before {
    content: "";
    position: absolute;
    right: 100%;
    top: 18px;
    width: 11px;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 48%, transparent);
  }

  .callout-network {
    left: 9px;
    bottom: 31px;
  }

  .callout-workers {
    right: 9px;
    bottom: 31px;
    padding-right: 7px;
    border-left: 0;
    border-right: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 28%, transparent);
    background: linear-gradient(
      270deg,
      color-mix(in srgb, var(--giwri-color-field) 86%, transparent),
      transparent
    );
    text-align: right;
  }

  .interaction-register {
    position: absolute;
    z-index: 7;
    left: 50%;
    bottom: 8px;
    translate: -50% 0;
    color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 48%,
      var(--giwri-color-text-muted)
    );
    font:
      0.32rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.09em;
    pointer-events: none;
  }

  .telemetry-ledger {
    display: grid;
    align-content: start;
    border-left: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 24%, transparent);
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 18%, transparent);
    border-right: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 12%, transparent);
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 10%, transparent);
    background: color-mix(
      in srgb,
      var(--giwri-color-plate) 94%,
      var(--giwri-color-field) 6%
    );
  }

  .ledger-heading {
    padding: 7px 7px 6px 9px;
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 18%, transparent);
    color: var(--giwri-color-authority);
    font:
      0.36rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    font-weight: 800;
    letter-spacing: 0.13em;
  }

  .ledger-row {
    min-width: 0;
    padding: 8px 6px 7px 9px;
    border-bottom: 1px solid
      color-mix(in srgb, var(--giwri-color-text) 7%, transparent);
  }

  .ledger-row span {
    display: block;
    margin-bottom: 2px;
    color: var(--giwri-color-inspection);
    font:
      0.31rem ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    letter-spacing: 0.09em;
  }

  .ledger-row strong {
    display: block;
    overflow-wrap: anywhere;
    color: var(--giwri-color-text-muted);
    font:
      0.43rem/1.35 ui-monospace,
      SFMono-Regular,
      Menlo,
      monospace;
    font-weight: 600;
    letter-spacing: 0.02em;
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

  :global(.profile-host[data-intensity="subdued"]) .channel-callout {
    border-color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 34%,
      transparent
    );
    background: color-mix(
      in srgb,
      var(--giwri-color-field) 94%,
      transparent
    );
  }

  :global(.profile-host[data-intensity="subdued"]) .telemetry-ledger {
    background: transparent;
    border-left-color: color-mix(
      in srgb,
      var(--giwri-color-inspection) 30%,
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

  :global(.profile-host[data-intensity="deranged"]) .telemetry-ledger {
    transform: translateY(7px);
    border-left-color: color-mix(
      in srgb,
      var(--giwri-color-historical) 34%,
      var(--giwri-color-inspection)
    );
  }

  :global(.profile-host[data-intensity="deranged"]) .callout-cpu {
    transform: translate(-4px, 3px);
  }

  :global(.profile-host[data-intensity="deranged"]) .callout-gpu {
    transform: translate(5px, -2px);
  }

  :global(.profile-host[data-intensity="deranged"]) .callout-network {
    transform: translate(-6px, -2px);
  }

  :global(.profile-host[data-intensity="deranged"]) .callout-workers {
    transform: translate(4px, 5px);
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
      width: 610px;
      min-width: 0;
      right: 70px;
    }

    .instrument-body {
      grid-template-columns: minmax(0, 1fr) 110px;
    }

    .hypillary-stage {
      height: 330px;
    }

    .channel-callout {
      width: 108px;
    }

    .callout-memory {
      left: calc(50% + 108px);
      width: 108px;
    }
  }
</style>

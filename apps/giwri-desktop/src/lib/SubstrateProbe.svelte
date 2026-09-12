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
      probe = await bridge.substrateProbe();
      project = await bridge.projectResolutionProbe();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
  });
</script>

<div class="host-instrument">
  <div class="resolution-header">
    <span class="eyebrow">CANONICAL HOST FACT</span>
    <strong
      class:resolved={project?.resolved}
      class:unresolved={project && !project.resolved}
    >
      {project?.resolved
        ? "PROJECT RESOLVED"
        : project
          ? "PROJECT UNRESOLVED"
          : "PROBING"}
    </strong>
  </div>

  {#if error}
    <div class="resolution-state refusal">
      <span class="mark">×</span>
      <div>
        <strong>Host probe failed</strong>
        <p>{error}</p>
      </div>
    </div>
  {:else if project}
    <div class:ok={project.resolved} class="resolution-state">
      <span class="mark"
        >{project.resolved
          ? "◇"
          : project.transport === "tauri"
            ? "!"
            : "·"}</span
      >
      <div>
        {#if project.resolved}
          <strong>Nearest initialized project root</strong>
          <p class="path">{project.root}</p>
          <small
            >Resolved by the same canonical operation used by the CLI.</small
          >
        {:else if project.transport === "tauri"}
          <strong>No implicit project resolved</strong>
          <p>
            {project.message ??
              "The host did not resolve an initialized project from this working directory."}
          </p>
          {#if project.location}<small>location: {project.location}</small>{/if}
        {:else}
          <strong>Host resolution unavailable</strong>
          <p>Browser preview mode cannot make filesystem-resolution claims.</p>
          <small
            >Run under Tauri for an authoritative project-resolution fact.</small
          >
        {/if}
      </div>
    </div>
  {:else}
    <div class="resolution-state loading">
      <span class="mark">·</span>
      <div>
        <strong>Resolving project context</strong>
        <p>Awaiting the host boundary.</p>
      </div>
    </div>
  {/if}

  {#if probe}
    <div class="substrate-strip">
      <span>TRANSPORT <b>{probe.transport}</b></span>
      <span>PROTOCOL <b>{probe.machine_protocol_version ?? "null"}</b></span>
      <span>HOST <b>{probe.host_crate_version}</b></span>
    </div>
  {/if}
</div>

<style>
  /*
   * The central Project / Ritual surface now owns the visible canonical project
   * resolution readout. Host linkage remains a secondary diagnostic that the
   * operator can summon through the surrounding <details>; it must not open
   * itself and become a second apparent authority.
   */
  :global(.resolution-stack > .resolution) {
    display: none;
  }

  :global(.resolution-stack > .host-link) {
    order: -1;
  }

  :global(.resolution-stack > .host-link > summary) {
    color: var(--giwri-color-inspection);
    letter-spacing: 0.16em;
  }

  .host-instrument {
    display: grid;
    gap: 0.65rem;
    color: color-mix(
      in srgb,
      var(--giwri-color-text) 88%,
      var(--giwri-color-text-muted) 12%
    );
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  }

  .resolution-header,
  .substrate-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .eyebrow {
    color: var(--giwri-color-inspection);
    font-size: 0.54rem;
    letter-spacing: 0.18em;
  }

  .resolution-header > strong {
    color: color-mix(
      in srgb,
      var(--giwri-color-text-muted) 72%,
      var(--giwri-color-authority) 28%
    );
    font-size: 0.56rem;
    letter-spacing: 0.13em;
    font-weight: 600;
  }

  .resolution-header > strong.resolved {
    color: var(--giwri-color-selected);
  }

  .resolution-header > strong.unresolved {
    color: var(--giwri-color-authority);
  }

  .resolution-state {
    display: grid;
    grid-template-columns: 2.15rem 1fr;
    gap: 0.8rem;
    align-items: start;
    padding: 0.75rem 0.8rem;
    border: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 28%, transparent);
    background: color-mix(
      in srgb,
      var(--giwri-color-field) 72%,
      transparent
    );
    clip-path: polygon(
      0 0,
      calc(100% - var(--giwri-chamfer-size)) 0,
      100% var(--giwri-chamfer-size),
      100% 100%,
      0 100%
    );
  }

  .resolution-state.ok {
    border-color: color-mix(
      in srgb,
      var(--giwri-color-selected) 38%,
      transparent
    );
    box-shadow: inset 0 0 18px
      color-mix(in srgb, var(--giwri-color-selected) 2.5%, transparent);
  }

  .resolution-state.refusal {
    border-color: color-mix(
      in srgb,
      var(--giwri-color-severe) 42%,
      transparent
    );
  }

  .mark {
    width: 2rem;
    height: 2rem;
    display: grid;
    place-items: center;
    border: 1px solid
      color-mix(in srgb, var(--giwri-color-inspection) 34%, transparent);
    color: var(--giwri-color-inspection);
    transform: rotate(45deg);
    font-size: 1rem;
  }

  .ok .mark {
    color: var(--giwri-color-selected);
    border-color: color-mix(
      in srgb,
      var(--giwri-color-selected) 46%,
      transparent
    );
  }

  .resolution-state > div {
    min-width: 0;
  }

  .resolution-state strong {
    display: block;
    margin-bottom: 0.28rem;
    color: var(--giwri-color-text);
    font-family: Georgia, serif;
    font-size: 0.82rem;
    font-weight: 400;
    letter-spacing: 0.035em;
  }

  .resolution-state p,
  .resolution-state small {
    margin: 0;
    color: color-mix(
      in srgb,
      var(--giwri-color-text-muted) 88%,
      var(--giwri-color-text) 12%
    );
    font-size: 0.58rem;
    line-height: 1.5;
  }

  .resolution-state small {
    display: block;
    margin-top: 0.35rem;
    color: color-mix(
      in srgb,
      var(--giwri-color-text-muted) 86%,
      var(--giwri-color-structure) 14%
    );
  }

  .path {
    color: color-mix(
      in srgb,
      var(--giwri-color-text) 76%,
      var(--giwri-color-inspection) 24%
    ) !important;
    overflow-wrap: anywhere;
  }

  .substrate-strip {
    padding-top: 0.45rem;
    border-top: 1px solid
      color-mix(in srgb, var(--giwri-color-authority) 13%, transparent);
    color: var(--giwri-color-text-muted);
    font-size: 0.48rem;
    letter-spacing: 0.08em;
    flex-wrap: wrap;
  }

  .substrate-strip b {
    color: color-mix(
      in srgb,
      var(--giwri-color-text) 58%,
      var(--giwri-color-text-muted) 42%
    );
    font-weight: 500;
  }
</style>
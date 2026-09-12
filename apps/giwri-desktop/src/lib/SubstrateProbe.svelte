<script lang="ts">
  import { onMount } from "svelte";
  import { selectHostBridge } from "./host/bridge";
  import type { ProjectResolutionProbe, SubstrateProbe } from "./host/bridge";

  let probe: SubstrateProbe | undefined = $state(undefined);
  let project: ProjectResolutionProbe | undefined = $state(undefined);
  let error: string | undefined = $state(undefined);
  let root: HTMLDivElement | undefined = $state(undefined);

  onMount(async () => {
    root?.closest("details")?.setAttribute("open", "");

    try {
      const bridge = selectHostBridge();
      probe = await bridge.substrateProbe();
      project = await bridge.projectResolutionProbe();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
  });
</script>

<div class="host-instrument" bind:this={root}>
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
   * The startup composition previously carried a switchable visual fixture for
   * project resolution alongside this canonical host fact. Hide that competing
   * simulator while the project-selection control itself is being migrated to
   * host-backed state. There must be only one apparent authority for project
   * resolution on the screen.
   */
  :global(.resolution-stack > .resolution) {
    display: none;
  }

  :global(.resolution-stack > .host-link) {
    order: -1;
  }

  :global(.resolution-stack > .host-link > summary) {
    color: #65d9df;
    letter-spacing: 0.16em;
  }

  .host-instrument {
    display: grid;
    gap: 0.65rem;
    color: #d8d6ca;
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
    color: #65d9df;
    font-size: 0.54rem;
    letter-spacing: 0.18em;
  }

  .resolution-header > strong {
    color: #9a9382;
    font-size: 0.56rem;
    letter-spacing: 0.13em;
    font-weight: 600;
  }

  .resolution-header > strong.resolved {
    color: #b4f04a;
  }

  .resolution-header > strong.unresolved {
    color: #d5b86b;
  }

  .resolution-state {
    display: grid;
    grid-template-columns: 2.15rem 1fr;
    gap: 0.8rem;
    align-items: start;
    padding: 0.75rem 0.8rem;
    border: 1px solid rgba(213, 184, 107, 0.28);
    background: rgba(5, 8, 10, 0.72);
    clip-path: polygon(0 0, calc(100% - 10px) 0, 100% 10px, 100% 100%, 0 100%);
  }

  .resolution-state.ok {
    border-color: rgba(180, 240, 74, 0.38);
    box-shadow: inset 0 0 18px rgba(180, 240, 74, 0.025);
  }

  .resolution-state.refusal {
    border-color: rgba(213, 184, 107, 0.42);
  }

  .mark {
    width: 2rem;
    height: 2rem;
    display: grid;
    place-items: center;
    border: 1px solid rgba(101, 217, 223, 0.34);
    color: #65d9df;
    transform: rotate(45deg);
    font-size: 1rem;
  }

  .ok .mark {
    color: #b4f04a;
    border-color: rgba(180, 240, 74, 0.46);
  }

  .resolution-state > div {
    min-width: 0;
  }

  .resolution-state strong {
    display: block;
    margin-bottom: 0.28rem;
    color: #e9e3d0;
    font-family: Georgia, serif;
    font-size: 0.82rem;
    font-weight: 400;
    letter-spacing: 0.035em;
  }

  .resolution-state p,
  .resolution-state small {
    margin: 0;
    color: #8e9792;
    font-size: 0.58rem;
    line-height: 1.5;
  }

  .resolution-state small {
    display: block;
    margin-top: 0.35rem;
    color: #68736e;
  }

  .path {
    color: #b7c2bd !important;
    overflow-wrap: anywhere;
  }

  .substrate-strip {
    padding-top: 0.45rem;
    border-top: 1px solid rgba(213, 184, 107, 0.13);
    color: #6e7773;
    font-size: 0.48rem;
    letter-spacing: 0.08em;
    flex-wrap: wrap;
  }

  .substrate-strip b {
    color: #9aa6a0;
    font-weight: 500;
  }
</style>

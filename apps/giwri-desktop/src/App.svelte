<script lang="ts">
  import SubstrateProbe from "./lib/SubstrateProbe.svelte";

  type ViewMode = "realized" | "schema" | "empirical";

  const nodes = [
    { id: "prepare", label: "prepare", x: 120, y: 250, state: "resolved" },
    { id: "expand", label: "expand", x: 330, y: 145, state: "resolved" },
    { id: "gather", label: "gather", x: 330, y: 350, state: "resolved" },
    { id: "vigil", label: "vigil", x: 570, y: 250, state: "pending" },
    { id: "publish", label: "publish", x: 795, y: 250, state: "blocked" },
  ] as const;

  let mode: ViewMode = $state("realized");
  let selectedNode = $state("vigil");
  let legendVisible = $state(false);
  let inspectorExpanded = $state(false);

  const selected = $derived(nodes.find((node) => node.id === selectedNode) ?? nodes[0]);
</script>

<svelte:head>
  <title>GIWRI Desktop — Ritual Viewer</title>
</svelte:head>

<main class="workstation">
  <div class="ambient-grid" aria-hidden="true"></div>
  <div class="ward ward-a" aria-hidden="true"></div>
  <div class="ward ward-b" aria-hidden="true"></div>

  <header class="identity-anchor instrument">
    <span class="eyebrow">PROJECT / RITUAL</span>
    <strong>DESKTOP UI DESIGN FIXTURE</strong>
    <span class="machine">ritual://fixture/conjured-workstation</span>
  </header>

  <section class="mode-anchor instrument" aria-label="Ritual view mode">
    <span class="eyebrow">PROJECTION</span>
    <div class="mode-switch">
      {#each ["realized", "schema", "empirical"] as candidate}
        <button
          class:active={mode === candidate}
          type="button"
          onclick={() => (mode = candidate as ViewMode)}
        >
          {candidate}
        </button>
      {/each}
    </div>
  </section>

  <section class="ritual-field" aria-label="Ritual graph design fixture">
    <svg class="graph" viewBox="0 0 960 560" role="img" aria-label="Fixture Ritual graph">
      <defs>
        <filter id="soft-glow" x="-40%" y="-40%" width="180%" height="180%">
          <feGaussianBlur stdDeviation="4" result="blur" />
          <feMerge><feMergeNode in="blur" /><feMergeNode in="SourceGraphic" /></feMerge>
        </filter>
        <pattern id="micro-grid" width="32" height="32" patternUnits="userSpaceOnUse">
          <path d="M32 0H0V32" fill="none" stroke="currentColor" stroke-opacity=".075" />
        </pattern>
      </defs>

      <rect width="960" height="560" fill="url(#micro-grid)" class="micro-grid" />
      <path class="scaffold" d="M80 92H880M80 468H880M180 60V500M480 38V522M780 60V500" />
      <circle class="scaffold ring" cx="480" cy="280" r="214" />
      <circle class="scaffold ring" cx="480" cy="280" r="154" />

      {#if mode === "schema"}
        <g class="schema-geometry">
          <path d="M86 115H286V445H86Z" />
          <path d="M300 90H515V470H300Z" />
          <path d="M532 115H872V445H532Z" />
          <text x="104" y="137">RANK 0</text>
          <text x="318" y="112">RANK 1</text>
          <text x="550" y="137">VIGIL JURISDICTION</text>
        </g>
      {/if}

      {#if mode === "empirical"}
        <g class="empirical-geometry">
          <circle cx="330" cy="145" r="64" />
          <circle cx="330" cy="350" r="48" />
          <path d="M330 80V414M260 145H404M278 350H382" />
          <text x="266" y="72">FIXTURE ORNAMENT ONLY</text>
        </g>
      {/if}

      <g class="edges">
        <path class="data" d="M198 250C250 250 262 145 304 145" />
        <path class="data" d="M198 250C250 250 262 350 304 350" />
        <path class="control" d="M386 145C452 145 478 226 544 246" />
        <path class="control" d="M386 350C452 350 478 276 544 255" />
        <path class="control" d="M626 250H769" />
        <path class="revenance" d="M354 376C472 476 650 438 794 296" />
      </g>

      {#each nodes as node}
        <g
          class:selected={selectedNode === node.id}
          class:pending={node.state === "pending"}
          class:blocked={node.state === "blocked"}
          class="node"
          role="button"
          tabindex="0"
          aria-label={`Select ${node.label} fixture node`}
          onclick={() => (selectedNode = node.id)}
          onkeydown={(event) => {
            if (event.key === "Enter" || event.key === " ") selectedNode = node.id;
          }}
        >
          {#if selectedNode === node.id}
            <rect class="outer-contour" x={node.x - 49} y={node.y - 36} width="98" height="72" rx="0" />
          {/if}
          <path
            class="node-plate"
            d={`M${node.x - 42} ${node.y - 28}H${node.x + 29}L${node.x + 42} ${node.y - 15}V${node.y + 28}H${node.x - 42}Z`}
          />
          <text class="node-label" x={node.x} y={node.y + 4}>{node.label}</text>
          <circle class="state-mark" cx={node.x - 32} cy={node.y - 18} r="3" />
        </g>
      {/each}
    </svg>

    <div
      class="local-inspector instrument"
      class:expanded={inspectorExpanded}
      style={`--node-x: ${selected.x / 9.6}%; --node-y: ${selected.y / 5.6}%;`}
    >
      <div class="inspector-registration" aria-hidden="true"></div>
      <div class="instrument-heading">
        <span class="eyebrow">SELECTED / {selected.state}</span>
        <button type="button" onclick={() => (inspectorExpanded = !inspectorExpanded)}>
          {inspectorExpanded ? "COLLAPSE" : "INSPECT"}
        </button>
      </div>
      <strong>{selected.label}</strong>
      <p>
        Design fixture only. No execution record or analytical metric is implied by this surface.
      </p>
      {#if inspectorExpanded}
        <nav class="inspection-tabs" aria-label="Inspection views">
          <button type="button">WHY</button>
          <button type="button">VALUES</button>
          <button type="button">HISTORY</button>
        </nav>
        <div class="empty-readout">
          <span>NO AUTHORITATIVE RECORD ATTACHED</span>
          <small>Host integration will replace this fixture with structured GIWRI state.</small>
        </div>
      {/if}
    </div>
  </section>

  <button
    type="button"
    class="legend-seal"
    class:active={legendVisible}
    aria-expanded={legendVisible}
    onclick={() => (legendVisible = !legendVisible)}
  >
    <span>◇</span>
    KEY
  </button>

  {#if legendVisible}
    <aside class="legend instrument">
      <div class="instrument-heading">
        <span class="eyebrow">RITUAL KEY / {mode}</span>
        <button type="button" onclick={() => (legendVisible = false)}>DISMISS</button>
      </div>
      <div><i class="sample cyan"></i><span>immutable dataflow</span></div>
      <div><i class="sample gold dashed"></i><span>control traversal</span></div>
      <div><i class="sample violet"></i><span>reuse / revenance relation</span></div>
      <div><i class="sample green box"></i><span>current selection</span></div>
      <p>Fixture graph demonstrates rendering grammar only.</p>
    </aside>
  {/if}

  <aside class="schema-lens instrument">
    <span class="eyebrow">LENS / STRUCTURE</span>
    <strong>{mode === "schema" ? "SCHEMA PROJECTION ACTIVE" : "LATENT"}</strong>
    <span>{mode === "schema" ? "rank + jurisdiction geometry" : "summon via Schema mode"}</span>
  </aside>

  <aside class="attention-rail">
    <span class="status-gem"></span>
    <strong>DESIGN FIXTURE</strong>
    <span>semantic state intentionally withheld</span>
  </aside>

  <details class="host-link instrument">
    <summary>HOST LINKAGE</summary>
    <SubstrateProbe />
  </details>
</main>

<style>
  :global(*) { box-sizing: border-box; }
  :global(html) { background: #050709; }
  :global(body) { margin: 0; min-width: 960px; min-height: 100vh; background: #050709; }
  :global(button) { font: inherit; }

  .workstation {
    --ink: #e8e2cf;
    --muted: #777d7a;
    --field: #050709;
    --plate: rgba(13, 16, 18, 0.94);
    --green: #b4f04a;
    --violet: #aa7cff;
    --gold: #d5b86b;
    --cyan: #65d9df;
    position: relative;
    min-height: 100vh;
    overflow: hidden;
    color: var(--ink);
    background:
      radial-gradient(circle at 48% 47%, rgba(91, 49, 122, 0.09), transparent 34%),
      radial-gradient(circle at 72% 61%, rgba(53, 123, 102, 0.055), transparent 28%),
      var(--field);
    font-family: "Arial Narrow", "Roboto Condensed", system-ui, sans-serif;
    letter-spacing: 0.045em;
  }

  .ambient-grid {
    position: absolute;
    inset: 0;
    opacity: 0.18;
    background-image:
      linear-gradient(rgba(232, 226, 207, 0.035) 1px, transparent 1px),
      linear-gradient(90deg, rgba(232, 226, 207, 0.035) 1px, transparent 1px);
    background-size: 80px 80px;
    mask-image: radial-gradient(circle at center, black 10%, transparent 78%);
    pointer-events: none;
  }

  .ward {
    position: absolute;
    width: 320px;
    aspect-ratio: 1;
    border: 1px solid rgba(213, 184, 107, 0.08);
    transform: rotate(45deg);
    pointer-events: none;
  }
  .ward-a { left: 19%; top: 25%; }
  .ward-b { right: 12%; bottom: -10%; width: 430px; border-color: rgba(170, 124, 255, 0.06); }

  .instrument {
    background: linear-gradient(135deg, rgba(18, 21, 23, 0.96), rgba(7, 9, 10, 0.92));
    border: 1px solid rgba(213, 184, 107, 0.44);
    box-shadow: inset 0 0 0 1px rgba(232, 226, 207, 0.025), 0 14px 34px rgba(0, 0, 0, 0.28);
    clip-path: polygon(0 0, calc(100% - 15px) 0, 100% 15px, 100% 100%, 0 100%);
  }

  .eyebrow {
    color: var(--gold);
    font-size: 0.62rem;
    letter-spacing: 0.22em;
    text-transform: uppercase;
  }

  .machine {
    color: var(--muted);
    font: 0.62rem ui-monospace, SFMono-Regular, Menlo, monospace;
    letter-spacing: 0.06em;
  }

  .identity-anchor {
    position: absolute;
    z-index: 10;
    top: 24px;
    left: 28px;
    width: min(330px, 30vw);
    padding: 13px 16px 12px;
    display: grid;
    gap: 4px;
  }
  .identity-anchor strong { font-size: 0.88rem; letter-spacing: 0.08em; }

  .mode-anchor {
    position: absolute;
    z-index: 10;
    top: 24px;
    right: 28px;
    padding: 10px 12px 11px;
    min-width: 300px;
  }
  .mode-switch { display: flex; gap: 5px; margin-top: 7px; }
  .mode-switch button,
  .instrument-heading button,
  .inspection-tabs button {
    border: 1px solid rgba(232, 226, 207, 0.18);
    background: transparent;
    color: #8c918e;
    padding: 5px 9px;
    font-size: 0.62rem;
    text-transform: uppercase;
    letter-spacing: 0.13em;
    cursor: pointer;
  }
  .mode-switch button.active {
    color: var(--green);
    border-color: rgba(180, 240, 74, 0.58);
    box-shadow: inset 0 -1px var(--green);
  }

  .ritual-field {
    position: absolute;
    inset: 9vh 7vw 10vh 7vw;
    min-height: 580px;
  }

  .graph { width: 100%; height: 100%; overflow: visible; color: var(--ink); }
  .micro-grid { color: var(--gold); }
  .scaffold {
    fill: none;
    stroke: rgba(213, 184, 107, 0.1);
    stroke-width: 1;
    stroke-dasharray: 2 12;
  }
  .scaffold.ring { stroke: rgba(170, 124, 255, 0.085); stroke-dasharray: 1 16; }

  .schema-geometry path {
    fill: rgba(213, 184, 107, 0.018);
    stroke: rgba(213, 184, 107, 0.3);
    stroke-width: 1;
    stroke-dasharray: 5 9;
  }
  .schema-geometry text,
  .empirical-geometry text {
    fill: rgba(213, 184, 107, 0.6);
    font: 11px ui-monospace, monospace;
    letter-spacing: 2px;
  }
  .empirical-geometry circle,
  .empirical-geometry path {
    fill: none;
    stroke: rgba(170, 124, 255, 0.34);
    stroke-width: 1;
    stroke-dasharray: 2 7;
  }

  .edges path { fill: none; stroke-width: 2; }
  .edges .data { stroke: rgba(101, 217, 223, 0.68); }
  .edges .control { stroke: rgba(213, 184, 107, 0.78); stroke-dasharray: 8 7; }
  .edges .revenance { stroke: rgba(170, 124, 255, 0.52); stroke-dasharray: 2 8; }

  .node { cursor: pointer; outline: none; }
  .node-plate {
    fill: #0d1113;
    stroke: rgba(232, 226, 207, 0.52);
    stroke-width: 1.3;
  }
  .node:hover .node-plate,
  .node:focus-visible .node-plate { stroke: var(--cyan); }
  .node-label {
    fill: var(--ink);
    font: 12px ui-monospace, SFMono-Regular, monospace;
    text-anchor: middle;
    letter-spacing: 1px;
  }
  .state-mark { fill: var(--cyan); }
  .node.pending .node-plate { stroke: var(--gold); stroke-width: 2; }
  .node.pending .state-mark { fill: var(--gold); filter: url(#soft-glow); }
  .node.blocked .state-mark { fill: #9b625d; }
  .outer-contour {
    fill: none;
    stroke: var(--green);
    stroke-width: 1.5;
    filter: url(#soft-glow);
  }

  .local-inspector {
    position: absolute;
    z-index: 12;
    left: clamp(48%, calc(var(--node-x) + 4%), 71%);
    top: clamp(22%, calc(var(--node-y) - 5%), 62%);
    width: 258px;
    padding: 12px 14px;
    border-color: rgba(180, 240, 74, 0.4);
    transition: width 160ms ease;
  }
  .local-inspector.expanded { width: 370px; }
  .local-inspector strong { display: block; margin-top: 6px; font: 1rem ui-monospace, monospace; }
  .local-inspector p { margin: 8px 0 0; color: #979d98; font-size: 0.72rem; line-height: 1.45; letter-spacing: 0.03em; }
  .inspector-registration {
    position: absolute;
    left: -38px;
    top: 29px;
    width: 38px;
    border-top: 1px solid rgba(180, 240, 74, 0.48);
  }
  .instrument-heading { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
  .inspection-tabs { display: flex; gap: 4px; margin-top: 13px; }
  .empty-readout {
    display: grid;
    gap: 5px;
    margin-top: 8px;
    padding: 10px;
    border-left: 2px solid rgba(101, 217, 223, 0.4);
    background: rgba(101, 217, 223, 0.03);
    color: var(--cyan);
    font: 0.66rem ui-monospace, monospace;
  }
  .empty-readout small { color: #777f7b; line-height: 1.4; }

  .legend-seal {
    position: absolute;
    z-index: 15;
    right: 28px;
    top: 46%;
    display: grid;
    gap: 4px;
    justify-items: center;
    min-width: 46px;
    padding: 8px 7px;
    color: var(--gold);
    border: 1px solid rgba(213, 184, 107, 0.4);
    background: rgba(7, 9, 10, 0.9);
    font-size: 0.56rem;
    letter-spacing: 0.18em;
    cursor: pointer;
  }
  .legend-seal span { font-size: 1.2rem; }
  .legend-seal.active { border-color: var(--green); color: var(--green); }

  .legend {
    position: absolute;
    z-index: 20;
    right: 86px;
    top: 34%;
    width: 275px;
    padding: 14px;
  }
  .legend > div:not(.instrument-heading) { display: flex; align-items: center; gap: 10px; margin-top: 10px; color: #a5aaa6; font-size: 0.7rem; }
  .legend p { color: #646b68; font-size: 0.64rem; line-height: 1.4; margin: 12px 0 0; }
  .sample { display: block; width: 34px; border-top: 2px solid; }
  .sample.cyan { color: var(--cyan); }
  .sample.gold { color: var(--gold); }
  .sample.violet { color: var(--violet); }
  .sample.green { color: var(--green); }
  .sample.dashed { border-top-style: dashed; }
  .sample.box { height: 12px; border: 1px solid; }

  .schema-lens {
    position: absolute;
    z-index: 10;
    left: 28px;
    bottom: 58px;
    width: 250px;
    padding: 10px 13px;
    display: grid;
    gap: 4px;
  }
  .schema-lens strong { font-size: 0.7rem; color: var(--violet); }
  .schema-lens > span:last-child { color: #6f7773; font: 0.62rem ui-monospace, monospace; }

  .attention-rail {
    position: absolute;
    z-index: 10;
    bottom: 22px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 10px;
    color: #777e79;
    font: 0.6rem ui-monospace, monospace;
    letter-spacing: 0.08em;
  }
  .attention-rail strong { color: var(--gold); font-weight: 500; }
  .status-gem { width: 7px; height: 7px; transform: rotate(45deg); border: 1px solid var(--gold); }

  .host-link {
    position: absolute;
    z-index: 18;
    right: 28px;
    bottom: 22px;
    width: 230px;
    color: #747b77;
    font: 0.58rem ui-monospace, monospace;
  }
  .host-link summary { cursor: pointer; padding: 8px 10px; color: #8b928d; letter-spacing: 0.13em; }
  .host-link :global(.substrate-probe) { border: 0; border-top: 1px solid rgba(213, 184, 107, 0.2); }

  @media (max-width: 1100px) {
    .identity-anchor { width: 270px; }
    .mode-anchor { min-width: 270px; }
    .ritual-field { inset-inline: 3vw; }
    .schema-lens { display: none; }
  }

  @media (prefers-reduced-motion: reduce) {
    .local-inspector { transition: none; }
  }
</style>

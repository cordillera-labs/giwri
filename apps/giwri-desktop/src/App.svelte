<script lang="ts">
  import { onMount } from "svelte";
  import SubstrateProbe from "./lib/SubstrateProbe.svelte";
  import { selectHostBridge } from "./lib/host/bridge";
  import type {
    ProjectResolutionProbe,
    RitualCatalogEntry,
    RitualCatalogProbe,
  } from "./lib/host/bridge";

  type Surface = "select" | "viewer";
  type ViewMode = "realized" | "schema" | "empirical";

  const nodes = [
    { id: "prepare", label: "prepare", x: 120, y: 250, state: "resolved" },
    { id: "expand", label: "expand", x: 330, y: 145, state: "resolved" },
    { id: "gather", label: "gather", x: 330, y: 350, state: "resolved" },
    { id: "vigil", label: "vigil", x: 570, y: 250, state: "pending" },
    { id: "publish", label: "publish", x: 795, y: 250, state: "blocked" },
  ] as const;

  let surface: Surface = $state("select");
  let projectResolution: ProjectResolutionProbe | undefined = $state(undefined);
  let projectResolutionError: string | undefined = $state(undefined);
  let ritualCatalog: RitualCatalogProbe | undefined = $state(undefined);
  let ritualCatalogError: string | undefined = $state(undefined);
  let selectedRitualAlias: string | undefined = $state(undefined);
  let mode: ViewMode = $state("realized");
  let selectedNode = $state("vigil");
  let legendVisible = $state(false);
  let inspectorExpanded = $state(false);

  const selected = $derived(nodes.find((node) => node.id === selectedNode) ?? nodes[0]);
  const projectResolved = $derived(projectResolution?.resolved === true);
  const selectedRitual = $derived(
    ritualCatalog?.rituals.find((ritual) => ritual.alias === selectedRitualAlias),
  );
  const ritualReady = $derived(projectResolved && selectedRitual !== undefined);

  onMount(async () => {
    const host = selectHostBridge();
    try {
      projectResolution = await host.projectResolutionProbe();
      if (projectResolution.resolved) {
        ritualCatalog = await host.ritualCatalogProbe();
      }
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      if (projectResolution?.resolved) {
        ritualCatalogError = message;
      } else {
        projectResolutionError = message;
      }
    }
  });

  function chooseRitual(ritual: RitualCatalogEntry) {
    if (!projectResolved) return;
    selectedRitualAlias = ritual.alias;
  }

  function enterViewer() {
    if (!ritualReady) return;
    surface = "viewer";
  }
</script>

<svelte:head>
  <title>GIWRI Desktop</title>
</svelte:head>

<main class="workstation" class:selection-surface={surface === "select"}>
  <div class="ambient-grid" aria-hidden="true"></div>
  <div class="orbit orbit-a" aria-hidden="true"></div>
  <div class="orbit orbit-b" aria-hidden="true"></div>
  <div class="axis-mark axis-top" aria-hidden="true">◇</div>
  <div class="axis-mark axis-bottom" aria-hidden="true">◇</div>

  {#if surface === "select"}
    <header class="brand-anchor instrument">
      <span class="sigil" aria-hidden="true">△</span>
      <div>
        <strong>GIWRI</strong>
        <span class="machine">DREAMED ORDER NODE / DESKTOP DESIGN FIXTURE</span>
      </div>
    </header>

    <nav class="navigation instrument" aria-label="Startup navigation">
      <span class="eyebrow">NAVIGATION</span>
      <button class="nav-row active" type="button"><span>▣</span>PROJECTS<i>›</i></button>
      <button class="nav-row" type="button" disabled><span>◇</span>RITUALS<i>›</i></button>
      <button class="nav-row" type="button" disabled><span>◌</span>VIGILS<i>›</i></button>
      <button class="nav-row" type="button" disabled><span>◷</span>HISTORY<i>›</i></button>
      <div class="nav-note">SAME TOOLS.<br />DEEPER WORLDS.</div>
    </nav>

    <section class="selection-field" aria-labelledby="selection-title">
      <div class="selection-sigil" aria-hidden="true">
        <span class="triangle">△</span>
        <span class="core">◇</span>
      </div>
      <span class="eyebrow center">PROJECT / RITUAL RESOLUTION</span>
      <h1 id="selection-title">Open a project and a Ritual</h1>
      <p class="lede">
        Resolve an initialized GIWRI project, then choose one of its tracked Rituals before entering the workstation.
      </p>
      <span class="fixture-disclaimer">HOST PROJECT RESOLUTION · PROJECT-AUTHORED RITUAL BINDINGS</span>

      <div class="choice-row">
        <div
          class="choice project project-readout"
          class:chosen={projectResolved}
          class:locked={!projectResolved}
          aria-label="Canonical host project resolution"
        >
          <span class="choice-icon">▱</span>
          <span class="choice-copy">
            <small>
              {projectResolutionError
                ? "HOST PROBE FAILED"
                : projectResolved
                  ? "HOST RESOLVED"
                  : projectResolution
                    ? projectResolution.transport === "tauri"
                      ? "PROJECT REQUIRED"
                      : "HOST RESOLUTION UNAVAILABLE"
                    : "HOST RESOLUTION"}
            </small>
            <strong>
              {projectResolutionError
                ? "Project resolution failed"
                : projectResolved
                  ? "Project resolved"
                  : projectResolution?.transport === "tauri"
                    ? "No enclosing project"
                    : projectResolution
                      ? "Run under Tauri"
                      : "Reading project root"}
            </strong>
            <span class="project-detail">
              {projectResolutionError ??
                projectResolution?.root ??
                projectResolution?.message ??
                "canonical implicit resolution"}
            </span>
          </span>
          <b>{projectResolved ? "◇" : "·"}</b>
        </div>

        <div
          class="choice ritual ritual-readout"
          class:chosen={ritualReady}
          class:locked={!projectResolved || !ritualCatalog?.available}
          aria-label="Selected tracked Ritual"
        >
          <span class="choice-icon">◇</span>
          <span class="choice-copy">
            <small>
              {ritualCatalogError
                ? "RITUAL CATALOG FAILED"
                : selectedRitual
                  ? "TRACKED RITUAL SELECTED"
                  : ritualCatalog?.available
                    ? ritualCatalog.rituals.length > 0
                      ? "SELECT FROM CATALOG"
                      : "NO TRACKED RITUALS"
                    : projectResolved
                      ? "READING RITUAL CATALOG"
                      : "PROJECT REQUIRED"}
            </small>
            <strong>{selectedRitual?.alias ?? "Choose Ritual"}</strong>
            <span class="project-detail">
              {ritualCatalogError ??
                selectedRitual?.path ??
                ritualCatalog?.message ??
                (ritualCatalog?.available && ritualCatalog.rituals.length === 0
                  ? "No [ritual.<alias>] bindings are authored in giwri.toml"
                  : "tracked project binding")}
            </span>
          </span>
          <b>{ritualReady ? "◇" : "·"}</b>
        </div>
      </div>

      <button class="enter-workstation" type="button" disabled={!ritualReady} onclick={enterViewer}>
        <span>ENTER RITUAL VIEWER</span>
        <small>{ritualReady ? "HOST PROJECT + TRACKED RITUAL READY" : "RESOLVE PROJECT + SELECT TRACKED RITUAL"}</small>
      </button>
    </section>

    <aside class="resolution-stack">
      <section class="ritual-availability instrument">
        <div class="instrument-heading">
          <span class="eyebrow">TRACKED RITUALS</span>
          <strong class:ok={ritualReady}>
            {ritualReady
              ? "READY"
              : ritualCatalog?.available
                ? ritualCatalog.rituals.length > 0
                  ? "SELECT"
                  : "EMPTY"
                : projectResolved
                  ? "READING"
                  : "LOCKED"}
          </strong>
        </div>
        <div class="readout-row">
          <span>PROJECT</span>
          <b class:good={projectResolved}>{projectResolved ? (ritualCatalog?.project_name ?? "host resolved") : "required"}</b>
        </div>
        {#if ritualCatalogError}
          <p>{ritualCatalogError}</p>
        {:else if ritualCatalog?.available && ritualCatalog.rituals.length > 0}
          <div class="ritual-catalog" aria-label="Tracked Ritual catalog">
            {#each ritualCatalog.rituals as ritual}
              <button
                type="button"
                class:selected={ritual.alias === selectedRitualAlias}
                onclick={() => chooseRitual(ritual)}
              >
                <span>{ritual.alias}</span>
                <small>{ritual.path}</small>
                <b>{ritual.alias === selectedRitualAlias ? "◇" : "›"}</b>
              </button>
            {/each}
          </div>
        {:else if ritualCatalog?.available}
          <div class="empty-catalog">
            <strong>NO TRACKED RITUALS</strong>
            <span>The resolved project authors no [ritual.&lt;alias&gt;] bindings.</span>
          </div>
        {:else}
          <p>{ritualCatalog?.message ?? "Tracked Ritual bindings become available after canonical project resolution."}</p>
        {/if}
        <p>Only bindings authored in the resolved project's giwri.toml appear here. The desktop does not scan for arbitrary Ritual files.</p>
      </section>

      <details class="host-link instrument">
        <summary>HOST LINKAGE</summary>
        <SubstrateProbe />
      </details>
    </aside>

    <aside class="selection-footnote instrument">
      <span class="eyebrow">RESOLUTION LAW</span>
      <p><strong>Implicit:</strong> nearest initialized ancestor wins.</p>
      <p><strong>Explicit:</strong> verify the named directory itself.</p>
      <p>Nothing is founded implicitly.</p>
    </aside>
  {:else}
    <header class="identity-anchor instrument">
      <button class="back-seal" type="button" onclick={() => (surface = "select")}>‹</button>
      <div>
        <span class="eyebrow">PROJECT / RITUAL</span>
        <strong>{selectedRitual?.alias ?? "DESKTOP UI DESIGN FIXTURE"}</strong>
        <span class="machine">{selectedRitual?.path ?? "ritual://fixture/conjured-workstation"}</span>
      </div>
    </header>

    <section class="mode-anchor instrument" aria-label="Ritual view mode">
      <span class="eyebrow">PROJECTION</span>
      <div class="mode-switch">
        {#each ["realized", "schema", "empirical"] as candidate}
          <button class:active={mode === candidate} type="button" onclick={() => (mode = candidate as ViewMode)}>
            {candidate}
          </button>
        {/each}
      </div>
    </section>

    <section class="ritual-field" aria-label="Ritual graph design fixture">
      <svg class="graph" viewBox="0 0 960 560" role="img" aria-label="Fixture Ritual graph">
        <defs>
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
            {#if selectedNode === node.id}<rect class="outer-contour" x={node.x - 49} y={node.y - 36} width="98" height="72" />{/if}
            <path class="node-plate" d={`M${node.x - 42} ${node.y - 28}H${node.x + 29}L${node.x + 42} ${node.y - 15}V${node.y + 28}H${node.x - 42}Z`} />
            <text class="node-label" x={node.x} y={node.y + 4}>{node.label}</text>
            <circle class="state-mark" cx={node.x - 32} cy={node.y - 18} r="3" />
          </g>
        {/each}
      </svg>

      <div class="local-inspector instrument" class:expanded={inspectorExpanded} style={`--node-x: ${selected.x / 9.6}%; --node-y: ${selected.y / 5.6}%;`}>
        <div class="instrument-heading">
          <span class="eyebrow">SELECTED / {selected.state}</span>
          <button type="button" onclick={() => (inspectorExpanded = !inspectorExpanded)}>{inspectorExpanded ? "COLLAPSE" : "INSPECT"}</button>
        </div>
        <strong>{selected.label}</strong>
        <p>Design fixture only. No execution record or analytical metric is implied by this surface.</p>
        {#if inspectorExpanded}
          <nav class="inspection-tabs" aria-label="Inspection views">
            <button type="button">WHY</button><button type="button">VALUES</button><button type="button">HISTORY</button>
          </nav>
          <div class="empty-readout"><span>NO AUTHORITATIVE RECORD ATTACHED</span><small>Host integration will replace this fixture with structured GIWRI state.</small></div>
        {/if}
      </div>
    </section>

    <button type="button" class="legend-seal" class:active={legendVisible} aria-expanded={legendVisible} onclick={() => (legendVisible = !legendVisible)}><span>◇</span>KEY</button>
    {#if legendVisible}
      <aside class="legend instrument">
        <div class="instrument-heading"><span class="eyebrow">RITUAL KEY / {mode}</span><button type="button" onclick={() => (legendVisible = false)}>DISMISS</button></div>
        <div><i class="sample cyan"></i><span>immutable dataflow</span></div>
        <div><i class="sample gold dashed"></i><span>control traversal</span></div>
        <div><i class="sample violet"></i><span>reuse / revenance relation</span></div>
        <div><i class="sample green box"></i><span>current selection</span></div>
        <p>Fixture graph demonstrates rendering grammar only.</p>
      </aside>
    {/if}

    <aside class="schema-lens instrument"><span class="eyebrow">LENS / STRUCTURE</span><strong>{mode === "schema" ? "SCHEMA PROJECTION ACTIVE" : "LATENT"}</strong><span>{mode === "schema" ? "rank + jurisdiction geometry" : "summon via Schema mode"}</span></aside>
    <aside class="attention-rail"><span class="status-gem"></span><strong>DESIGN FIXTURE</strong><span>semantic state intentionally withheld</span></aside>
  {/if}
</main>

<style>
  :global(*) { box-sizing: border-box; }
  :global(html) { background: #050709; }
  :global(body) { margin: 0; min-width: 980px; min-height: 100vh; background: #050709; }
  :global(button) { font: inherit; }

  .workstation {
    --ink: #e9e3d0;
    --muted: #77807c;
    --field: #050709;
    --plate: rgba(12, 15, 17, .96);
    --green: #b4f04a;
    --violet: #aa7cff;
    --gold: #d5b86b;
    --cyan: #65d9df;
    --refusal: #ff5f68;
    position: relative;
    min-height: 100vh;
    overflow: hidden;
    color: var(--ink);
    background:
      radial-gradient(circle at 50% 46%, rgba(91, 49, 122, .09), transparent 31%),
      radial-gradient(circle at 54% 50%, rgba(53, 123, 102, .055), transparent 25%),
      var(--field);
    font-family: "Arial Narrow", "Roboto Condensed", system-ui, sans-serif;
    letter-spacing: .045em;
  }
  .ambient-grid { position:absolute; inset:0; opacity:.22; pointer-events:none; background-image:linear-gradient(rgba(232,226,207,.035) 1px,transparent 1px),linear-gradient(90deg,rgba(232,226,207,.035) 1px,transparent 1px); background-size:64px 64px; mask-image:radial-gradient(circle at center,black 15%,transparent 88%); }
  .orbit { position:absolute; left:50%; top:50%; translate:-50% -50%; width:min(72vw,930px); aspect-ratio:1; border:1px solid rgba(213,184,107,.13); border-radius:50%; pointer-events:none; }
  .orbit::before,.orbit::after { content:""; position:absolute; inset:13%; border:1px solid rgba(170,124,255,.12); border-radius:50%; transform:rotate(23deg) scaleY(.64); }
  .orbit::after { inset:25%; border-color:rgba(101,217,223,.09); transform:rotate(-31deg) scaleY(.72); }
  .orbit-b { width:min(48vw,630px); border-style:dashed; border-color:rgba(180,240,74,.075); }
  .axis-mark { position:absolute; left:50%; translate:-50%; color:rgba(213,184,107,.55); font-size:1.2rem; }
  .axis-top { top:6.5%; } .axis-bottom { bottom:4.5%; }

  .instrument { background:linear-gradient(135deg,rgba(18,21,23,.97),rgba(7,9,10,.94)); border:1px solid rgba(213,184,107,.42); box-shadow:inset 0 0 0 1px rgba(232,226,207,.025),0 14px 34px rgba(0,0,0,.28); clip-path:polygon(0 0,calc(100% - 14px) 0,100% 14px,100% 100%,0 100%); }
  .eyebrow { color:var(--cyan); font-size:.61rem; letter-spacing:.21em; text-transform:uppercase; }
  .machine { color:var(--muted); font: .59rem ui-monospace,SFMono-Regular,Menlo,monospace; letter-spacing:.06em; }
  .instrument-heading { display:flex; align-items:center; justify-content:space-between; gap:12px; padding-bottom:8px; border-bottom:1px solid rgba(213,184,107,.18); }
  .instrument-heading > strong { color:var(--gold); font-size:.58rem; letter-spacing:.12em; }
  .instrument-heading > strong.ok { color:var(--green); }
  .instrument-heading button,.inspection-tabs button { border:1px solid rgba(232,226,207,.18); background:transparent; color:#929895; padding:5px 8px; font-size:.59rem; letter-spacing:.12em; cursor:pointer; }

  .brand-anchor { position:absolute; z-index:5; top:24px; left:28px; width:310px; min-height:72px; padding:11px 15px; display:flex; align-items:center; gap:14px; }
  .brand-anchor .sigil { width:45px; height:45px; display:grid; place-items:center; border:1px solid rgba(180,240,74,.35); color:var(--green); font-size:1.4rem; transform:rotate(45deg); }
  .brand-anchor .sigil::first-letter { transform:rotate(-45deg); }
  .brand-anchor div { display:grid; gap:2px; }
  .brand-anchor strong { font-family:Georgia,serif; font-weight:400; font-size:1.65rem; letter-spacing:.23em; }

  .navigation { position:absolute; z-index:5; top:120px; left:28px; width:220px; padding:12px; }
  .navigation > .eyebrow { display:block; margin:0 5px 10px; }
  .nav-row { width:100%; border:1px solid rgba(101,217,223,.23); background:rgba(5,11,14,.72); color:#a6b1b0; display:grid; grid-template-columns:24px 1fr 18px; align-items:center; gap:8px; padding:10px 9px; margin-top:5px; text-align:left; font-size:.68rem; letter-spacing:.13em; cursor:pointer; }
  .nav-row i { font-style:normal; text-align:right; }
  .nav-row.active { color:#d9f5df; border-color:rgba(180,240,74,.55); box-shadow:inset 3px 0 var(--green); }
  .nav-row:disabled { opacity:.36; cursor:not-allowed; }
  .nav-note { margin-top:14px; padding:12px 6px 2px; border-top:1px solid rgba(213,184,107,.14); color:var(--cyan); font-size:.55rem; letter-spacing:.21em; line-height:1.7; }

  .selection-field { position:absolute; z-index:3; left:50%; top:49%; translate:-50% -50%; width:min(62vw,850px); text-align:center; display:grid; justify-items:center; }
  .selection-sigil { position:relative; width:92px; height:74px; margin-bottom:8px; display:grid; place-items:center; color:var(--gold); }
  .selection-sigil::before { content:""; position:absolute; width:68px; height:68px; border:1px solid rgba(213,184,107,.33); transform:rotate(45deg); }
  .selection-sigil .triangle { font-size:3rem; line-height:1; opacity:.8; }
  .selection-sigil .core { position:absolute; color:var(--green); font-size:.7rem; }
  .center { color:var(--gold); }
  .selection-field h1 { margin:8px 0 5px; font-family:Georgia,serif; font-weight:400; font-size:clamp(2rem,3.4vw,3.7rem); letter-spacing:.015em; text-shadow:0 0 24px rgba(232,226,207,.08); }
  .lede { max-width:640px; margin:0; color:#b8a7d7; font-family:Georgia,serif; font-size:.92rem; line-height:1.55; }
  .fixture-disclaimer { margin-top:9px; color:#626c69; font: .54rem ui-monospace,monospace; letter-spacing:.14em; }
  .choice-row { width:100%; display:grid; grid-template-columns:1fr 1fr; gap:18px; margin-top:38px; }
  .choice { min-height:122px; display:grid; grid-template-columns:72px 1fr 24px; align-items:center; gap:12px; padding:18px 20px; background:linear-gradient(140deg,rgba(9,19,17,.96),rgba(5,8,10,.94)); color:var(--ink); border:1px solid; text-align:left; cursor:pointer; clip-path:polygon(0 0,calc(100% - 20px) 0,100% 20px,100% calc(100% - 12px),calc(100% - 12px) 100%,0 100%); transition:filter 120ms ease,transform 120ms ease; }
  .choice:hover:not(:disabled) { transform:translateY(-2px); filter:brightness(1.12); }
  .choice.project { border-color:rgba(180,240,74,.62); box-shadow:0 0 20px rgba(180,240,74,.08),inset 0 0 0 2px rgba(180,240,74,.06); }
  .choice.project-readout { cursor:default; }
  .choice.project-readout:hover { transform:none; }
  .choice.ritual { border-color:rgba(170,124,255,.66); box-shadow:0 0 20px rgba(170,124,255,.08),inset 0 0 0 2px rgba(170,124,255,.06); }
  .choice.ritual-readout { cursor:default; }
  .choice.ritual-readout:hover { transform:none; }
  .choice.chosen { filter:brightness(1.13); }
  .choice.locked { opacity:.32; cursor:not-allowed; }
  .choice.project-readout.locked,.choice.ritual-readout.locked { opacity:.62; cursor:default; }
  .choice-icon { width:58px; height:58px; display:grid; place-items:center; font-size:2rem; border:1px solid currentColor; color:var(--green); transform:rotate(45deg); }
  .ritual .choice-icon { color:var(--violet); }
  .choice-copy { display:grid; gap:4px; min-width:0; }
  .choice-copy small { color:var(--cyan); font-size:.53rem; letter-spacing:.16em; }
  .choice-copy strong { font-family:Georgia,serif; font-weight:400; font-size:1.25rem; letter-spacing:.02em; }
  .choice-copy span { color:#87908d; font-size:.57rem; letter-spacing:.12em; }
  .choice-copy .project-detail { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; letter-spacing:.025em; }
  .choice b { justify-self:end; font-weight:300; font-size:1.65rem; color:currentColor; }
  .enter-workstation { margin-top:20px; min-width:330px; padding:10px 28px; display:grid; gap:3px; border:1px solid rgba(180,240,74,.5); background:rgba(8,19,14,.88); color:var(--green); cursor:pointer; clip-path:polygon(10px 0,calc(100% - 10px) 0,100% 50%,calc(100% - 10px) 100%,10px 100%,0 50%); }
  .enter-workstation:disabled { opacity:.27; cursor:not-allowed; border-color:rgba(232,226,207,.2); color:#858b88; }
  .enter-workstation span { font-size:.72rem; letter-spacing:.14em; }
  .enter-workstation small { font-size:.48rem; letter-spacing:.16em; }

  .resolution-stack { position:absolute; z-index:6; right:28px; top:120px; width:286px; display:grid; gap:12px; }
  .ritual-availability { padding:12px; }
  .ritual-availability p { margin:8px 0 0; color:#8d9692; font: .59rem/1.5 ui-monospace,monospace; letter-spacing:.025em; }
  .readout-row { display:flex; justify-content:space-between; gap:12px; padding:8px 1px; border-bottom:1px solid rgba(232,226,207,.08); font-size:.59rem; }
  .readout-row span { color:#8b9591; } .readout-row b { color:var(--gold); font-weight:400; } .readout-row b.good { color:var(--green); }
  .ritual-catalog { display:grid; gap:5px; margin-top:8px; max-height:220px; overflow:auto; }
  .ritual-catalog button { width:100%; display:grid; grid-template-columns:1fr 20px; gap:3px 8px; align-items:center; padding:8px 9px; border:1px solid rgba(170,124,255,.24); background:rgba(8,8,13,.72); color:#aeb5b1; text-align:left; cursor:pointer; }
  .ritual-catalog button:hover { border-color:rgba(170,124,255,.56); }
  .ritual-catalog button.selected { border-color:rgba(180,240,74,.58); box-shadow:inset 2px 0 var(--green); }
  .ritual-catalog button span { font: .66rem Georgia,serif; color:#ddd7c8; }
  .ritual-catalog button small { grid-column:1; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; color:#727c78; font: .49rem ui-monospace,monospace; }
  .ritual-catalog button b { grid-column:2; grid-row:1 / span 2; justify-self:end; color:var(--violet); font-weight:400; }
  .ritual-catalog button.selected b { color:var(--green); }
  .empty-catalog { display:grid; gap:5px; margin-top:8px; padding:10px; border-left:1px solid rgba(213,184,107,.42); background:rgba(213,184,107,.025); }
  .empty-catalog strong { color:var(--gold); font-size:.6rem; letter-spacing:.12em; }
  .empty-catalog span { color:#7e8783; font: .54rem/1.4 ui-monospace,monospace; }
  .host-link { padding:8px 10px; font-size:.62rem; }
  .host-link summary { color:var(--cyan); cursor:pointer; letter-spacing:.12em; }
  .selection-footnote { position:absolute; z-index:4; left:28px; bottom:28px; width:300px; padding:12px 14px; }
  .selection-footnote p { margin:6px 0 0; color:#7d8783; font: .56rem/1.35 ui-monospace,monospace; }
  .selection-footnote strong { color:#b3bbb7; }

  .identity-anchor { position:absolute; z-index:10; top:24px; left:28px; width:min(365px,34vw); padding:10px 14px; display:flex; gap:11px; align-items:center; }
  .identity-anchor > div { display:grid; gap:3px; }
  .identity-anchor strong { font-size:.82rem; letter-spacing:.08em; }
  .back-seal { width:30px; height:34px; border:1px solid rgba(180,240,74,.35); background:transparent; color:var(--green); cursor:pointer; }
  .mode-anchor { position:absolute; z-index:10; top:24px; right:28px; padding:10px 12px; min-width:300px; }
  .mode-switch { display:flex; gap:5px; margin-top:7px; }
  .mode-switch button { flex:1; border:1px solid rgba(232,226,207,.18); background:transparent; color:#8c918e; padding:5px 9px; font-size:.6rem; text-transform:uppercase; letter-spacing:.12em; cursor:pointer; }
  .mode-switch button.active { color:var(--green); border-color:rgba(180,240,74,.58); box-shadow:inset 0 -1px var(--green); }
  .ritual-field { position:absolute; inset:9vh 7vw 10vh; min-height:580px; }
  .graph { width:100%; height:100%; overflow:visible; color:var(--ink); }
  .micro-grid { color:var(--gold); }
  .scaffold { fill:none; stroke:rgba(213,184,107,.1); stroke-width:1; stroke-dasharray:2 12; }
  .scaffold.ring { stroke:rgba(170,124,255,.085); stroke-dasharray:1 16; }
  .schema-geometry path { fill:rgba(213,184,107,.018); stroke:rgba(213,184,107,.3); stroke-width:1; stroke-dasharray:5 9; }
  .schema-geometry text,.empirical-geometry text { fill:rgba(213,184,107,.6); font:11px ui-monospace,monospace; letter-spacing:2px; }
  .empirical-geometry circle,.empirical-geometry path { fill:none; stroke:rgba(170,124,255,.24); stroke-width:1; stroke-dasharray:3 10; }
  .edges path { fill:none; stroke-width:2; }
  .edges .data { stroke:var(--cyan); opacity:.74; }
  .edges .control { stroke:var(--gold); stroke-dasharray:8 7; opacity:.82; }
  .edges .revenance { stroke:var(--violet); stroke-dasharray:2 7; opacity:.55; }
  .node { cursor:pointer; outline:none; }
  .node-plate { fill:#0d1112; stroke:#56605d; stroke-width:1.5; }
  .node-label { fill:#d7d4c8; text-anchor:middle; font:12px ui-monospace,monospace; letter-spacing:1px; }
  .state-mark { fill:#7f8985; }
  .node.pending .node-plate { stroke:var(--gold); }
  .node.pending .state-mark { fill:var(--gold); }
  .node.blocked .node-plate { stroke:#695b5d; }
  .node.blocked .state-mark { fill:#a86870; }
  .outer-contour { fill:none; stroke:var(--green); stroke-width:1.5; }
  .local-inspector { position:absolute; left:clamp(18%,calc(var(--node-x) + 5%),66%); top:clamp(16%,calc(var(--node-y) - 8%),64%); width:238px; padding:10px 12px; z-index:8; }
  .local-inspector.expanded { width:330px; }
  .local-inspector > strong { display:block; margin:9px 0 4px; font:1rem Georgia,serif; font-weight:400; }
  .local-inspector p { margin:0; color:#89928e; font: .57rem/1.5 ui-monospace,monospace; }
  .inspection-tabs { display:flex; gap:4px; margin-top:10px; }
  .empty-readout { margin-top:8px; padding:9px; border-left:1px solid rgba(101,217,223,.35); display:grid; gap:4px; color:var(--cyan); font-size:.55rem; }
  .empty-readout small { color:#747d79; }
  .legend-seal { position:absolute; z-index:10; right:30px; bottom:30px; border:1px solid rgba(170,124,255,.42); background:#090c0e; color:var(--violet); padding:9px 12px; cursor:pointer; letter-spacing:.12em; }
  .legend-seal span { margin-right:7px; }
  .legend { position:absolute; z-index:12; right:30px; bottom:76px; width:270px; padding:12px; }
  .legend > div:not(.instrument-heading) { display:grid; grid-template-columns:34px 1fr; gap:8px; align-items:center; margin-top:9px; color:#9ca4a1; font-size:.62rem; }
  .legend p { color:#68716e; font: .53rem/1.45 ui-monospace,monospace; }
  .sample { display:block; width:28px; border-top:2px solid; } .sample.cyan{color:var(--cyan)} .sample.gold{color:var(--gold)} .sample.violet{color:var(--violet)} .sample.dashed{border-top-style:dashed}.sample.green.box{height:12px;border:1px solid var(--green)}
  .schema-lens { position:absolute; left:29px; bottom:30px; width:220px; padding:10px 12px; display:grid; gap:4px; }
  .schema-lens strong { color:#afb7b3; font-size:.65rem; } .schema-lens > span:last-child { color:#656e6a; font-size:.55rem; }
  .attention-rail { position:absolute; left:50%; bottom:26px; translate:-50%; display:flex; align-items:center; gap:10px; color:#69726e; font-size:.52rem; letter-spacing:.12em; }
  .attention-rail strong { color:#8e9692; font-weight:500; } .status-gem { width:7px; height:7px; background:var(--green); transform:rotate(45deg); box-shadow:0 0 8px rgba(180,240,74,.4); }

  @media (max-width:1180px) {
    .navigation { width:190px; }
    .resolution-stack { width:250px; }
    .selection-field { width:min(58vw,720px); }
    .choice-row { grid-template-columns:1fr; width:min(520px,100%); }
    .choice { min-height:98px; }
    .selection-footnote { display:none; }
  }
</style>

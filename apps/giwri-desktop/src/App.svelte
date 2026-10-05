<script lang="ts">
  import { onMount, tick } from "svelte";
  import SubstrateProbe from "./lib/SubstrateProbe.svelte";
  import HypillaryInstrument from "./lib/HypillaryInstrument.svelte";
  import FrameMotif from "./lib/FrameMotif.svelte";
  import { selectHostBridge } from "./lib/host/bridge";
  import {
    fitRitualCamera,
    panRitualCamera,
    ritualCameraViewport,
    ritualWorldToViewportPercent,
    zoomRitualCamera,
  } from "./lib/ritual-camera";
  import { layoutRitualDefinition } from "./lib/ritual-layout";
  import {
    orthogonalGuide,
    renderRoute,
    type EdgeRenderStyle,
  } from "./lib/edge-routing";
  import { resolvePresentationTokens } from "./lib/presentation-tokens";
  import type {
    ProjectResolutionProbe,
    RitualCatalogEntry,
    RitualCatalogProbe,
    RitualDefinitionEdge,
    RitualDefinitionNode,
    RitualDefinitionProbe,
    RitualDefinitionRelation,
  } from "./lib/host/bridge";
  import type { RitualCameraState } from "./lib/ritual-camera";
  import type { RitualLayoutNode } from "./lib/ritual-layout";

  type Surface = "select" | "viewer";
  type ViewMode = "structure" | "schema";
  type InspectorTab = "why" | "values" | "history";
  type GraphDrag = { pointerId: number; x: number; y: number };
  type PresentationIntensity = "subdued" | "ritual" | "deranged";
  type EdgeRoutingPreference = "auto" | EdgeRenderStyle;

  const EDGE_ROUTING_STORAGE_KEY = "giwri.edge-routing.v1";
  const edgeRoutingChoices: Array<{
    id: EdgeRoutingPreference;
    label: string;
    short: string;
  }> = [
    { id: "auto", label: "Mode default", short: "AUTO" },
    { id: "free", label: "Freeform curve", short: "FREE" },
    { id: "round", label: "Rounded orthogonal", short: "ROUND" },
    { id: "bevel", label: "Beveled circuit trace", short: "BEVEL" },
    { id: "hard", label: "Hard orthogonal", short: "HARD" },
  ];

  let surface: Surface = $state("select");
  let presentationIntensity: PresentationIntensity =
    $state<PresentationIntensity>("ritual");
  let projectResolution = $state<ProjectResolutionProbe | undefined>(undefined);
  let projectResolutionError: string | undefined = $state(undefined);
  let ritualCatalog = $state<RitualCatalogProbe | undefined>(undefined);
  let ritualCatalogError: string | undefined = $state(undefined);
  let ritualDefinition = $state<RitualDefinitionProbe | undefined>(undefined);
  let ritualDefinitionError: string | undefined = $state(undefined);
  let ritualDefinitionLoading = $state(false);
  let selectedRitualAlias: string | undefined = $state(undefined);
  let mode: ViewMode = $state("structure");
  let selectedNodeName: string | undefined = $state(undefined);
  let legendVisible = $state(false);
  let schemaLensVisible = $state(false);
  let hypillaryVisible = $state(false);
  let inspectorVisible = $state(true);
  let inspectorExpanded = $state(false);
  let inspectorPinned = $state(false);
  let inspectorTab: InspectorTab = $state("why");
  let focusedRank: number | undefined = $state(undefined);
  let graphCamera: RitualCameraState = $state({
    zoom: 1,
    centerX: 0.5,
    centerY: 0.5,
  });
  let graphDrag: GraphDrag | undefined = $state(undefined);
  let edgeRouting: EdgeRoutingPreference = $state("auto");
  let edgeRoutingPersistence: "local" | "unavailable" = $state("local");

  const groundedVocabulary = $derived(
    resolvePresentationTokens(presentationIntensity).policy.vocabulary ===
      "technical",
  );
  const renderPolicy = $derived(
    resolvePresentationTokens(presentationIntensity).policy,
  );
  const resolvedEdgeStyle = $derived(
    edgeRouting === "auto"
      ? defaultEdgeStyle(presentationIntensity)
      : edgeRouting,
  );
  const nodePortX = $derived(
    presentationIntensity === "subdued"
      ? 66
      : presentationIntensity === "deranged"
        ? 68
        : 62,
  );
  const nodePortY = $derived(presentationIntensity === "deranged" ? 44 : 42);
  const projectResolved = $derived.by(
    () => projectResolution?.resolved === true,
  );
  const selectedRitual = $derived.by(() =>
    ritualCatalog?.rituals.find(
      (ritual) => ritual.alias === selectedRitualAlias,
    ),
  );
  const ritualReady = $derived(projectResolved && selectedRitual !== undefined);

  const graphLayout = $derived(
    layoutRitualDefinition(
      ritualDefinition?.available ? ritualDefinition.nodes : [],
    ),
  );
  const graphNodes = $derived(graphLayout.nodes);
  const rankColumns = $derived(graphLayout.rankColumns);
  const cameraViewport = $derived(
    ritualCameraViewport(graphLayout, graphCamera),
  );

  const selected = $derived(
    graphNodes.find((node) => node.name === selectedNodeName),
  );
  // Pinned or expanded inspection is a Ward on the instrument rail; compact
  // inspection stays registered beside its node in the field.
  const inspectorWard = $derived(inspectorPinned || inspectorExpanded);
  const selectedViewportPosition = $derived(
    selected
      ? ritualWorldToViewportPercent(cameraViewport, selected.x, selected.y)
      : undefined,
  );
  // The selected node's top edge (outer contour included), so compact
  // inspection can sit above the node at any camera zoom.
  const selectedViewportTop = $derived(
    selected
      ? ritualWorldToViewportPercent(
          cameraViewport,
          selected.x,
          selected.y - 52,
        ).y
      : undefined,
  );
  const selectedIncomingEdges = $derived(
    selected
      ? (ritualDefinition?.edges.filter(
          (edge) => edge.consumer === selected.name,
        ) ?? [])
      : [],
  );
  const selectedOutgoingEdges = $derived(
    selected
      ? (ritualDefinition?.edges.filter(
          (edge) => edge.producer === selected.name,
        ) ?? [])
      : [],
  );
  const selectedRelations = $derived(
    selected
      ? (ritualDefinition?.relations.filter(
          (relation) =>
            relation.producer === selected.name ||
            relation.consumer === selected.name,
        ) ?? [])
      : [],
  );
  const expansionBasin = $derived.by(() => {
    if (!ritualDefinition) return undefined;
    const basinNames = [
      ...ritualDefinition.expansions,
      ...ritualDefinition.gathers,
    ];
    for (const relation of ritualDefinition.relations) {
      if (!basinNames.includes(relation.producer))
        basinNames.push(relation.producer);
      if (!basinNames.includes(relation.consumer))
        basinNames.push(relation.consumer);
    }
    const nodes = graphNodes.filter((node) => basinNames.includes(node.name));
    if (nodes.length < 2) return undefined;
    const left = Math.min(...nodes.map((node) => node.x)) - 92;
    const right = Math.max(...nodes.map((node) => node.x)) + 92;
    const top = Math.min(...nodes.map((node) => node.y)) - 72;
    const bottom = Math.max(...nodes.map((node) => node.y)) + 72;
    return {
      x: left,
      y: top,
      width: right - left,
      height: bottom - top,
      members: nodes.length,
    };
  });

  onMount(async () => {
    try {
      const storedEdgeRouting = window.localStorage.getItem(
        EDGE_ROUTING_STORAGE_KEY,
      );
      if (isEdgeRoutingPreference(storedEdgeRouting)) {
        edgeRouting = storedEdgeRouting;
      }
    } catch {
      edgeRoutingPersistence = "unavailable";
    }

    const profileHost = document.querySelector<HTMLElement>(
      ".profile-host[data-intensity]",
    );
    const profile = profileHost?.dataset.intensity;
    if (
      profile === "subdued" ||
      profile === "ritual" ||
      profile === "deranged"
    ) {
      presentationIntensity = profile;
    }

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

  function defaultEdgeStyle(intensity: PresentationIntensity): EdgeRenderStyle {
    if (intensity === "subdued") return "hard";
    if (intensity === "deranged") return "bevel";
    return "bevel";
  }

  function isEdgeRoutingPreference(
    value: string | null,
  ): value is EdgeRoutingPreference {
    return (
      value === "auto" ||
      value === "free" ||
      value === "round" ||
      value === "bevel" ||
      value === "hard"
    );
  }

  function setEdgeRouting(next: EdgeRoutingPreference) {
    edgeRouting = next;
    try {
      window.localStorage.setItem(EDGE_ROUTING_STORAGE_KEY, next);
      edgeRoutingPersistence = "local";
    } catch {
      edgeRoutingPersistence = "unavailable";
    }
  }

  function chooseRitual(ritual: RitualCatalogEntry) {
    if (!projectResolved) return;
    selectedRitualAlias = ritual.alias;
  }

  async function enterViewer() {
    if (!ritualReady || !selectedRitual) return;

    surface = "viewer";
    ritualDefinition = undefined;
    ritualDefinitionError = undefined;
    ritualDefinitionLoading = true;
    selectedNodeName = undefined;
    mode = "structure";
    schemaLensVisible = false;
    hypillaryVisible = false;
    inspectorVisible = true;
    inspectorExpanded = false;
    inspectorPinned = false;
    inspectorTab = "why";
    focusedRank = undefined;
    graphDrag = undefined;

    try {
      const definition = await selectHostBridge().ritualDefinitionProbe(
        selectedRitual.alias,
      );
      ritualDefinition = definition;
      if (definition.available) {
        const nextLayout = layoutRitualDefinition(definition.nodes);
        graphCamera = fitRitualCamera(nextLayout);
      }
    } catch (cause) {
      ritualDefinitionError =
        cause instanceof Error ? cause.message : String(cause);
    } finally {
      ritualDefinitionLoading = false;
    }
  }

  function pointFor(name: string): RitualLayoutNode | undefined {
    return graphNodes.find((node) => node.name === name);
  }

  function edgePath(edge: RitualDefinitionEdge): string | undefined {
    const from = pointFor(edge.producer);
    const to = pointFor(edge.consumer);
    if (!from || !to) return undefined;

    const start = { x: from.x + nodePortX, y: from.y };
    const end = { x: to.x - nodePortX, y: to.y };
    const route =
      resolvedEdgeStyle === "free" ? [start, end] : orthogonalGuide(start, end);
    return renderRoute(route, resolvedEdgeStyle);
  }

  function relationPath(
    relation: RitualDefinitionRelation,
  ): string | undefined {
    const from = pointFor(relation.producer);
    const to = pointFor(relation.consumer);
    if (!from || !to) return undefined;

    const start = { x: from.x, y: from.y + nodePortY };
    const end = { x: to.x, y: to.y + nodePortY };
    return renderRoute(orthogonalGuide(start, end, "below"), resolvedEdgeStyle);
  }

  function nodeOuterPath(node: RitualLayoutNode): string {
    if (presentationIntensity === "subdued") {
      return `M${node.x - 72} ${node.y - 46}H${node.x + 72}V${node.y + 46}H${node.x - 72}Z`;
    }
    if (presentationIntensity === "deranged") {
      return `M${node.x - 72} ${node.y - 44}H${node.x + 38}L${node.x + 72} ${node.y - 12}V${node.y + 24}L${node.x + 50} ${node.y + 48}H${node.x - 56}L${node.x - 72} ${node.y + 30}Z`;
    }
    return `M${node.x - 72} ${node.y - 48}H${node.x + 49}L${node.x + 72} ${node.y - 25}V${node.y + 36}L${node.x + 60} ${node.y + 48}H${node.x - 72}Z`;
  }

  function nodeChassisPath(node: RitualLayoutNode): string {
    if (presentationIntensity === "subdued") {
      return `M${node.x - 70} ${node.y - 44}H${node.x + 70}V${node.y + 44}H${node.x - 70}Z`;
    }
    if (presentationIntensity === "deranged") {
      return `M${node.x - 68} ${node.y - 42}H${node.x + 36}L${node.x + 68} ${node.y - 10}V${node.y + 22}L${node.x + 48} ${node.y + 44}H${node.x - 54}L${node.x - 68} ${node.y + 28}Z`;
    }
    return `M${node.x - 68} ${node.y - 44}H${node.x + 46}L${node.x + 68} ${node.y - 22}V${node.y + 34}L${node.x + 58} ${node.y + 44}H${node.x - 68}Z`;
  }

  function nodePlatePath(node: RitualLayoutNode): string {
    if (presentationIntensity === "subdued") {
      return `M${node.x - 64} ${node.y - 38}H${node.x + 64}V${node.y + 38}H${node.x - 64}Z`;
    }
    if (presentationIntensity === "deranged") {
      return `M${node.x - 62} ${node.y - 36}H${node.x + 32}L${node.x + 62} ${node.y - 7}V${node.y + 18}L${node.x + 44} ${node.y + 38}H${node.x - 48}L${node.x - 62} ${node.y + 25}Z`;
    }
    return `M${node.x - 62} ${node.y - 38}H${node.x + 42}L${node.x + 62} ${node.y - 18}V${node.y + 30}L${node.x + 54} ${node.y + 38}H${node.x - 62}Z`;
  }

  function nodeEngravingPath(node: RitualLayoutNode): string {
    if (presentationIntensity === "subdued") {
      return `M${node.x - 52} ${node.y - 25}H${node.x + 52}M${node.x - 52} ${node.y + 25}H${node.x + 52}`;
    }
    if (presentationIntensity === "deranged") {
      return `M${node.x - 52} ${node.y - 26}H${node.x + 26}l10 10M${node.x - 44} ${node.y + 27}H${node.x + 38}l9 -9`;
    }
    return `M${node.x - 53} ${node.y - 27}H${node.x + 32}l11 11M${node.x - 53} ${node.y + 26}H${node.x + 46}`;
  }

  function nodeRole(node: RitualDefinitionNode): string {
    if (ritualDefinition?.expansions.includes(node.name)) return "EXPANSION";
    if (ritualDefinition?.gathers.includes(node.name)) return "GATHER";
    if (node.is_template) return "TEMPLATE";
    if (node.is_entry) return "ENTRY";
    return groundedVocabulary ? "OPERATION" : "SUMMON";
  }

  function incomingCount(name: string): number {
    return (
      (ritualDefinition?.edges.filter((edge) => edge.consumer === name)
        .length ?? 0) +
      (ritualDefinition?.relations.filter(
        (relation) => relation.consumer === name,
      ).length ?? 0)
    );
  }

  function outgoingCount(name: string): number {
    return (
      (ritualDefinition?.edges.filter((edge) => edge.producer === name)
        .length ?? 0) +
      (ritualDefinition?.relations.filter(
        (relation) => relation.producer === name,
      ).length ?? 0)
    );
  }

  function inspectNode(name: string) {
    selectedNodeName = name;
    inspectorVisible = true;
    const node = graphNodes.find((candidate) => candidate.name === name);
    if (mode === "schema" && focusedRank !== undefined && node) {
      focusedRank = node.rank;
    }
  }

  function activateMode(nextMode: ViewMode) {
    mode = nextMode;
    focusedRank = undefined;
    if (nextMode === "schema") {
      schemaLensVisible = true;
      hypillaryVisible = false;
      legendVisible = false;
    }
  }

  // Pinning or deepening can move inspection between the field and the
  // instrument rail, which re-creates it. Keep keyboard focus on the action
  // the operator used instead of dropping it to the document.
  async function toggleInspector(
    action: "pin" | "depth",
    button: HTMLButtonElement,
  ) {
    const hadFocus = document.activeElement === button;
    if (action === "pin") inspectorPinned = !inspectorPinned;
    else inspectorExpanded = !inspectorExpanded;
    if (!hadFocus) return;
    await tick();
    document
      .querySelector<HTMLButtonElement>(
        `.local-inspector [data-inspector-action="${action}"]`,
      )
      ?.focus();
  }

  // One lens slot: summoning a lens dismisses the others.
  function toggleSchemaLens(event: MouseEvent) {
    schemaLensVisible = !schemaLensVisible;
    if (schemaLensVisible) {
      hypillaryVisible = false;
      legendVisible = false;
      void focusSummonedLens(event.currentTarget, ".schema-lens");
    }
  }

  function toggleLegend(event: MouseEvent) {
    legendVisible = !legendVisible;
    if (legendVisible) {
      schemaLensVisible = false;
      hypillaryVisible = false;
      void focusSummonedLens(event.currentTarget, ".legend");
    }
  }

  // A summoned lens appears in the rail slot above its seal, which is earlier
  // in tab order. When the seal had focus, move it to the lens's first control
  // so a keyboard user is not left behind the lens they just opened.
  async function focusSummonedLens(seal: EventTarget | null, lens: string) {
    if (document.activeElement !== seal) return;
    await tick();
    document.querySelector<HTMLElement>(`${lens} button`)?.focus();
  }

  function toggleHypillary() {
    hypillaryVisible = !hypillaryVisible;
    if (hypillaryVisible) {
      schemaLensVisible = false;
      legendVisible = false;
    }
  }

  function focusRankFromStaticPlan(rank: number) {
    const wasFocused = mode === "schema" && focusedRank === rank;
    mode = "schema";
    focusedRank = wasFocused ? undefined : rank;
  }

  function resetGraphCamera() {
    graphCamera = fitRitualCamera(graphLayout);
  }

  function zoomGraphBy(factor: number) {
    graphCamera = zoomRitualCamera(
      graphLayout,
      graphCamera,
      graphCamera.zoom * factor,
    );
  }

  function handleGraphWheel(event: WheelEvent) {
    event.preventDefault();
    const svg = event.currentTarget as SVGSVGElement;
    const bounds = svg.getBoundingClientRect();
    if (bounds.width <= 0 || bounds.height <= 0) return;
    const anchor = {
      x: (event.clientX - bounds.left) / bounds.width,
      y: (event.clientY - bounds.top) / bounds.height,
    };
    const factor = Math.exp(-event.deltaY * 0.0012);
    graphCamera = zoomRitualCamera(
      graphLayout,
      graphCamera,
      graphCamera.zoom * factor,
      anchor,
    );
  }

  function handleGraphPointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    const target = event.target;
    if (target instanceof Element && target.closest(".node")) return;
    const svg = event.currentTarget as SVGSVGElement;
    svg.setPointerCapture(event.pointerId);
    graphDrag = {
      pointerId: event.pointerId,
      x: event.clientX,
      y: event.clientY,
    };
  }

  function handleGraphPointerMove(event: PointerEvent) {
    if (!graphDrag || graphDrag.pointerId !== event.pointerId) return;
    const svg = event.currentTarget as SVGSVGElement;
    const bounds = svg.getBoundingClientRect();
    const deltaX = event.clientX - graphDrag.x;
    const deltaY = event.clientY - graphDrag.y;
    graphCamera = panRitualCamera(
      graphLayout,
      graphCamera,
      deltaX,
      deltaY,
      bounds.width,
      bounds.height,
    );
    graphDrag = {
      pointerId: event.pointerId,
      x: event.clientX,
      y: event.clientY,
    };
  }

  function endGraphDrag(event: PointerEvent) {
    if (!graphDrag || graphDrag.pointerId !== event.pointerId) return;
    const svg = event.currentTarget as SVGSVGElement;
    if (svg.hasPointerCapture(event.pointerId)) {
      svg.releasePointerCapture(event.pointerId);
    }
    graphDrag = undefined;
  }
</script>

<svelte:head>
  <title>GIWRI Desktop</title>
</svelte:head>

{#snippet inspectorPanel(node: RitualLayoutNode, placement: string)}
  <div
    class="local-inspector instrument motif-rail-host"
    class:expanded={inspectorExpanded}
    class:pinned={inspectorPinned}
    data-pinned={inspectorPinned ? "true" : "false"}
    data-expanded={inspectorExpanded ? "true" : "false"}
    style={placement}
  >
    <FrameMotif kind="rail" />
    <div class="instrument-heading">
      <span class="eyebrow">STATIC DEFINITION / RANK {node.rank}</span>
      <div class="inspector-actions">
        <button
          class:active={inspectorPinned}
          type="button"
          aria-pressed={inspectorPinned}
          aria-label={inspectorPinned
            ? "Return inspector to local node registration"
            : "Pin inspector to the right instrument rail"}
          title={inspectorPinned
            ? "Return to local node registration"
            : "Pin to instrument rail"}
          data-inspector-action="pin"
          onclick={(event) => toggleInspector("pin", event.currentTarget)}
          >{inspectorPinned ? "PINNED" : "PIN"}</button
        >
        <button
          type="button"
          data-inspector-action="depth"
          onclick={(event) => toggleInspector("depth", event.currentTarget)}
          >{inspectorExpanded ? "CONDENSE" : "DEEPEN"}</button
        >
        <button
          class="inspector-dismiss"
          type="button"
          aria-label="Dismiss inspector"
          onclick={() => (inspectorVisible = false)}>×</button
        >
      </div>
    </div>
    <strong>{node.name}</strong>
    <p>
      {nodeRole(node)} · {node.is_entry ? "entry" : "non-entry"} ·
      {node.is_template ? "template" : "ordinary plan node"}
    </p>
    {#if inspectorExpanded}
      <nav class="inspector-tabs" aria-label="Node inspection depth">
        <button
          class:active={inspectorTab === "why"}
          type="button"
          onclick={() => (inspectorTab = "why")}>WHY</button
        >
        <button
          class:active={inspectorTab === "values"}
          type="button"
          onclick={() => (inspectorTab = "values")}>VALUES</button
        >
        <button
          class:active={inspectorTab === "history"}
          type="button"
          onclick={() => (inspectorTab = "history")}>HISTORY</button
        >
      </nav>
      <div class="static-readout inspector-detail">
        {#if inspectorTab === "why"}
          <span>STRUCTURAL CAUSE</span>
          <dl>
            <dt>RANK</dt>
            <dd>{node.rank}</dd>
            <dt>INBOUND</dt>
            <dd>{incomingCount(node.name)}</dd>
            <dt>OUTBOUND</dt>
            <dd>{outgoingCount(node.name)}</dd>
            <dt>ROLE</dt>
            <dd>{nodeRole(node)}</dd>
          </dl>
          <small>
            Position follows the analyzer-derived topological rank. The node
            plate is registered to the canonical static plan.
          </small>
        {:else if inspectorTab === "values"}
          <span>DECLARED BINDINGS</span>
          <div class="binding-list">
            {#if selectedIncomingEdges.length === 0 && selectedOutgoingEdges.length === 0 && selectedRelations.length === 0}
              <small>No incident bindings are exposed for this node.</small>
            {/if}
            {#each selectedIncomingEdges as edge (`in:${edge.producer}:${edge.order_only}`)}
              <p>
                <b>IN</b><span>{edge.producer}</span><i
                  >{edge.order_only ? "ORDER" : "VALUE"}</i
                >
              </p>
            {/each}
            {#each selectedOutgoingEdges as edge (`out:${edge.consumer}:${edge.order_only}`)}
              <p>
                <b>OUT</b><span>{edge.consumer}</span><i
                  >{edge.order_only ? "ORDER" : "VALUE"}</i
                >
              </p>
            {/each}
            {#each selectedRelations as relation (`relation:${relation.producer}:${relation.consumer}:${relation.kind}`)}
              <p>
                <b>REL</b><span>{relation.producer} → {relation.consumer}</span
                ><i>{relation.kind}</i>
              </p>
            {/each}
          </div>
          <small
            >Binding values themselves are outside this static projection.</small
          >
        {:else}
          <span>HISTORY CHANNEL LATENT</span>
          <small>
            The current host contract exposes no execution, retry, reuse,
            revenance, or longitudinal history for this node.
          </small>
        {/if}
      </div>
    {/if}
  </div>
{/snippet}

<main
  class="workstation"
  class:selection-surface={surface === "select"}
  data-materialization={renderPolicy.transitionMaterialization}
  data-edge-treatment={renderPolicy.activeEdgeTreatment}
  data-edge-routing={resolvedEdgeStyle}
>
  <div class="ambient-grid" aria-hidden="true"></div>
  <div class="orbit orbit-a" aria-hidden="true"></div>
  <div class="orbit orbit-b" aria-hidden="true"></div>
  <div class="axis-mark axis-top" aria-hidden="true">◇</div>
  <div class="axis-mark axis-bottom" aria-hidden="true">◇</div>

  {#if surface === "select"}
    <header class="brand-anchor instrument motif-host">
      <FrameMotif kind="corner" />
      <span class="sigil" aria-hidden="true">△</span>
      <div>
        <strong>GIWRI</strong>
        <span class="machine">
          {groundedVocabulary
            ? "DESKTOP WORKSTATION / PROJECT SELECTION"
            : "DREAMED ORDER NODE / DESKTOP WORKSTATION"}
        </span>
      </div>
    </header>

    <nav class="navigation instrument" aria-label="Startup navigation">
      <span class="eyebrow">NAVIGATION</span>
      <button class="nav-row active" type="button"
        ><span>▣</span>PROJECTS<i>›</i></button
      >
      <button class="nav-row" type="button" disabled
        ><span>◇</span>{groundedVocabulary ? "WORKFLOWS" : "RITUALS"}<i>›</i
        ></button
      >
      <button class="nav-row" type="button" disabled
        ><span>◌</span>{groundedVocabulary ? "GATES" : "VIGILS"}<i>›</i></button
      >
      <button class="nav-row" type="button" disabled
        ><span>◷</span>HISTORY<i>›</i></button
      >
      <div class="nav-note">
        {#if groundedVocabulary}CANONICAL STATE.<br />TECHNICAL VIEW.{:else}SAME
          TOOLS.<br />DEEPER WORLDS.{/if}
      </div>
    </nav>

    <section class="selection-field" aria-labelledby="selection-title">
      <span class="surface-watermark" aria-hidden="true">RESOLVE</span>
      <div class="selection-sigil" aria-hidden="true">
        <span class="triangle">△</span>
        <span class="core">◇</span>
      </div>
      <span class="eyebrow center">
        {groundedVocabulary
          ? "PROJECT / WORKFLOW RESOLUTION"
          : "PROJECT / RITUAL RESOLUTION"}
      </span>
      <h1 id="selection-title">
        {groundedVocabulary
          ? "Open a project and a workflow"
          : "Open a project and a Ritual"}
      </h1>
      <p class="lede">
        {groundedVocabulary
          ? "Resolve an initialized GIWRI project, then choose one of its tracked workflow definitions before entering the workstation."
          : "Resolve an initialized GIWRI project, then choose one of its tracked Rituals before entering the workstation."}
      </p>
      <span class="fixture-disclaimer">
        {groundedVocabulary
          ? "HOST PROJECT RESOLUTION · PROJECT-AUTHORED WORKFLOW BINDINGS"
          : "HOST PROJECT RESOLUTION · PROJECT-AUTHORED RITUAL BINDINGS"}
      </span>

      <div class="choice-row">
        <span class="choice-row-label" aria-hidden="true"
          >HOST / PROJECT REGISTER</span
        >
        <div
          class="choice project project-readout motif-rail-host"
          class:chosen={projectResolved}
          class:locked={!projectResolved}
          aria-label="Canonical host project resolution"
        >
          <FrameMotif kind="rail" />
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
          class="choice ritual ritual-readout motif-rail-host motif-right"
          class:chosen={ritualReady}
          class:locked={!projectResolved || !ritualCatalog?.available}
          aria-label={groundedVocabulary
            ? "Selected tracked workflow"
            : "Selected tracked Ritual"}
        >
          <FrameMotif kind="rail" />
          <span class="choice-icon">◇</span>
          <span class="choice-copy">
            <small>
              {ritualCatalogError
                ? groundedVocabulary
                  ? "WORKFLOW CATALOG FAILED"
                  : "RITUAL CATALOG FAILED"
                : selectedRitual
                  ? groundedVocabulary
                    ? "TRACKED WORKFLOW SELECTED"
                    : "TRACKED RITUAL SELECTED"
                  : ritualCatalog?.available
                    ? ritualCatalog.rituals.length > 0
                      ? "SELECT FROM CATALOG"
                      : groundedVocabulary
                        ? "NO TRACKED WORKFLOWS"
                        : "NO TRACKED RITUALS"
                    : projectResolved
                      ? groundedVocabulary
                        ? "READING WORKFLOW CATALOG"
                        : "READING RITUAL CATALOG"
                      : "PROJECT REQUIRED"}
            </small>
            <strong>
              {selectedRitual?.alias ??
                (groundedVocabulary ? "Choose workflow" : "Choose Ritual")}
            </strong>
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

      <button
        class="enter-workstation"
        type="button"
        disabled={!ritualReady}
        onclick={enterViewer}
      >
        <span>
          {groundedVocabulary ? "ENTER WORKFLOW VIEWER" : "ENTER RITUAL VIEWER"}
        </span>
        <small>
          {ritualReady
            ? groundedVocabulary
              ? "HOST PROJECT + TRACKED WORKFLOW READY"
              : "HOST PROJECT + TRACKED RITUAL READY"
            : groundedVocabulary
              ? "RESOLVE PROJECT + SELECT TRACKED WORKFLOW"
              : "RESOLVE PROJECT + SELECT TRACKED RITUAL"}
        </small>
      </button>
    </section>

    <aside class="resolution-stack">
      <section class="ritual-availability instrument">
        <div class="instrument-heading">
          <span class="eyebrow">
            {groundedVocabulary ? "TRACKED WORKFLOWS" : "TRACKED RITUALS"}
          </span>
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
          <b class:good={projectResolved}
            >{projectResolved
              ? (ritualCatalog?.project_name ?? "host resolved")
              : "required"}</b
          >
        </div>
        {#if ritualCatalogError}
          <p>{ritualCatalogError}</p>
        {:else if ritualCatalog?.available && ritualCatalog.rituals.length > 0}
          <div
            class="ritual-catalog"
            aria-label={groundedVocabulary
              ? "Tracked workflow catalog"
              : "Tracked Ritual catalog"}
          >
            {#each ritualCatalog.rituals as ritual (ritual.alias)}
              <button
                type="button"
                class="motif-rule-host"
                class:selected={ritual.alias === selectedRitualAlias}
                onclick={() => chooseRitual(ritual)}
              >
                <FrameMotif kind="rule" />
                <span>{ritual.alias}</span>
                <small>{ritual.path}</small>
                <b>{ritual.alias === selectedRitualAlias ? "◇" : "›"}</b>
              </button>
            {/each}
          </div>
        {:else if ritualCatalog?.available}
          <div class="empty-catalog">
            <strong>
              {groundedVocabulary
                ? "NO TRACKED WORKFLOWS"
                : "NO TRACKED RITUALS"}
            </strong>
            <span>
              The resolved project authors no [ritual.&lt;alias&gt;] bindings.
            </span>
          </div>
        {:else}
          <p>
            {ritualCatalog?.message ??
              (groundedVocabulary
                ? "Tracked workflow bindings become available after canonical project resolution."
                : "Tracked Ritual bindings become available after canonical project resolution.")}
          </p>
        {/if}
        <p>
          {groundedVocabulary
            ? "Only project-authored bindings in the resolved project's giwri.toml appear here. The desktop does not scan for arbitrary workflow definition files."
            : "Only bindings authored in the resolved project's giwri.toml appear here. The desktop does not scan for arbitrary Ritual files."}
        </p>
      </section>

      <details class="host-link instrument motif-rail-host motif-right">
        <FrameMotif kind="rail" />
        <summary>HOST LINKAGE</summary>
        <SubstrateProbe />
      </details>
    </aside>

    <aside class="selection-footnote instrument motif-rail-host">
      <FrameMotif kind="rail" />
      <span class="eyebrow">RESOLUTION LAW</span>
      <p><strong>Implicit:</strong> nearest initialized ancestor wins.</p>
      <p><strong>Explicit:</strong> verify the named directory itself.</p>
      <p>Nothing is founded implicitly.</p>
    </aside>
  {:else}
    <header class="identity-anchor instrument frame-rail motif-host">
      <FrameMotif kind="corner" />
      <button
        class="back-seal"
        type="button"
        onclick={() => (surface = "select")}
        ><i class="seal-tick upper" aria-hidden="true"></i>‹<i
          class="seal-tick lower"
          aria-hidden="true"
        ></i></button
      >
      <i class="identity-locus" aria-hidden="true"></i>
      <div class="identity-copy">
        <span class="eyebrow">
          {groundedVocabulary ? "PROJECT / WORKFLOW" : "PROJECT / RITUAL"}
        </span>
        <strong
          >{selectedRitual?.alias ??
            (groundedVocabulary ? "WORKFLOW" : "RITUAL")}</strong
        >
        <span class="machine"
          >{ritualDefinition?.path ??
            selectedRitual?.path ??
            "definition unavailable"}</span
        >
        {#if ritualDefinition?.available}
          <span class="ritual-identity-serial">
            STATIC · {graphNodes.length} SUMMONS · {rankColumns.length} RANKS · TRACE
            {resolvedEdgeStyle.toUpperCase()}
            {#if !groundedVocabulary}<span class="identity-serial-suffix"
                >// RITUAL / STATIC / AUTHORED</span
              >{/if}
          </span>
        {/if}
        <span class="ritual-overprint surface-watermark" aria-hidden="true">
          {groundedVocabulary ? "WORKFLOW" : "RITUAL"}
        </span>
      </div>
    </header>

    <section
      class="ritual-field"
      aria-label={groundedVocabulary
        ? "Canonical static workflow structure"
        : "Canonical static Ritual structure"}
    >
      {#if ritualDefinitionLoading}
        <div class="definition-state instrument">
          <span class="eyebrow">STATIC DEFINITION</span>
          <strong>
            {groundedVocabulary
              ? "READING CANONICAL WORKFLOW STRUCTURE"
              : "READING CANONICAL RITUAL STRUCTURE"}
          </strong>
          <p>
            The viewer is waiting for the host's validated static projection.
          </p>
        </div>
      {:else if ritualDefinitionError}
        <div class="definition-state instrument refusal">
          <span class="eyebrow">STATIC DEFINITION REFUSED</span>
          <strong>HOST PROJECTION FAILED</strong>
          <p>{ritualDefinitionError}</p>
        </div>
      {:else if ritualDefinition && !ritualDefinition.available}
        <div class="definition-state instrument refusal">
          <span class="eyebrow">STATIC DEFINITION UNAVAILABLE</span>
          <strong>{ritualDefinition.alias}</strong>
          <p>
            {ritualDefinition.message ??
              (groundedVocabulary
                ? "The host did not provide a static workflow projection."
                : "The host did not provide a static Ritual projection.")}
          </p>
        </div>
      {:else if ritualDefinition?.available}
        <svg
          class="graph"
          class:dragging={graphDrag !== undefined}
          data-edge-style={resolvedEdgeStyle}
          viewBox={`${cameraViewport.x} ${cameraViewport.y} ${cameraViewport.width} ${cameraViewport.height}`}
          role="img"
          aria-label={`Static authored structure for ${ritualDefinition.alias}`}
          onwheel={handleGraphWheel}
          onpointerdown={handleGraphPointerDown}
          onpointermove={handleGraphPointerMove}
          onpointerup={endGraphDrag}
          onpointercancel={endGraphDrag}
        >
          <defs>
            <pattern
              id="micro-grid"
              width="32"
              height="32"
              patternUnits="userSpaceOnUse"
            >
              <path
                d="M32 0H0V32"
                fill="none"
                stroke="currentColor"
                stroke-opacity=".075"
              />
            </pattern>
          </defs>
          <rect
            width={graphLayout.width}
            height={graphLayout.height}
            fill="url(#micro-grid)"
            class="micro-grid"
          />
          <g class="subdued-registration" aria-hidden="true">
            <path
              class="technical-frame"
              d={`M72 106H${graphLayout.width - 72}V${graphLayout.height - 106}H72Z`}
            />
            <path
              class="technical-datum"
              d={`M72 ${graphLayout.height / 2}H${graphLayout.width - 72}`}
            />
            {#each rankColumns as column (column.rank)}
              <g class="technical-rank">
                <path d={`M${column.x} 88V${graphLayout.height - 88}`} />
                <!-- Below the frame: the top edge sits under the instrument rail. -->
                <text x={column.x + 8} y={graphLayout.height - 106 + 16}
                  >R{column.rank}</text
                >
              </g>
            {/each}
          </g>
          <g class="deranged-containment" aria-hidden="true">
            <ellipse
              cx={graphLayout.width / 2}
              cy={graphLayout.height / 2}
              rx={graphLayout.width * 0.43}
              ry={graphLayout.height * 0.34}
              transform={`rotate(-8 ${graphLayout.width / 2} ${graphLayout.height / 2})`}
            />
            <ellipse
              class="counter-orbit"
              cx={graphLayout.width / 2}
              cy={graphLayout.height / 2}
              rx={graphLayout.width * 0.31}
              ry={graphLayout.height * 0.42}
              transform={`rotate(23 ${graphLayout.width / 2} ${graphLayout.height / 2})`}
            />
            <path
              class="broken-axis"
              d={`M48 ${graphLayout.height * 0.73}L${graphLayout.width * 0.37} ${graphLayout.height * 0.32}M${graphLayout.width * 0.54} ${graphLayout.height * 0.66}L${graphLayout.width - 38} ${graphLayout.height * 0.2}`}
            />
          </g>
          <g class="ritual-machine" aria-hidden="true">
            <!-- The ghost word sits right of the heading, never behind it. -->
            <text
              class="ritual-machine-monument surface-watermark"
              x={graphLayout.width - 72}
              y="142"
              text-anchor="end"
            >
              {mode === "schema" ? "SCHEMA" : "STRUCTURE"}
            </text>
            <text class="ritual-machine-kicker" x="76" y="72">
              {ritualDefinition.alias.toUpperCase()} · AUTHORED RITUAL
            </text>
            <text class="ritual-machine-title" x="76" y="96">
              {mode === "schema" ? "SCHEMA MAP" : "STATIC PLAN"}
            </text>
            <text class="ritual-machine-subtitle" x="77" y="110">
              {graphNodes.length} SUMMONS · {rankColumns.length} RANKS · TRACE
              {resolvedEdgeStyle.toUpperCase()}
            </text>
            <text
              class="ritual-rail-inscription ingress-copy"
              x="26"
              y={graphLayout.height * 0.69}
              transform={`rotate(-90 26 ${graphLayout.height * 0.69})`}
            >
              AUTHORING SURFACE · STATIC PROJECTION
            </text>
            <text
              class="ritual-rail-inscription egress-copy"
              x={graphLayout.width - 20}
              y={graphLayout.height * 0.29}
              transform={`rotate(90 ${graphLayout.width - 20} ${graphLayout.height * 0.29})`}
            >
              TRACE {resolvedEdgeStyle.toUpperCase()} · NOT EXECUTION
            </text>

            <path
              class="machine-spine upper"
              d={`M48 148H${graphLayout.width * 0.2}l24 -24H${graphLayout.width * 0.44}l18 -18H${graphLayout.width * 0.7}l22 20H${graphLayout.width - 52}`}
            />
            <path
              class="machine-spine lower"
              d={`M86 ${graphLayout.height - 122}H${graphLayout.width * 0.31}l26 20H${graphLayout.width * 0.55}l18 -14H${graphLayout.width * 0.78}l24 -24H${graphLayout.width - 74}`}
            />
            <path
              class="machine-ingress"
              d={`M48 148v82l18 18v${graphLayout.height * 0.18}l-18 18v74`}
            />
            <path
              class="machine-egress"
              d={`M${graphLayout.width - 52} 126v66l18 18v${graphLayout.height * 0.24}l-18 18v84`}
            />

            <g class="machine-aperture">
              <circle
                cx={graphLayout.width / 2}
                cy={graphLayout.height / 2}
                r={Math.min(graphLayout.width, graphLayout.height) * 0.19}
              />
              <circle
                class="aperture-inner"
                cx={graphLayout.width / 2}
                cy={graphLayout.height / 2}
                r={Math.min(graphLayout.width, graphLayout.height) * 0.115}
              />
              <path
                class="aperture-diamond"
                d={`M${graphLayout.width / 2} ${graphLayout.height / 2 - 62}l62 62l-62 62l-62 -62Z`}
              />
              <circle
                class="aperture-core"
                cx={graphLayout.width / 2}
                cy={graphLayout.height / 2}
                r="6"
              />
            </g>

            {#each rankColumns as column (column.rank)}
              <g class="machine-rank-bus">
                <text
                  class="rank-monument"
                  x={column.x - 54}
                  y={graphLayout.height - 138}
                >
                  {String(column.rank).padStart(2, "0")}
                </text>
                <text
                  class="rank-inscription"
                  x={column.x + 9}
                  y="150"
                  transform={`rotate(90 ${column.x + 9} 150)`}
                >
                  <!-- The summon count lives in the Static Plan lens; at the
                       readable size the longer inscription reached the plates. -->
                  RANK {column.rank}
                </text>
                <path d={`M${column.x} 132V${graphLayout.height - 116}`} />
                <path
                  class="bus-cap"
                  d={`M${column.x - 18} 132h10l8 -8l8 8h10M${column.x - 14} ${graphLayout.height - 116}h28`}
                />
                <circle cx={column.x} cy="124" r="3.5" />
              </g>
            {/each}

            {#each graphNodes as node (node.name)}
              <g class="machine-node-cradle">
                <path
                  d={`M${node.x - 82} ${node.y - 34}h-12v68h12M${node.x + 82} ${node.y - 34}h12v68h-12`}
                />
                <path
                  class="cradle-crown"
                  d={`M${node.x - 38} ${node.y - 54}v-9h76v9M${node.x - 28} ${node.y + 54}v9h56v-9`}
                />
                <circle cx={node.x} cy={node.y - 63} r="2.5" />
              </g>
            {/each}
          </g>

          <g class="field-chassis" aria-hidden="true">
            <path
              class="chassis-outline"
              d={`M62 104H${graphLayout.width * 0.41}l18 -18H${graphLayout.width - 90}v44l18 18v${graphLayout.height - 266}l-22 22H${graphLayout.width * 0.58}l-16 -14H72V${graphLayout.height * 0.62 - 104}l-18 -18V132Z`}
            />
            <path
              class="chassis-rail upper"
              d={`M82 126H${graphLayout.width * 0.3}l12 -12H${graphLayout.width - 114}`}
            />
            <path
              class="chassis-rail lower"
              d={`M94 ${graphLayout.height - 118}H${graphLayout.width * 0.46}l14 12H${graphLayout.width - 98}`}
            />
            <g class="field-locus">
              <circle
                cx={graphLayout.width / 2}
                cy={graphLayout.height / 2}
                r="34"
              />
              <path
                d={`M${graphLayout.width / 2} ${graphLayout.height / 2 - 46}l46 46l-46 46l-46 -46Z`}
              />
              <circle
                class="locus-core"
                cx={graphLayout.width / 2}
                cy={graphLayout.height / 2}
                r="5"
              />
            </g>
            {#each rankColumns as column (column.rank)}
              <g class="rank-axis">
                <path d={`M${column.x} 112V${graphLayout.height - 112}`} />
                <path
                  class="rank-crown"
                  d={`M${column.x - 28} 112h18l10 -10l10 10h18M${column.x - 18} ${graphLayout.height - 112}h36`}
                />
                <circle cx={column.x} cy="102" r="3" />
                <text x={column.x} y="136">RANK {column.rank}</text>
              </g>
            {/each}
          </g>
          <path
            class="scaffold"
            d={`M80 92H${graphLayout.width - 80}M80 ${graphLayout.height - 92}H${graphLayout.width - 80}M180 60V${graphLayout.height - 60}M${graphLayout.width / 2} 38V${graphLayout.height - 38}M${graphLayout.width - 180} 60V${graphLayout.height - 60}`}
          />
          <circle
            class="scaffold ring"
            cx={graphLayout.width / 2}
            cy={graphLayout.height / 2}
            r={Math.min(graphLayout.width, graphLayout.height) * 0.38}
          />
          <circle
            class="scaffold ring"
            cx={graphLayout.width / 2}
            cy={graphLayout.height / 2}
            r={Math.min(graphLayout.width, graphLayout.height) * 0.275}
          />

          {#if mode === "schema"}
            <g class="schema-geometry">
              {#each rankColumns as column (column.rank)}
                <path
                  class:rank-focused={focusedRank === column.rank}
                  class:rank-muted={focusedRank !== undefined &&
                    focusedRank !== column.rank}
                  d={`M${column.x - 76} 86H${column.x + 76}V${graphLayout.height - 86}H${column.x - 76}Z`}
                />
                <text x={column.x - 60} y="108">RANK {column.rank}</text>
              {/each}
            </g>
            {#if expansionBasin}
              <g
                class="expansion-basin"
                aria-label="Derived expansion and gather basin"
              >
                <path
                  d={`M${expansionBasin.x + 16} ${expansionBasin.y}H${expansionBasin.x + expansionBasin.width - 22}l22 22V${expansionBasin.y + expansionBasin.height - 16}l-16 16H${expansionBasin.x}V${expansionBasin.y + 18}Z`}
                />
                <path
                  class="basin-inner"
                  d={`M${expansionBasin.x + 10} ${expansionBasin.y + 12}H${expansionBasin.x + expansionBasin.width - 28}l16 16V${expansionBasin.y + expansionBasin.height - 20}H${expansionBasin.x + 10}Z`}
                />
                <text x={expansionBasin.x + 22} y={expansionBasin.y + 28}>
                  EXPANSION / GATHER BASIN · {expansionBasin.members} MEMBERS
                </text>
              </g>
            {/if}
          {/if}

          <g class="edges">
            {#each ritualDefinition.edges as edge (`${edge.producer}:${edge.consumer}:${edge.order_only}`)}
              {@const path = edgePath(edge)}
              {#if path}
                <path class="edge-channel" d={path} />
                <path
                  class:order-only={edge.order_only}
                  class:value-edge={!edge.order_only}
                  d={path}
                />
              {/if}
            {/each}
            {#each ritualDefinition.relations as relation (`${relation.producer}:${relation.consumer}:${relation.kind}`)}
              {@const path = relationPath(relation)}
              {#if path}<path class="structural-relation" d={path} />{/if}
            {/each}
          </g>

          {#each graphNodes as node (node.name)}
            <g
              class:selected={selectedNodeName === node.name}
              class:entry={node.is_entry}
              class:template={node.is_template}
              class:rank-focused={mode === "schema" &&
                focusedRank === node.rank}
              class:rank-muted={mode === "schema" &&
                focusedRank !== undefined &&
                focusedRank !== node.rank}
              class="node"
              role="button"
              tabindex="0"
              aria-label={`Inspect ${node.name} authored ${groundedVocabulary ? "operation" : "Summon"}`}
              onclick={() => inspectNode(node.name)}
              onkeydown={(event) => {
                if (event.key === "Enter" || event.key === " ")
                  inspectNode(node.name);
              }}
            >
              {#if selectedNodeName === node.name}<path
                  class="outer-contour"
                  d={nodeOuterPath(node)}
                />{/if}
              <path class="node-chassis" d={nodeChassisPath(node)} />
              <path class="node-plate" d={nodePlatePath(node)} />
              <path class="node-engraving" d={nodeEngravingPath(node)} />
              <g
                class="node-port input"
                class:occupied={incomingCount(node.name) > 0}
              >
                <circle cx={node.x - nodePortX} cy={node.y} r="4" />
                <path d={`M${node.x - nodePortX - 12} ${node.y}h8`} />
              </g>
              <g
                class="node-port output"
                class:occupied={outgoingCount(node.name) > 0}
              >
                <circle cx={node.x + nodePortX} cy={node.y} r="4" />
                <path d={`M${node.x + nodePortX + 4} ${node.y}h8`} />
              </g>
              <text class="node-label" x={node.x} y={node.y - 4}
                >{node.name}</text
              >
              <text class="node-role" x={node.x} y={node.y + 10}
                >{nodeRole(node)} · RANK {node.rank}</text
              >
              <text class="node-ports" x={node.x} y={node.y + 21}
                >IN {incomingCount(node.name)} · OUT {outgoingCount(
                  node.name,
                )}</text
              >
              {#if node.is_entry}
                <path
                  class="entry-ward"
                  d={`M${node.x - 82} ${node.y - 42}h-12v84h12M${node.x - 94} ${node.y - 18}h-10v36h10`}
                />
                <path
                  class="entry-mark"
                  d={`M${node.x - 52} ${node.y - 29}h8v8h-8z`}
                />
              {/if}
            </g>
          {/each}
        </svg>

        {#if selected && selectedViewportPosition && inspectorVisible && !inspectorWard}
          {@render inspectorPanel(
            selected,
            `--node-x: ${selectedViewportPosition.x}%; --node-y: ${selectedViewportPosition.y}%; --node-top: ${selectedViewportTop}%;`,
          )}
        {/if}
      {/if}
    </section>

    <!--
      The instrument rail: Projection, Field Camera, one ward slot (pinned or
      expanded inspection, or one summoned lens) and the seals. Its flex
      layout places every instrument, so none can overlap another.
    -->
    <div class="instrument-rail">
      <div class="viewer-peripheral-rail" aria-hidden="true">
        <i class="rail-spine"></i>
        <i class="rail-locus locus-camera"></i>
        <i class="rail-locus locus-plan"></i>
        <i class="rail-locus locus-key"></i>
      </div>
      <section
        class="mode-anchor instrument frame-temple motif-rail-host motif-right"
        aria-label={groundedVocabulary
          ? "Workflow view mode"
          : "Ritual view mode"}
      >
        <FrameMotif kind="rail" />
        <span class="eyebrow">PROJECTION</span>
        <div class="mode-switch">
          <button
            class:active={mode === "structure"}
            type="button"
            onclick={() => activateMode("structure")}>STRUCTURE</button
          >
          <button
            class:active={mode === "schema"}
            type="button"
            onclick={() => activateMode("schema")}>SCHEMA</button
          >
          <button
            type="button"
            disabled
            title="Requires authoritative execution state">REALIZED</button
          >
          <button
            type="button"
            disabled
            title="Requires authoritative empirical measurements"
            >EMPIRICAL</button
          >
        </div>
      </section>
      <aside
        class="camera-instrument instrument frame-rail motif-rail-host motif-right"
        aria-label={groundedVocabulary
          ? "Workflow graph camera"
          : "Ritual graph camera"}
      >
        <FrameMotif kind="rail" />
        <span class="eyebrow">FIELD CAMERA</span>
        <div>
          <button
            type="button"
            onclick={() => zoomGraphBy(1 / 1.25)}
            aria-label="Zoom out">−</button
          >
          <strong>{graphCamera.zoom.toFixed(2)}×</strong>
          <button
            type="button"
            onclick={() => zoomGraphBy(1.25)}
            aria-label="Zoom in">+</button
          >
          <button class="fit-camera" type="button" onclick={resetGraphCamera}
            >FIT</button
          >
        </div>
        <small>WHEEL TO ZOOM · DRAG FIELD TO PAN</small>
        <div class="trace-control">
          <span>TRACE</span>
          <div role="radiogroup" aria-label="Connector routing style">
            {#each edgeRoutingChoices as choice (choice.id)}
              <button
                type="button"
                role="radio"
                title={choice.label}
                aria-label={choice.label}
                aria-checked={edgeRouting === choice.id}
                class:active={edgeRouting === choice.id}
                onclick={() => setEdgeRouting(choice.id)}>{choice.short}</button
              >
            {/each}
          </div>
          <small>
            {edgeRouting === "auto"
              ? `AUTO → ${resolvedEdgeStyle.toUpperCase()}`
              : "VIEW OVERRIDE"}
            · {edgeRoutingPersistence === "local" ? "LOCAL" : "SESSION"}
          </small>
        </div>
      </aside>
      <div class="rail-slot">
        {#if selected && inspectorVisible && inspectorWard}
          {@render inspectorPanel(selected, "")}
        {/if}
        {#if legendVisible}
          <aside class="legend instrument frame-ward">
            <div class="instrument-heading">
              <span class="eyebrow">
                {groundedVocabulary
                  ? "WORKFLOW KEY / STATIC"
                  : "RITUAL KEY / STATIC"}
              </span><button
                type="button"
                onclick={() => (legendVisible = false)}>DISMISS</button
              >
            </div>
            <div>
              <i class="sample cyan"></i><span>derived value-carrying edge</span
              >
            </div>
            <div>
              <i class="sample gold dashed"></i><span
                >derived order-only edge</span
              >
            </div>
            <div>
              <i class="sample structural"></i><span
                >expansion wiring relation</span
              >
            </div>
            <div>
              <i class="sample green box"></i><span>current UI selection</span>
            </div>
            {#if mode === "schema"}
              <div>
                <i class="sample rank"></i><span
                  >analyzer-derived topological rank</span
                >
              </div>
              {#if expansionBasin}
                <div>
                  <i class="sample basin"></i><span
                    >derived Expansion / Gather basin</span
                  >
                </div>
              {/if}
            {/if}
            <p>
              {groundedVocabulary
                ? "All graph structure comes from the host's validated static workflow projection."
                : "All graph structure comes from the host's validated static Ritual projection."}
            </p>
          </aside>
        {/if}
        {#if schemaLensVisible}
          <aside
            class="schema-lens instrument frame-ward"
            id="static-plan-lens"
          >
            <div class="instrument-heading">
              <span class="eyebrow">LENS / STATIC PLAN</span>
              <button type="button" onclick={() => (schemaLensVisible = false)}
                >DISMISS</button
              >
            </div>
            <strong
              >{mode === "schema"
                ? "STRUCTURAL PROJECTION"
                : "STRUCTURE"}</strong
            >
            <span>
              {graphNodes.length}
              {groundedVocabulary ? "operations" : "summons"}
              · {rankColumns.length} ranks · {ritualDefinition?.expansions
                .length ?? 0}
              expansions · {ritualDefinition?.gathers.length ?? 0} gathers
            </span>
            <div class="rank-register" aria-label="Topological rank isolation">
              {#each rankColumns as column (column.rank)}
                <button
                  type="button"
                  class:active={focusedRank === column.rank}
                  aria-pressed={mode === "schema" &&
                    focusedRank === column.rank}
                  onclick={() => focusRankFromStaticPlan(column.rank)}
                >
                  <b>R{column.rank}</b>
                  <small
                    >{graphNodes.filter((node) => node.rank === column.rank)
                      .length}</small
                  >
                </button>
              {/each}
            </div>
            <p>
              Rank strata and Expansion / Gather geometry are rebuilt from the
              validated plan. Select a rank to enter Schema projection and
              isolate its plates.
            </p>
          </aside>
        {/if}
      </div>
      <div class="rail-seals">
        <button
          type="button"
          class="hypillary-seal"
          class:active={hypillaryVisible}
          data-renderer={renderPolicy.instrumentGpu}
          aria-expanded={hypillaryVisible}
          aria-controls="hypillary-instrument"
          title="Whole-machine resource telemetry"
          aria-label={`${groundedVocabulary ? "Resource sphere" : "Hypillary"} live host resource telemetry instrument`}
          onclick={toggleHypillary}
        >
          <span class="hypillary-glyph" aria-hidden="true">
            <i class="ring ring-a"></i>
            <i class="ring ring-b"></i>
            <i class="ring ring-c"></i>
            <i class="hypillary-core"></i>
          </span>
          <span class="hypillary-copy">
            <strong
              >{groundedVocabulary ? "RESOURCE SPHERE" : "HYPILLARY"}</strong
            >
            <small>HOST RESOURCE TELEMETRY</small>
          </span>
          <b>{hypillaryVisible ? "LIVE" : "HOST"}</b>
        </button>
        <button
          type="button"
          class="schema-lens-seal"
          class:active={schemaLensVisible}
          aria-expanded={schemaLensVisible}
          aria-controls="static-plan-lens"
          onclick={toggleSchemaLens}
        >
          <span aria-hidden="true">◇</span>
          <strong>STATIC PLAN</strong>
          <small>{mode === "schema" ? "RANKS" : "STRUCTURE"}</small>
        </button>
        <button
          type="button"
          class="legend-seal"
          class:active={legendVisible}
          aria-expanded={legendVisible}
          onclick={toggleLegend}><span>◇</span>KEY</button
        >
      </div>
    </div>
    {#if hypillaryVisible}
      <HypillaryInstrument
        {groundedVocabulary}
        onDismiss={() => (hypillaryVisible = false)}
      />
    {/if}
    <aside class="attention-rail frame-split">
      <span class="status-gem"></span><strong>AUTHORED STRUCTURE</strong><span
        >workflow execution + empirical state absent · host telemetry separate</span
      >
    </aside>
  {/if}
</main>

<style>
  :global(*) {
    box-sizing: border-box;
  }
  :global(html) {
    background: #050709;
  }
  :global(body) {
    margin: 0;
    min-width: 980px;
    min-height: 100vh;
    background: #050709;
  }
  :global(button) {
    font: inherit;
  }

  .workstation {
    --ink: #e9e3d0;
    --muted: #77807c;
    --field: #050709;
    --plate: rgba(12, 15, 17, 0.96);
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
      radial-gradient(
        circle at 50% 46%,
        rgba(91, 49, 122, 0.09),
        transparent 31%
      ),
      radial-gradient(
        circle at 54% 50%,
        rgba(53, 123, 102, 0.055),
        transparent 25%
      ),
      var(--field);
    font-family: var(--font-display);
    letter-spacing: 0.045em;
  }
  .ambient-grid {
    position: absolute;
    inset: 0;
    opacity: 0.22;
    pointer-events: none;
    background-image:
      linear-gradient(rgba(232, 226, 207, 0.035) 1px, transparent 1px),
      linear-gradient(90deg, rgba(232, 226, 207, 0.035) 1px, transparent 1px);
    background-size: 64px 64px;
    mask-image: radial-gradient(circle at center, black 15%, transparent 88%);
  }
  .orbit {
    position: absolute;
    left: 50%;
    top: 50%;
    translate: -50% -50%;
    width: min(72vw, 930px);
    aspect-ratio: 1;
    border: 1px solid rgba(213, 184, 107, 0.13);
    border-radius: 50%;
    pointer-events: none;
  }
  .orbit::before,
  .orbit::after {
    content: "";
    position: absolute;
    inset: 13%;
    border: 1px solid rgba(170, 124, 255, 0.12);
    border-radius: 50%;
    transform: rotate(23deg) scaleY(0.64);
  }
  .orbit::after {
    inset: 25%;
    border-color: rgba(101, 217, 223, 0.09);
    transform: rotate(-31deg) scaleY(0.72);
  }
  .orbit-b {
    width: min(48vw, 630px);
    border-style: dashed;
    border-color: rgba(180, 240, 74, 0.075);
  }
  .axis-mark {
    position: absolute;
    left: 50%;
    translate: -50%;
    color: rgba(213, 184, 107, 0.55);
    font-size: 1.2rem;
  }
  .axis-top {
    top: 6.5%;
  }
  .axis-bottom {
    bottom: 4.5%;
  }

  .instrument {
    background: linear-gradient(
      135deg,
      rgba(18, 21, 23, 0.97),
      rgba(7, 9, 10, 0.94)
    );
    border: 1px solid rgba(213, 184, 107, 0.42);
    box-shadow:
      inset 0 0 0 1px rgba(232, 226, 207, 0.025),
      0 14px 34px rgba(0, 0, 0, 0.28);
    clip-path: polygon(0 0, calc(100% - 14px) 0, 100% 14px, 100% 100%, 0 100%);
  }
  .eyebrow {
    color: var(--cyan);
    font-size: 0.61rem;
    letter-spacing: 0.21em;
    text-transform: uppercase;
  }
  .machine {
    color: var(--muted);
    font: 0.59rem var(--font-mono);
    letter-spacing: 0.06em;
  }
  .instrument-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 8px;
    border-bottom: 1px solid rgba(213, 184, 107, 0.18);
  }
  .instrument-heading > strong {
    color: var(--gold);
    font-size: 0.58rem;
    letter-spacing: 0.12em;
  }
  .instrument-heading > strong.ok {
    color: var(--green);
  }
  .instrument-heading button {
    border: 1px solid rgba(232, 226, 207, 0.18);
    background: transparent;
    color: #929895;
    padding: 5px 8px;
    font-size: 0.59rem;
    letter-spacing: 0.12em;
    cursor: pointer;
  }

  .brand-anchor {
    position: absolute;
    z-index: 5;
    top: 24px;
    left: 28px;
    width: 310px;
    min-height: 72px;
    padding: 11px 15px;
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .brand-anchor .sigil {
    width: 45px;
    height: 45px;
    display: grid;
    place-items: center;
    border: 1px solid rgba(180, 240, 74, 0.35);
    color: var(--green);
    font-size: 1.4rem;
    transform: rotate(45deg);
  }
  .brand-anchor div {
    display: grid;
    gap: 2px;
  }
  .brand-anchor strong {
    font-family: var(--font-serif);
    font-weight: 400;
    font-size: 1.65rem;
    letter-spacing: 0.23em;
  }

  .navigation {
    position: absolute;
    z-index: 5;
    top: 120px;
    left: 28px;
    width: 220px;
    padding: 12px;
  }
  .navigation > .eyebrow {
    display: block;
    margin: 0 5px 10px;
  }
  .nav-row {
    width: 100%;
    border: 1px solid rgba(101, 217, 223, 0.23);
    background: rgba(5, 11, 14, 0.72);
    color: #a6b1b0;
    display: grid;
    grid-template-columns: 24px 1fr 18px;
    align-items: center;
    gap: 8px;
    padding: 10px 9px;
    margin-top: 5px;
    text-align: left;
    font-size: 0.68rem;
    letter-spacing: 0.13em;
    cursor: pointer;
  }
  .nav-row i {
    font-style: normal;
    text-align: right;
  }
  .nav-row.active {
    color: #d9f5df;
    border-color: rgba(180, 240, 74, 0.55);
    box-shadow: inset 3px 0 var(--green);
  }
  .nav-row:disabled {
    opacity: 0.36;
    cursor: not-allowed;
  }
  .nav-note {
    margin-top: 14px;
    padding: 12px 6px 2px;
    border-top: 1px solid rgba(213, 184, 107, 0.14);
    color: var(--cyan);
    font-size: 0.55rem;
    letter-spacing: 0.21em;
    line-height: 1.7;
  }

  .selection-field {
    position: absolute;
    z-index: 3;
    left: 50%;
    top: 49%;
    translate: -50% -50%;
    width: min(62vw, 850px);
    text-align: center;
    display: grid;
    justify-items: center;
  }
  .selection-sigil {
    position: relative;
    width: 92px;
    height: 74px;
    margin-bottom: 8px;
    display: grid;
    place-items: center;
    color: var(--gold);
  }
  .selection-sigil::before {
    content: "";
    position: absolute;
    width: 68px;
    height: 68px;
    border: 1px solid rgba(213, 184, 107, 0.33);
    transform: rotate(45deg);
  }
  .selection-sigil .triangle {
    font-size: 3rem;
    line-height: 1;
    opacity: 0.8;
  }
  .selection-sigil .core {
    position: absolute;
    color: var(--green);
    font-size: 0.7rem;
  }
  .center {
    color: var(--gold);
  }
  .selection-field h1 {
    margin: 8px 0 5px;
    font-family: var(--font-serif);
    font-weight: 400;
    font-size: clamp(2rem, 3.4vw, 3.7rem);
    letter-spacing: 0.015em;
    text-shadow: 0 0 24px rgba(232, 226, 207, 0.08);
  }
  .lede {
    max-width: 640px;
    margin: 0;
    color: #b8a7d7;
    font-family: var(--font-serif);
    font-size: 0.92rem;
    line-height: 1.55;
  }
  .fixture-disclaimer {
    margin-top: 9px;
    color: #626c69;
    font: 0.54rem var(--font-mono);
    letter-spacing: 0.14em;
  }
  .choice-row {
    width: 100%;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 18px;
    margin-top: 38px;
  }
  .choice {
    min-height: 122px;
    display: grid;
    grid-template-columns: 72px 1fr 24px;
    align-items: center;
    gap: 12px;
    padding: 18px 20px;
    background: linear-gradient(
      140deg,
      rgba(9, 19, 17, 0.96),
      rgba(5, 8, 10, 0.94)
    );
    color: var(--ink);
    border: 1px solid;
    text-align: left;
    clip-path: polygon(
      0 0,
      calc(100% - 20px) 0,
      100% 20px,
      100% calc(100% - 12px),
      calc(100% - 12px) 100%,
      0 100%
    );
  }
  .choice.project {
    border-color: rgba(180, 240, 74, 0.62);
    box-shadow:
      0 0 20px rgba(180, 240, 74, 0.08),
      inset 0 0 0 2px rgba(180, 240, 74, 0.06);
  }
  .choice.ritual {
    border-color: rgba(170, 124, 255, 0.66);
    box-shadow:
      0 0 20px rgba(170, 124, 255, 0.08),
      inset 0 0 0 2px rgba(170, 124, 255, 0.06);
  }
  .choice.chosen {
    filter: brightness(1.13);
  }
  .choice.locked {
    opacity: 0.62;
  }
  .choice-icon {
    width: 58px;
    height: 58px;
    display: grid;
    place-items: center;
    font-size: 2rem;
    border: 1px solid currentColor;
    color: var(--green);
    transform: rotate(45deg);
  }
  .ritual .choice-icon {
    color: var(--violet);
  }
  .choice-copy {
    display: grid;
    gap: 4px;
    min-width: 0;
  }
  .choice-copy small {
    color: var(--cyan);
    font-size: 0.53rem;
    letter-spacing: 0.16em;
  }
  .choice-copy strong {
    font-family: var(--font-serif);
    font-weight: 400;
    font-size: 1.25rem;
    letter-spacing: 0.02em;
  }
  .choice-copy span {
    color: #87908d;
    font-size: 0.57rem;
    letter-spacing: 0.12em;
  }
  .choice-copy .project-detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-mono);
    letter-spacing: 0.025em;
  }
  .choice b {
    justify-self: end;
    font-weight: 300;
    font-size: 1.65rem;
    color: currentColor;
  }
  .enter-workstation {
    margin-top: 20px;
    min-width: 330px;
    padding: 10px 28px;
    display: grid;
    gap: 3px;
    border: 1px solid rgba(180, 240, 74, 0.5);
    background: rgba(8, 19, 14, 0.88);
    color: var(--green);
    cursor: pointer;
    clip-path: polygon(
      10px 0,
      calc(100% - 10px) 0,
      100% 50%,
      calc(100% - 10px) 100%,
      10px 100%,
      0 50%
    );
  }
  .enter-workstation:disabled {
    /* Dimmed but legible: its caption says what entry still needs. */
    opacity: 0.72;
    cursor: not-allowed;
    border-color: rgba(232, 226, 207, 0.2);
    color: #858b88;
  }
  .enter-workstation span {
    font-size: 0.72rem;
    letter-spacing: 0.14em;
  }
  .enter-workstation small {
    font-size: 0.48rem;
    letter-spacing: 0.16em;
  }

  .resolution-stack {
    position: absolute;
    z-index: 6;
    right: 28px;
    top: 120px;
    width: 286px;
    display: grid;
    gap: 12px;
  }
  .ritual-availability {
    padding: 12px;
  }
  .ritual-availability p {
    margin: 8px 0 0;
    color: #8d9692;
    font: 0.59rem/1.5 var(--font-mono);
    letter-spacing: 0.025em;
  }
  .readout-row {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 1px;
    border-bottom: 1px solid rgba(232, 226, 207, 0.08);
    font-size: 0.59rem;
  }
  .readout-row span {
    color: #8b9591;
  }
  .readout-row b {
    color: var(--gold);
    font-weight: 400;
  }
  .readout-row b.good {
    color: var(--green);
  }
  .ritual-catalog {
    display: grid;
    gap: 5px;
    margin-top: 8px;
    max-height: 220px;
    overflow: auto;
  }
  .ritual-catalog button {
    width: 100%;
    display: grid;
    grid-template-columns: 1fr 20px;
    gap: 3px 8px;
    align-items: center;
    padding: 8px 9px;
    border: 1px solid rgba(170, 124, 255, 0.24);
    background: rgba(8, 8, 13, 0.72);
    color: #aeb5b1;
    text-align: left;
    cursor: pointer;
  }
  .ritual-catalog button:hover {
    border-color: rgba(170, 124, 255, 0.56);
  }
  .ritual-catalog button.selected {
    border-color: rgba(180, 240, 74, 0.58);
    box-shadow: inset 2px 0 var(--green);
  }
  .ritual-catalog button span {
    font: 0.66rem var(--font-serif);
    color: #ddd7c8;
  }
  .ritual-catalog button small {
    grid-column: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: #727c78;
    font: 0.49rem var(--font-mono);
  }
  .ritual-catalog button b {
    grid-column: 2;
    grid-row: 1 / span 2;
    justify-self: end;
    color: var(--violet);
    font-weight: 400;
  }
  .ritual-catalog button.selected b {
    color: var(--green);
  }
  .empty-catalog {
    display: grid;
    gap: 5px;
    margin-top: 8px;
    padding: 10px;
    border-left: 1px solid rgba(213, 184, 107, 0.42);
    background: rgba(213, 184, 107, 0.025);
  }
  .empty-catalog strong {
    color: var(--gold);
    font-size: 0.6rem;
    letter-spacing: 0.12em;
  }
  .empty-catalog span {
    color: #7e8783;
    font: 0.54rem/1.4 var(--font-mono);
  }
  .host-link {
    padding: 8px 10px;
    font-size: 0.62rem;
  }
  .host-link summary {
    color: var(--cyan);
    cursor: pointer;
    letter-spacing: 0.12em;
  }
  .selection-footnote {
    position: absolute;
    z-index: 4;
    left: 28px;
    bottom: 28px;
    width: 300px;
    padding: 12px 14px;
  }
  .selection-footnote p {
    margin: 6px 0 0;
    color: #7d8783;
    font: 0.56rem/1.35 var(--font-mono);
  }
  .selection-footnote strong {
    color: #b3bbb7;
  }

  .identity-anchor {
    position: absolute;
    z-index: 10;
    top: 24px;
    left: 28px;
    width: min(365px, 34vw);
    padding: 10px 14px;
    display: flex;
    gap: 11px;
    align-items: center;
  }
  .identity-anchor > div {
    display: grid;
    gap: 3px;
    min-width: 0;
  }
  .identity-anchor strong {
    font-size: 0.82rem;
    letter-spacing: 0.08em;
  }
  .identity-anchor .machine {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .back-seal {
    width: 30px;
    height: 34px;
    border: 1px solid rgba(180, 240, 74, 0.35);
    background: transparent;
    color: var(--green);
    cursor: pointer;
  }
  .mode-anchor {
    z-index: 10;
    padding: 10px 12px;
  }
  .mode-switch {
    display: flex;
    gap: 5px;
    margin-top: 7px;
  }
  .mode-switch button {
    flex: 1;
    border: 1px solid rgba(232, 226, 207, 0.18);
    background: transparent;
    color: #8c918e;
    padding: 5px 9px;
    font-size: 0.56rem;
    text-transform: uppercase;
    letter-spacing: 0.1em;
    cursor: pointer;
  }
  .mode-switch button.active {
    color: var(--green);
    border-color: rgba(180, 240, 74, 0.58);
    box-shadow: inset 0 -1px var(--green);
  }
  .mode-switch button:disabled {
    opacity: 0.28;
    cursor: not-allowed;
  }
  .ritual-field {
    position: absolute;
    inset: 9vh 7vw 10vh;
    min-height: 580px;
  }
  .graph {
    width: 100%;
    height: 100%;
    overflow: visible;
    color: var(--ink);
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  .graph.dragging {
    cursor: grabbing;
  }
  .micro-grid {
    color: var(--gold);
  }
  .scaffold {
    fill: none;
    stroke: rgba(213, 184, 107, 0.1);
    stroke-width: 1;
    stroke-dasharray: 2 12;
  }
  .scaffold.ring {
    stroke: rgba(170, 124, 255, 0.085);
    stroke-dasharray: 1 16;
  }
  .schema-geometry path {
    fill: rgba(213, 184, 107, 0.018);
    stroke: rgba(213, 184, 107, 0.3);
    stroke-width: 1;
    stroke-dasharray: 5 9;
  }
  .schema-geometry text {
    fill: rgba(213, 184, 107, 0.6);
    font: 11px var(--font-mono);
    letter-spacing: 2px;
  }
  .edges path {
    fill: none;
    stroke-width: 2;
  }
  .edges .value-edge {
    stroke: var(--cyan);
    opacity: 0.72;
  }
  .edges .order-only {
    stroke: var(--gold);
    stroke-dasharray: 8 7;
    opacity: 0.78;
  }
  .edges .structural-relation {
    stroke: rgba(233, 227, 208, 0.42);
    stroke-width: 1.2;
    stroke-dasharray: 2 8;
  }
  .node {
    cursor: pointer;
    outline: none;
  }
  .node-plate {
    fill: #0d1112;
    stroke: #56605d;
    stroke-width: 1.5;
  }
  .node.entry .node-plate {
    stroke: rgba(213, 184, 107, 0.72);
  }
  .node.template .node-plate {
    stroke: rgba(170, 124, 255, 0.62);
  }
  .node-label {
    fill: #d7d4c8;
    text-anchor: middle;
    font: 12px var(--font-mono);
    letter-spacing: 1px;
  }
  .node-role {
    fill: #737d79;
    text-anchor: middle;
    font: var(--graph-label-size) var(--font-mono);
    letter-spacing: 1.2px;
  }
  .entry-mark {
    fill: var(--gold);
    opacity: 0.8;
  }
  .outer-contour {
    fill: none;
    stroke: var(--green);
    stroke-width: 1.5;
  }
  .local-inspector {
    position: absolute;
    left: clamp(18%, calc(var(--node-x) + 5%), 66%);
    top: clamp(16%, calc(var(--node-y) - 8%), 64%);
    width: 250px;
    padding: 10px 12px;
    z-index: 8;
  }
  .local-inspector > strong {
    display: block;
    margin: 9px 0 4px;
    font: 1rem var(--font-serif);
    font-weight: 400;
  }
  .local-inspector p {
    margin: 0;
    color: #89928e;
    font: 0.57rem/1.5 var(--font-mono);
  }
  .static-readout {
    margin-top: 8px;
    padding: 9px;
    border-left: 1px solid rgba(101, 217, 223, 0.35);
    display: grid;
    gap: 4px;
    color: var(--cyan);
    font-size: 0.55rem;
  }
  .static-readout small {
    color: #747d79;
    line-height: 1.4;
  }
  .definition-state {
    position: absolute;
    left: 50%;
    top: 48%;
    translate: -50% -50%;
    width: min(520px, 62vw);
    padding: 18px 20px;
    display: grid;
    gap: 8px;
  }
  .definition-state strong {
    font: 1rem var(--font-serif);
    font-weight: 400;
    color: #d8d3c6;
  }
  .definition-state p {
    margin: 0;
    color: #84908b;
    font: 0.63rem/1.55 var(--font-mono);
  }
  .definition-state.refusal {
    border-color: rgba(255, 95, 104, 0.5);
  }
  .definition-state.refusal .eyebrow {
    color: var(--refusal);
  }
  .camera-instrument {
    z-index: 10;
    padding: 9px 10px;
  }
  .camera-instrument > div {
    display: grid;
    grid-template-columns: 28px 1fr 28px 42px;
    align-items: center;
    gap: 4px;
    margin-top: 7px;
  }
  .camera-instrument button {
    height: 26px;
    border: 1px solid rgba(101, 217, 223, 0.25);
    background: rgba(5, 11, 14, 0.72);
    color: var(--cyan);
    cursor: pointer;
  }
  .camera-instrument strong {
    color: var(--green);
    text-align: center;
    font: 0.62rem var(--font-mono);
    font-weight: 500;
  }
  .camera-instrument .fit-camera {
    color: var(--gold);
    border-color: rgba(213, 184, 107, 0.34);
    font-size: 0.49rem;
    letter-spacing: 0.08em;
  }
  .camera-instrument small {
    display: block;
    margin-top: 6px;
    color: #66706c;
    font: 0.46rem var(--font-mono);
    letter-spacing: 0.08em;
  }
  .legend-seal {
    z-index: 10;
    border: 1px solid rgba(170, 124, 255, 0.42);
    background: #090c0e;
    color: var(--violet);
    padding: 9px 12px;
    cursor: pointer;
    letter-spacing: 0.12em;
  }
  .legend-seal span {
    margin-right: 7px;
  }
  .legend {
    z-index: 12;
    padding: 12px;
  }
  .legend > div:not(.instrument-heading) {
    display: grid;
    grid-template-columns: 34px 1fr;
    gap: 8px;
    align-items: center;
    margin-top: 9px;
    color: #9ca4a1;
    font-size: 0.62rem;
  }
  .legend p {
    color: #68716e;
    font: 0.53rem/1.45 var(--font-mono);
  }
  .sample {
    display: block;
    width: 28px;
    border-top: 2px solid;
  }
  .sample.cyan {
    color: var(--cyan);
  }
  .sample.gold {
    color: var(--gold);
  }
  .sample.dashed {
    border-top-style: dashed;
  }
  .sample.structural {
    color: #a7aaa2;
    border-top-style: dotted;
  }
  .sample.green.box {
    height: 12px;
    border: 1px solid var(--green);
  }
  .schema-lens-seal {
    z-index: 11;
    min-height: 35px;
    display: grid;
    grid-template-columns: 18px 1fr;
    grid-template-rows: 1fr 1fr;
    align-items: center;
    column-gap: 7px;
    padding: 5px 10px 5px 8px;
    border: 0;
    border-top: 1px solid rgba(101, 217, 223, 0.3);
    border-bottom: 1px solid rgba(213, 184, 107, 0.18);
    background: rgba(5, 9, 10, 0.78);
    color: var(--cyan);
    cursor: pointer;
    text-align: left;
  }
  .schema-lens-seal::before {
    content: "";
    position: absolute;
    left: 0;
    top: -5px;
    bottom: -5px;
    border-left: 1px solid rgba(213, 184, 107, 0.46);
  }
  .schema-lens-seal > span {
    grid-row: 1 / span 2;
    color: var(--gold);
    font-size: 0.72rem;
  }
  .schema-lens-seal strong {
    align-self: end;
    font-size: 0.5rem;
    font-weight: 500;
    letter-spacing: 0.11em;
  }
  .schema-lens-seal small {
    align-self: start;
    color: #68716e;
    font: 0.43rem var(--font-mono);
    letter-spacing: 0.08em;
  }
  .schema-lens-seal.active {
    border-top-color: rgba(101, 217, 223, 0.62);
    color: #b7f2f4;
    box-shadow: inset 0 1px rgba(101, 217, 223, 0.08);
  }
  .schema-lens {
    padding: 10px 12px;
    display: grid;
    gap: 4px;
  }
  .schema-lens strong {
    color: #afb7b3;
    font-size: 0.65rem;
  }
  .schema-lens > span:last-child {
    color: #656e6a;
    font-size: 0.55rem;
  }
  .attention-rail {
    position: absolute;
    left: 50%;
    bottom: 26px;
    translate: -50%;
    display: flex;
    align-items: center;
    gap: 10px;
    color: #69726e;
    font-size: 0.52rem;
    letter-spacing: 0.12em;
  }
  .attention-rail strong {
    color: #8e9692;
    font-weight: 500;
  }
  .status-gem {
    width: 7px;
    height: 7px;
    border: 1px solid var(--cyan);
    transform: rotate(45deg);
  }

  @media (max-width: 1180px) {
    .navigation {
      width: 190px;
    }
    .resolution-stack {
      width: 250px;
    }
    .selection-field {
      width: min(58vw, 720px);
    }
    .choice-row {
      grid-template-columns: 1fr;
      width: min(520px, 100%);
    }
    .choice {
      min-height: 98px;
    }
    .selection-footnote {
      display: none;
    }
  }
</style>

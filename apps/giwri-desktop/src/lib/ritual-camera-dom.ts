import {
  fitRitualCamera,
  panRitualCamera,
  ritualCameraViewport,
  ritualWorldToViewportPercent,
  zoomRitualCamera,
  type RitualCameraBounds,
  type RitualCameraState,
} from "./ritual-camera";

interface DragState {
  pointerId: number;
  clientX: number;
  clientY: number;
}

interface InstalledCamera {
  bounds: RitualCameraBounds;
  camera: RitualCameraState;
  drag?: DragState;
}

const installed = new WeakMap<SVGSVGElement, InstalledCamera>();
const ZOOM_STEP = 1.18;
const KEYBOARD_PAN_FRACTION = 0.08;

function selectedNodeWorldPoint(svg: SVGSVGElement) {
  const label = svg.querySelector<SVGTextElement>(".node.selected .node-label");
  if (!label) return undefined;

  const x = label.x.baseVal[0]?.value;
  const y = label.y.baseVal[0]?.value;
  if (x === undefined || y === undefined) return undefined;

  return { x, y };
}

function syncInspector(svg: SVGSVGElement, state: InstalledCamera) {
  const field = svg.closest<HTMLElement>(".ritual-field");
  const inspector = field?.querySelector<HTMLElement>(".local-inspector");
  const point = selectedNodeWorldPoint(svg);
  if (!inspector || !point) return;

  const viewport = ritualCameraViewport(state.bounds, state.camera);
  const position = ritualWorldToViewportPercent(viewport, point.x, point.y);
  inspector.style.setProperty("--node-x", `${position.x}%`);
  inspector.style.setProperty("--node-y", `${position.y}%`);
}

function renderCamera(svg: SVGSVGElement, state: InstalledCamera) {
  const viewport = ritualCameraViewport(state.bounds, state.camera);
  svg.setAttribute(
    "viewBox",
    `${viewport.x} ${viewport.y} ${viewport.width} ${viewport.height}`,
  );
  svg.dataset.cameraZoom = viewport.zoom.toFixed(3);
  syncInspector(svg, state);
}

function screenAnchor(svg: SVGSVGElement, clientX: number, clientY: number) {
  const bounds = svg.getBoundingClientRect();
  return {
    x: (clientX - bounds.left) / Math.max(bounds.width, 1),
    y: (clientY - bounds.top) / Math.max(bounds.height, 1),
  };
}

function isNodeTarget(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(".node") !== null;
}

function installOnGraph(svg: SVGSVGElement) {
  if (installed.has(svg)) return;

  const sourceViewBox = svg.viewBox.baseVal;
  const bounds = {
    width: Math.max(sourceViewBox.width, 1),
    height: Math.max(sourceViewBox.height, 1),
  };
  const state: InstalledCamera = {
    bounds,
    camera: fitRitualCamera(bounds),
  };
  installed.set(svg, state);

  svg.tabIndex = 0;
  svg.setAttribute("aria-roledescription", "pannable Ritual graph viewport");
  svg.style.touchAction = "none";
  svg.style.cursor = "grab";

  const fit = () => {
    state.camera = fitRitualCamera(state.bounds);
    renderCamera(svg, state);
  };

  const zoom = (factor: number, anchor = { x: 0.5, y: 0.5 }) => {
    state.camera = zoomRitualCamera(
      state.bounds,
      state.camera,
      state.camera.zoom * factor,
      anchor,
    );
    renderCamera(svg, state);
  };

  svg.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      zoom(
        event.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP,
        screenAnchor(svg, event.clientX, event.clientY),
      );
    },
    { passive: false },
  );

  svg.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || isNodeTarget(event.target)) return;

    svg.setPointerCapture(event.pointerId);
    state.drag = {
      pointerId: event.pointerId,
      clientX: event.clientX,
      clientY: event.clientY,
    };
    svg.style.cursor = "grabbing";
  });

  svg.addEventListener("pointermove", (event) => {
    if (!state.drag || state.drag.pointerId !== event.pointerId) return;

    const rect = svg.getBoundingClientRect();
    const deltaX = event.clientX - state.drag.clientX;
    const deltaY = event.clientY - state.drag.clientY;
    state.camera = panRitualCamera(
      state.bounds,
      state.camera,
      deltaX,
      deltaY,
      rect.width,
      rect.height,
    );
    state.drag = {
      pointerId: event.pointerId,
      clientX: event.clientX,
      clientY: event.clientY,
    };
    renderCamera(svg, state);
  });

  const finishDrag = (event: PointerEvent) => {
    if (!state.drag || state.drag.pointerId !== event.pointerId) return;
    if (svg.hasPointerCapture(event.pointerId)) {
      svg.releasePointerCapture(event.pointerId);
    }
    state.drag = undefined;
    svg.style.cursor = "grab";
  };
  svg.addEventListener("pointerup", finishDrag);
  svg.addEventListener("pointercancel", finishDrag);

  svg.addEventListener("keydown", (event) => {
    const rect = svg.getBoundingClientRect();
    const horizontal = rect.width * KEYBOARD_PAN_FRACTION;
    const vertical = rect.height * KEYBOARD_PAN_FRACTION;

    if (event.key === "+" || event.key === "=") {
      event.preventDefault();
      zoom(ZOOM_STEP);
    } else if (event.key === "-") {
      event.preventDefault();
      zoom(1 / ZOOM_STEP);
    } else if (event.key === "0" || event.key === "Home") {
      event.preventDefault();
      fit();
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      state.camera = panRitualCamera(
        state.bounds,
        state.camera,
        horizontal,
        0,
        rect.width,
        rect.height,
      );
      renderCamera(svg, state);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      state.camera = panRitualCamera(
        state.bounds,
        state.camera,
        -horizontal,
        0,
        rect.width,
        rect.height,
      );
      renderCamera(svg, state);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      state.camera = panRitualCamera(
        state.bounds,
        state.camera,
        0,
        vertical,
        rect.width,
        rect.height,
      );
      renderCamera(svg, state);
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      state.camera = panRitualCamera(
        state.bounds,
        state.camera,
        0,
        -vertical,
        rect.width,
        rect.height,
      );
      renderCamera(svg, state);
    }
  });

  svg.addEventListener("click", () => {
    requestAnimationFrame(() => syncInspector(svg, state));
  });
  svg.addEventListener("focusin", () => {
    requestAnimationFrame(() => syncInspector(svg, state));
  });

  const selectionObserver = new MutationObserver(() => syncInspector(svg, state));
  selectionObserver.observe(svg, {
    subtree: true,
    attributes: true,
    attributeFilter: ["class"],
  });

  renderCamera(svg, state);
}

function discoverGraphs(root: ParentNode = document) {
  root.querySelectorAll<SVGSVGElement>("svg.graph").forEach(installOnGraph);
}

/**
 * Installs presentation-only pan/zoom behavior for Ritual graph SVGs.
 *
 * The controller only changes view geometry and contextual-instrument placement.
 * It never mutates authored Ritual structure or reports camera coordinates to the
 * GIWRI host. Each newly mounted graph starts fitted to its canonical static
 * projection and gets its own ephemeral camera state.
 */
export function installRitualCameraController(): () => void {
  discoverGraphs();

  const observer = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      for (const node of mutation.addedNodes) {
        if (!(node instanceof Element)) continue;
        if (node.matches("svg.graph")) installOnGraph(node as SVGSVGElement);
        discoverGraphs(node);
      }
    }
  });
  observer.observe(document.body, { subtree: true, childList: true });

  return () => observer.disconnect();
}

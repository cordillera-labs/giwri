export type UiIntensity = "subdued" | "ritual" | "deranged";

export interface PresentationFoundationTokens {
  field: string;
  plate: string;
  ink: string;
  muted: string;
  green: string;
  violet: string;
  gold: string;
  cyan: string;
  refusal: string;
}

export interface PresentationSemanticTokens {
  text: string;
  textMuted: string;
  selected: string;
  historical: string;
  authority: string;
  data: string;
  inspection: string;
  severe: string;
  structure: string;
}

export interface PresentationMaterialTokens {
  surfaceBackground: string;
  instrumentBorderAlpha: number;
  instrumentInsetAlpha: number;
  instrumentShadowAlpha: number;
  ornamentDisplay: "block" | "none";
  chamferSizePx: number;
  plateOpacity: number;
  structuralRailAlpha: number;
  ornamentOpacity: number;
  ceremonialTextureAlpha: number;
  contourGapPx: number;
}

/**
 * Rendering policy is the expression layer over one shared UI tree. It may
 * change how existing geometry is drawn, never which workflow state exists or
 * which interaction is available.
 */
export interface PresentationRenderPolicyTokens {
  vocabulary: "technical" | "lore";
  ambientField: "off" | "static" | "state-bound";
  instrumentGpu: "static" | "enabled";
  transitionMaterialization: "none" | "trace" | "particles";
  activeEdgeTreatment: "static" | "trace" | "energy";
}

/**
 * Pure presentation parameters for renderers. These values never decide that
 * an event/state exists; they only style an effect after authoritative UI or
 * GIWRI state requests one.
 */
export interface PresentationEffectTokens {
  ambientGridOpacity: number;
  ambientFieldOpacity: number;
  orbitOpacity: number;
  orbitHaloAlpha: number;
  instrumentHaloAlpha: number;
  selectionHaloAlpha: number;
  selectionHaloRadiusPx: number;
  selectionHaloFalloff: number;
  valueEdgeHaloAlpha: number;
  controlEdgeHaloAlpha: number;
  edgePulseSpeed: number;
  edgePulseWidthPx: number;
  fieldNoiseAmplitude: number;
  fieldNoiseScale: number;
  bloomContribution: number;
  distortionStrength: number;
  apparitionDurationMs: number;
  transitionParticleDensity: number;
  activeEdgeEnergy: number;
}

export interface PresentationTokens {
  foundation: PresentationFoundationTokens;
  semantic: PresentationSemanticTokens;
  material: PresentationMaterialTokens;
  effects: PresentationEffectTokens;
  policy: PresentationRenderPolicyTokens;
}

const foundation: PresentationFoundationTokens = {
  field: "#050709",
  plate: "#0d1112",
  ink: "#e9e3d0",
  muted: "#77807c",
  green: "#b4f04a",
  violet: "#aa7cff",
  gold: "#d5b86b",
  cyan: "#65d9df",
  refusal: "#ff5f68",
};

function semantics(
  overrides: Partial<PresentationSemanticTokens> = {},
): PresentationSemanticTokens {
  return {
    text: foundation.ink,
    textMuted: foundation.muted,
    selected: foundation.green,
    historical: foundation.violet,
    authority: foundation.gold,
    data: foundation.cyan,
    inspection: foundation.cyan,
    severe: foundation.refusal,
    structure: "#697471",
    ...overrides,
  };
}

const ritual: PresentationTokens = {
  foundation,
  semantic: semantics(),
  material: {
    surfaceBackground:
      "radial-gradient(circle at 50% 46%, rgba(91, 49, 122, 0.09), transparent 31%), radial-gradient(circle at 54% 50%, rgba(53, 123, 102, 0.055), transparent 25%), #050709",
    instrumentBorderAlpha: 0.42,
    instrumentInsetAlpha: 0.025,
    instrumentShadowAlpha: 0.28,
    ornamentDisplay: "block",
    chamferSizePx: 14,
    plateOpacity: 0.94,
    structuralRailAlpha: 0.38,
    ornamentOpacity: 0.72,
    ceremonialTextureAlpha: 0.12,
    contourGapPx: 6,
  },
  effects: {
    ambientGridOpacity: 0.2,
    ambientFieldOpacity: 0.3,
    orbitOpacity: 0.24,
    orbitHaloAlpha: 0,
    instrumentHaloAlpha: 0,
    selectionHaloAlpha: 0.3,
    selectionHaloRadiusPx: 3,
    selectionHaloFalloff: 0.72,
    valueEdgeHaloAlpha: 0.24,
    controlEdgeHaloAlpha: 0,
    edgePulseSpeed: 0.7,
    edgePulseWidthPx: 2,
    fieldNoiseAmplitude: 0.035,
    fieldNoiseScale: 1,
    bloomContribution: 0.18,
    distortionStrength: 0,
    apparitionDurationMs: 280,
    transitionParticleDensity: 0,
    activeEdgeEnergy: 0.22,
  },
  policy: {
    vocabulary: "lore",
    ambientField: "off",
    instrumentGpu: "enabled",
    transitionMaterialization: "trace",
    activeEdgeTreatment: "trace",
  },
};

export const presentationProfiles: Record<UiIntensity, PresentationTokens> = {
  subdued: {
    foundation: {
      ...foundation,
      violet: "#90859f",
      gold: "#b8b29d",
      cyan: "#8fc7ca",
    },
    semantic: semantics({
      historical: "#90859f",
      authority: "#b8b29d",
      data: "#8fc7ca",
      inspection: "#8fc7ca",
      structure: "#69716f",
    }),
    material: {
      surfaceBackground: "#070a0c",
      instrumentBorderAlpha: 0.24,
      instrumentInsetAlpha: 0.018,
      instrumentShadowAlpha: 0,
      ornamentDisplay: "none",
      chamferSizePx: 0,
      plateOpacity: 0.98,
      structuralRailAlpha: 0.18,
      ornamentOpacity: 0.08,
      ceremonialTextureAlpha: 0,
      contourGapPx: 2,
    },
    effects: {
      ambientGridOpacity: 0.07,
      ambientFieldOpacity: 0.08,
      orbitOpacity: 0.06,
      orbitHaloAlpha: 0,
      instrumentHaloAlpha: 0,
      selectionHaloAlpha: 0,
      selectionHaloRadiusPx: 0,
      selectionHaloFalloff: 1,
      valueEdgeHaloAlpha: 0,
      controlEdgeHaloAlpha: 0,
      edgePulseSpeed: 0,
      edgePulseWidthPx: 1,
      fieldNoiseAmplitude: 0,
      fieldNoiseScale: 1,
      bloomContribution: 0,
      distortionStrength: 0,
      apparitionDurationMs: 120,
      transitionParticleDensity: 0,
      activeEdgeEnergy: 0,
    },
    policy: {
      vocabulary: "technical",
      ambientField: "off",
      instrumentGpu: "static",
      transitionMaterialization: "none",
      activeEdgeTreatment: "static",
    },
  },
  ritual,
  deranged: {
    foundation,
    semantic: semantics(),
    material: {
      surfaceBackground:
        "radial-gradient(circle at 50% 44%, rgba(122, 54, 164, 0.17), transparent 34%), radial-gradient(circle at 52% 52%, rgba(61, 146, 111, 0.095), transparent 29%), #040608",
      instrumentBorderAlpha: 0.56,
      instrumentInsetAlpha: 0.035,
      instrumentShadowAlpha: 0.34,
      ornamentDisplay: "block",
      chamferSizePx: 14,
      plateOpacity: 0.9,
      structuralRailAlpha: 0.62,
      ornamentOpacity: 1,
      ceremonialTextureAlpha: 0.2,
      contourGapPx: 9,
    },
    effects: {
      ambientGridOpacity: 0.34,
      ambientFieldOpacity: 0.5,
      orbitOpacity: 0.32,
      orbitHaloAlpha: 0.1,
      instrumentHaloAlpha: 0.035,
      selectionHaloAlpha: 0.45,
      selectionHaloRadiusPx: 6,
      selectionHaloFalloff: 0.6,
      valueEdgeHaloAlpha: 0.32,
      controlEdgeHaloAlpha: 0.25,
      edgePulseSpeed: 1.15,
      edgePulseWidthPx: 2.5,
      fieldNoiseAmplitude: 0.085,
      fieldNoiseScale: 1.35,
      bloomContribution: 0.42,
      distortionStrength: 0.08,
      apparitionDurationMs: 620,
      transitionParticleDensity: 1,
      activeEdgeEnergy: 1,
    },
    policy: {
      vocabulary: "lore",
      ambientField: "state-bound",
      instrumentGpu: "enabled",
      transitionMaterialization: "particles",
      activeEdgeTreatment: "energy",
    },
  },
};

export interface GpuPresentationTokens {
  selectedRgba: readonly [number, number, number, number];
  historicalRgba: readonly [number, number, number, number];
  authorityRgba: readonly [number, number, number, number];
  dataRgba: readonly [number, number, number, number];
  effects: Readonly<PresentationEffectTokens>;
  policy: Readonly<PresentationRenderPolicyTokens>;
}

function hexToRgba(hex: string): [number, number, number, number] {
  const normalized = hex.replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(normalized)) {
    throw new Error(`GPU presentation color must be six-digit hex: ${hex}`);
  }
  return [
    Number.parseInt(normalized.slice(0, 2), 16) / 255,
    Number.parseInt(normalized.slice(2, 4), 16) / 255,
    Number.parseInt(normalized.slice(4, 6), 16) / 255,
    1,
  ];
}

export function resolvePresentationTokens(
  intensity: UiIntensity,
): PresentationTokens {
  return presentationProfiles[intensity];
}

export function resolveGpuPresentationTokens(
  intensity: UiIntensity,
): GpuPresentationTokens {
  const tokens = resolvePresentationTokens(intensity);
  return {
    selectedRgba: hexToRgba(tokens.semantic.selected),
    historicalRgba: hexToRgba(tokens.semantic.historical),
    authorityRgba: hexToRgba(tokens.semantic.authority),
    dataRgba: hexToRgba(tokens.semantic.data),
    effects: tokens.effects,
    policy: tokens.policy,
  };
}

const cssTokenWriters: ReadonlyArray<
  [string, (tokens: PresentationTokens) => string]
> = [
  ["--giwri-color-field", (t) => t.foundation.field],
  ["--giwri-color-plate", (t) => t.foundation.plate],
  ["--giwri-color-text", (t) => t.semantic.text],
  ["--giwri-color-text-muted", (t) => t.semantic.textMuted],
  ["--giwri-color-selected", (t) => t.semantic.selected],
  ["--giwri-color-historical", (t) => t.semantic.historical],
  ["--giwri-color-authority", (t) => t.semantic.authority],
  ["--giwri-color-data", (t) => t.semantic.data],
  ["--giwri-color-inspection", (t) => t.semantic.inspection],
  ["--giwri-color-severe", (t) => t.semantic.severe],
  ["--giwri-color-structure", (t) => t.semantic.structure],
  ["--giwri-surface-background", (t) => t.material.surfaceBackground],
  [
    "--giwri-instrument-border-alpha",
    (t) => String(t.material.instrumentBorderAlpha),
  ],
  [
    "--giwri-instrument-inset-alpha",
    (t) => String(t.material.instrumentInsetAlpha),
  ],
  [
    "--giwri-instrument-shadow-alpha",
    (t) => String(t.material.instrumentShadowAlpha),
  ],
  ["--giwri-ornament-display", (t) => t.material.ornamentDisplay],
  ["--giwri-chamfer-size", (t) => `${t.material.chamferSizePx}px`],
  ["--giwri-plate-opacity", (t) => String(t.material.plateOpacity)],
  [
    "--giwri-structural-rail-alpha",
    (t) => String(t.material.structuralRailAlpha),
  ],
  ["--giwri-ornament-opacity", (t) => String(t.material.ornamentOpacity)],
  [
    "--giwri-ceremonial-texture-alpha",
    (t) => String(t.material.ceremonialTextureAlpha),
  ],
  ["--giwri-contour-gap", (t) => `${t.material.contourGapPx}px`],
  ["--giwri-ambient-grid-opacity", (t) => String(t.effects.ambientGridOpacity)],
  [
    "--giwri-ambient-field-opacity",
    (t) => String(t.effects.ambientFieldOpacity),
  ],
  ["--giwri-orbit-opacity", (t) => String(t.effects.orbitOpacity)],
  ["--giwri-orbit-halo-alpha", (t) => String(t.effects.orbitHaloAlpha)],
  [
    "--giwri-instrument-halo-alpha",
    (t) => String(t.effects.instrumentHaloAlpha),
  ],
  ["--giwri-selection-halo-alpha", (t) => String(t.effects.selectionHaloAlpha)],
  [
    "--giwri-selection-halo-radius",
    (t) => `${t.effects.selectionHaloRadiusPx}px`,
  ],
  [
    "--giwri-value-edge-halo-alpha",
    (t) => String(t.effects.valueEdgeHaloAlpha),
  ],
  [
    "--giwri-control-edge-halo-alpha",
    (t) => String(t.effects.controlEdgeHaloAlpha),
  ],
  ["--giwri-apparition-duration", (t) => `${t.effects.apparitionDurationMs}ms`],
  [
    "--giwri-transition-particle-density",
    (t) => String(t.effects.transitionParticleDensity),
  ],
  ["--giwri-active-edge-energy", (t) => String(t.effects.activeEdgeEnergy)],
  [
    "--giwri-active-motion-play-state",
    (t) => (t.policy.activeEdgeTreatment === "static" ? "paused" : "running"),
  ],
  [
    "--giwri-active-edge-duration",
    (t) => `${t.policy.activeEdgeTreatment === "energy" ? 3.4 : 11}s`,
  ],
];

export function applyPresentationTokens(
  element: HTMLElement,
  intensity: UiIntensity,
): void {
  const tokens = resolvePresentationTokens(intensity);
  for (const [property, read] of cssTokenWriters) {
    element.style.setProperty(property, read(tokens));
  }
}

function isUiIntensity(value: string | null): value is UiIntensity {
  return value === "subdued" || value === "ritual" || value === "deranged";
}

function applyToTokenRoots(root: ParentNode): void {
  const roots: Element[] = [];
  if (root instanceof Element && root.matches("[data-intensity]"))
    roots.push(root);
  roots.push(...root.querySelectorAll("[data-intensity]"));
  for (const candidate of roots) {
    if (!(candidate instanceof HTMLElement)) continue;
    const intensity = candidate.getAttribute("data-intensity");
    if (isUiIntensity(intensity)) applyPresentationTokens(candidate, intensity);
  }
}

/**
 * Keeps DOM/SVG custom properties synchronized with the profile attribute that
 * Shell owns. A future WebGPU renderer should resolve the same profile through
 * resolveGpuPresentationTokens rather than reading CSS back from the DOM.
 */
export function installPresentationTokenRuntime(
  document: Document,
): () => void {
  applyToTokenRoots(document);
  const observer = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      if (mutation.type === "attributes") {
        applyToTokenRoots(mutation.target as Element);
      } else {
        for (const node of mutation.addedNodes) {
          if (node instanceof Element) applyToTokenRoots(node);
        }
      }
    }
  });
  observer.observe(document.documentElement, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["data-intensity"],
  });
  return () => observer.disconnect();
}

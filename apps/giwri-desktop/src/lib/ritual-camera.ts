export interface RitualCameraBounds {
  width: number;
  height: number;
}

export interface RitualCameraState {
  zoom: number;
  centerX: number;
  centerY: number;
}

export interface RitualCameraViewport {
  x: number;
  y: number;
  width: number;
  height: number;
  zoom: number;
}

/** Normalized viewport anchor where each axis is clamped to the inclusive range 0..1. */
export interface RitualCameraAnchor {
  x: number;
  y: number;
}

/** CSS-friendly screen position expressed in percentage points rather than 0..1 fractions. */
export interface RitualViewportPositionPercent {
  x: number;
  y: number;
}

export const RITUAL_CAMERA_MIN_ZOOM = 1;
export const RITUAL_CAMERA_MAX_ZOOM = 4;

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.min(Math.max(value, minimum), maximum);
}

function safeExtent(value: number): number {
  return Number.isFinite(value) && value > 0 ? value : 1;
}

export function fitRitualCamera(bounds: RitualCameraBounds): RitualCameraState {
  const width = safeExtent(bounds.width);
  const height = safeExtent(bounds.height);

  return {
    zoom: RITUAL_CAMERA_MIN_ZOOM,
    centerX: width / 2,
    centerY: height / 2,
  };
}

export function ritualCameraViewport(
  bounds: RitualCameraBounds,
  camera: RitualCameraState,
): RitualCameraViewport {
  const width = safeExtent(bounds.width);
  const height = safeExtent(bounds.height);
  const zoom = clamp(
    Number.isFinite(camera.zoom) ? camera.zoom : RITUAL_CAMERA_MIN_ZOOM,
    RITUAL_CAMERA_MIN_ZOOM,
    RITUAL_CAMERA_MAX_ZOOM,
  );
  const viewportWidth = width / zoom;
  const viewportHeight = height / zoom;
  const halfWidth = viewportWidth / 2;
  const halfHeight = viewportHeight / 2;
  const centerX = clamp(
    Number.isFinite(camera.centerX) ? camera.centerX : width / 2,
    halfWidth,
    Math.max(width - halfWidth, halfWidth),
  );
  const centerY = clamp(
    Number.isFinite(camera.centerY) ? camera.centerY : height / 2,
    halfHeight,
    Math.max(height - halfHeight, halfHeight),
  );

  return {
    x: centerX - halfWidth,
    y: centerY - halfHeight,
    width: viewportWidth,
    height: viewportHeight,
    zoom,
  };
}

export function zoomRitualCamera(
  bounds: RitualCameraBounds,
  camera: RitualCameraState,
  nextZoom: number,
  anchor: RitualCameraAnchor = { x: 0.5, y: 0.5 },
): RitualCameraState {
  const previousViewport = ritualCameraViewport(bounds, camera);
  const normalizedAnchor = {
    x: clamp(anchor.x, 0, 1),
    y: clamp(anchor.y, 0, 1),
  };
  const worldAnchorX =
    previousViewport.x + previousViewport.width * normalizedAnchor.x;
  const worldAnchorY =
    previousViewport.y + previousViewport.height * normalizedAnchor.y;
  const zoom = clamp(
    Number.isFinite(nextZoom) ? nextZoom : camera.zoom,
    RITUAL_CAMERA_MIN_ZOOM,
    RITUAL_CAMERA_MAX_ZOOM,
  );
  const nextWidth = safeExtent(bounds.width) / zoom;
  const nextHeight = safeExtent(bounds.height) / zoom;
  const proposed = {
    zoom,
    centerX:
      worldAnchorX - nextWidth * normalizedAnchor.x + nextWidth / 2,
    centerY:
      worldAnchorY - nextHeight * normalizedAnchor.y + nextHeight / 2,
  };
  const viewport = ritualCameraViewport(bounds, proposed);

  return {
    zoom: viewport.zoom,
    centerX: viewport.x + viewport.width / 2,
    centerY: viewport.y + viewport.height / 2,
  };
}

export function panRitualCamera(
  bounds: RitualCameraBounds,
  camera: RitualCameraState,
  screenDeltaX: number,
  screenDeltaY: number,
  screenWidth: number,
  screenHeight: number,
): RitualCameraState {
  const viewport = ritualCameraViewport(bounds, camera);
  const width = safeExtent(screenWidth);
  const height = safeExtent(screenHeight);
  const proposed = {
    zoom: viewport.zoom,
    centerX:
      viewport.x + viewport.width / 2 -
      (screenDeltaX / width) * viewport.width,
    centerY:
      viewport.y + viewport.height / 2 -
      (screenDeltaY / height) * viewport.height,
  };
  const nextViewport = ritualCameraViewport(bounds, proposed);

  return {
    zoom: nextViewport.zoom,
    centerX: nextViewport.x + nextViewport.width / 2,
    centerY: nextViewport.y + nextViewport.height / 2,
  };
}

export function ritualWorldToViewportPercent(
  viewport: RitualCameraViewport,
  worldX: number,
  worldY: number,
): RitualViewportPositionPercent {
  return {
    x: ((worldX - viewport.x) / viewport.width) * 100,
    y: ((worldY - viewport.y) / viewport.height) * 100,
  };
}

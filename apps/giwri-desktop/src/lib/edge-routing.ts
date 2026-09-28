export type EdgeRenderStyle = "free" | "round" | "bevel" | "hard";

export interface RoutePoint {
  x: number;
  y: number;
}

function pointAt(points: RoutePoint[], index: number): RoutePoint {
  const point = points[index];
  if (!point) {
    throw new RangeError(`route point ${index} is unavailable`);
  }
  return point;
}

function simplify(points: RoutePoint[]): RoutePoint[] {
  const out: RoutePoint[] = [];
  for (const point of points) {
    const previous = out[out.length - 1];
    if (previous && Math.hypot(previous.x - point.x, previous.y - point.y) < 0.01)
      continue;

    out.push(point);
    while (out.length >= 3) {
      const a = pointAt(out, out.length - 3);
      const b = pointAt(out, out.length - 2);
      const c = pointAt(out, out.length - 1);
      const cross =
        (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
      if (Math.abs(cross) < 0.01) out.splice(out.length - 2, 1);
      else break;
    }
  }
  return out;
}

function hardPath(points: RoutePoint[]): string {
  const route = simplify(points);
  if (route.length < 2) return "";
  return `M ${route.map((point) => `${point.x} ${point.y}`).join(" L ")}`;
}

function cornerPath(
  points: RoutePoint[],
  rounded: boolean,
  radius: number,
): string {
  const route = simplify(points);
  if (route.length < 2) return "";

  const first = pointAt(route, 0);
  let path = `M ${first.x} ${first.y}`;
  for (let index = 1; index < route.length - 1; index += 1) {
    const previous = pointAt(route, index - 1);
    const corner = pointAt(route, index);
    const next = pointAt(route, index + 1);
    const inbound = Math.hypot(corner.x - previous.x, corner.y - previous.y);
    const outbound = Math.hypot(next.x - corner.x, next.y - corner.y);
    const offset = Math.min(radius, inbound * 0.32, outbound * 0.32);
    const before = {
      x: corner.x + ((previous.x - corner.x) * offset) / Math.max(0.001, inbound),
      y: corner.y + ((previous.y - corner.y) * offset) / Math.max(0.001, inbound),
    };
    const after = {
      x: corner.x + ((next.x - corner.x) * offset) / Math.max(0.001, outbound),
      y: corner.y + ((next.y - corner.y) * offset) / Math.max(0.001, outbound),
    };

    path += ` L ${before.x} ${before.y}`;
    path += rounded
      ? ` Q ${corner.x} ${corner.y} ${after.x} ${after.y}`
      : ` L ${after.x} ${after.y}`;
  }
  const last = pointAt(route, route.length - 1);
  return `${path} L ${last.x} ${last.y}`;
}

export function renderRoute(
  points: RoutePoint[],
  style: EdgeRenderStyle,
): string {
  if (style === "hard") return hardPath(points);
  if (style === "round") return cornerPath(points, true, 11);
  if (style === "bevel") return cornerPath(points, false, 10);

  const route = simplify(points);
  if (route.length < 2) return "";
  if (route.length === 2) {
    const start = pointAt(route, 0);
    const end = pointAt(route, 1);
    const bend = Math.max(30, Math.abs(end.x - start.x) * 0.42);
    return `M${start.x} ${start.y}C${start.x + bend} ${start.y} ${end.x - bend} ${end.y} ${end.x} ${end.y}`;
  }

  const first = pointAt(route, 0);
  let path = `M ${first.x} ${first.y}`;
  for (let index = 0; index < route.length - 1; index += 1) {
    const previous = pointAt(route, Math.max(0, index - 1));
    const start = pointAt(route, index);
    const end = pointAt(route, index + 1);
    const next = pointAt(route, Math.min(route.length - 1, index + 2));
    const tension = 0.68 / 6;
    const controlA = {
      x: start.x + (end.x - previous.x) * tension,
      y: start.y + (end.y - previous.y) * tension,
    };
    const controlB = {
      x: end.x - (next.x - start.x) * tension,
      y: end.y - (next.y - start.y) * tension,
    };
    path += ` C ${controlA.x} ${controlA.y}, ${controlB.x} ${controlB.y}, ${end.x} ${end.y}`;
  }
  return path;
}

export function orthogonalGuide(
  start: RoutePoint,
  end: RoutePoint,
  detour: "horizontal" | "below" = "horizontal",
): RoutePoint[] {
  if (Math.abs(start.y - end.y) < 0.01) return [start, end];

  if (detour === "below") {
    const detourY = Math.max(start.y, end.y) + 58;
    return [
      start,
      { x: start.x, y: detourY },
      { x: end.x, y: detourY },
      end,
    ];
  }

  if (end.x > start.x + 48) {
    const middleX = (start.x + end.x) / 2;
    return [
      start,
      { x: middleX, y: start.y },
      { x: middleX, y: end.y },
      end,
    ];
  }

  const detourY = Math.min(start.y, end.y) - 72;
  return [
    start,
    { x: start.x + 34, y: start.y },
    { x: start.x + 34, y: detourY },
    { x: end.x - 34, y: detourY },
    { x: end.x - 34, y: end.y },
    end,
  ];
}

import type { HostTelemetryProbe } from "./host/bridge";

export interface HypillaryChannels {
  cpu: number | null;
  memory: number | null;
  network: number | null;
  gpu: number | null;
  workers: number | null;
}

export interface HypillaryProjection extends HypillaryChannels {
  networkBytesPerSecond: number | null;
}

type Lab = [number, number, number];

interface Curve {
  readonly zwCos: Float32Array;
  readonly zwSin: Float32Array;
  readonly wavePhase: Float32Array;
  readonly waveCos: Float32Array;
  readonly waveSin: Float32Array;
  readonly points: Float32Array;
  depth: number;
}

const SAMPLE_SEGMENTS = 52;
const SAMPLE_COUNT = SAMPLE_SEGMENTS + 1;
const TAU = Math.PI * 2;
const HALF_PI = Math.PI * 0.5;
const THIRD_TAU = TAU / 3;
const HALF_THIRD_TAU = THIRD_TAU * 0.5;
const TWO_OVER_PI = 2 / Math.PI;
const WAVE_RADIUS_INVERSE = 1 / 0.62;
const WAVE_LUT_SIZE = 1024;
const WAVE_LUT_SCALE = WAVE_LUT_SIZE / THIRD_TAU;
const NEUTRAL_FIBER_COUNT = 24;
const NETWORK_REFERENCE_BYTES_PER_SECOND = 1024 ** 3;

const sampleT = new Float64Array(SAMPLE_COUNT);
const sampleCos = new Float64Array(SAMPLE_COUNT);
const sampleSin = new Float64Array(SAMPLE_COUNT);

for (let index = 0; index < SAMPLE_COUNT; index += 1) {
  const theta = (index / SAMPLE_SEGMENTS) * TAU;
  sampleT[index] = theta;
  sampleCos[index] = Math.cos(theta);
  sampleSin[index] = Math.sin(theta);
}

export function projectHostTelemetry(
  sample: HostTelemetryProbe,
): HypillaryProjection {
  const cpu = finitePercent(sample.cpu_utilization_pct);

  const memory =
    sample.memory_total_bytes !== null &&
    sample.memory_total_bytes > 0 &&
    sample.memory_available_bytes !== null
      ? clamp(
          100 *
            (1 -
              sample.memory_available_bytes / sample.memory_total_bytes),
          0,
          100,
        )
      : null;

  const networkBytesPerSecond =
    sample.network_rx_bytes_per_sec !== null &&
    sample.network_tx_bytes_per_sec !== null
      ? sample.network_rx_bytes_per_sec + sample.network_tx_bytes_per_sec
      : null;

  const network =
    networkBytesPerSecond === null
      ? null
      : clamp(
          (100 *
            Math.log10(1 + networkBytesPerSecond / 1024)) /
            Math.log10(1 + NETWORK_REFERENCE_BYTES_PER_SECOND / 1024),
          0,
          100,
        );

  return {
    cpu,
    memory,
    network,
    gpu: finitePercent(sample.gpu_utilization_pct),
    workers: sample.workers,
    networkBytesPerSecond,
  };
}

export function formatByteRate(bytesPerSecond: number | null): string {
  if (bytesPerSecond === null) return "UNBOUND";
  if (bytesPerSecond < 1024) return `${bytesPerSecond.toFixed(0)} B/s`;
  if (bytesPerSecond < 1024 ** 2)
    return `${(bytesPerSecond / 1024).toFixed(1)} KiB/s`;
  if (bytesPerSecond < 1024 ** 3)
    return `${(bytesPerSecond / 1024 ** 2).toFixed(1)} MiB/s`;
  return `${(bytesPerSecond / 1024 ** 3).toFixed(2)} GiB/s`;
}

export class HypillaryRenderer {
  private readonly context: CanvasRenderingContext2D;
  private readonly resizeObserver: ResizeObserver;
  private readonly rotation = new Float64Array(12);
  private curves: Curve[] = [];
  private frameRequest = 0;
  private lastFrame = performance.now();
  private width = 1;
  private height = 1;
  private centerX = 0.5;
  private centerY = 0.5;
  private scale = 1;
  private ringRadius = 1;
  private yaw = 0.35;
  private pitch = -0.25;
  private zoom = 1;
  private dragging = false;
  private lastPointerX = 0;
  private lastPointerY = 0;
  private networkWave = 0;

  private readonly angles = {
    xy: 0,
    xz: 0,
    yz: 0,
    xw: 0,
    yw: 0,
    zw: 0,
  };

  private target: HypillaryChannels = {
    cpu: 0,
    memory: 0,
    network: 0,
    gpu: null,
    workers: null,
  };

  private smooth: {
    cpu: number;
    memory: number;
    network: number;
    gpu: number;
    workers: number;
  } = {
    cpu: 0,
    memory: 0,
    network: 0,
    gpu: 0,
    workers: 0,
  };

  constructor(private readonly canvas: HTMLCanvasElement) {
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Hypillary requires a Canvas 2D context");
    this.context = context;

    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(canvas);
    canvas.addEventListener("pointerdown", this.onPointerDown);
    canvas.addEventListener("pointerup", this.onPointerUp);
    canvas.addEventListener("pointercancel", this.onPointerUp);
    canvas.addEventListener("pointermove", this.onPointerMove);
    canvas.addEventListener("wheel", this.onWheel, { passive: false });

    this.resize();
    this.rebuildGeometry();
    this.frameRequest = requestAnimationFrame(this.frame);
  }

  setTelemetry(channels: HypillaryChannels): void {
    const rebuild =
      channels.network !== this.target.network ||
      channels.gpu !== this.target.gpu ||
      channels.workers !== this.target.workers;
    this.target = channels;
    if (rebuild) this.rebuildGeometry();
  }

  dispose(): void {
    cancelAnimationFrame(this.frameRequest);
    this.resizeObserver.disconnect();
    this.canvas.removeEventListener("pointerdown", this.onPointerDown);
    this.canvas.removeEventListener("pointerup", this.onPointerUp);
    this.canvas.removeEventListener("pointercancel", this.onPointerUp);
    this.canvas.removeEventListener("pointermove", this.onPointerMove);
    this.canvas.removeEventListener("wheel", this.onWheel);
  }

  private readonly onPointerDown = (event: PointerEvent): void => {
    this.dragging = true;
    this.lastPointerX = event.clientX;
    this.lastPointerY = event.clientY;
    this.canvas.setPointerCapture(event.pointerId);
  };

  private readonly onPointerUp = (): void => {
    this.dragging = false;
  };

  private readonly onPointerMove = (event: PointerEvent): void => {
    if (!this.dragging) return;
    this.yaw += (event.clientX - this.lastPointerX) * 0.006;
    this.pitch += (event.clientY - this.lastPointerY) * 0.006;
    this.lastPointerX = event.clientX;
    this.lastPointerY = event.clientY;
  };

  private readonly onWheel = (event: WheelEvent): void => {
    event.preventDefault();
    this.zoom = clamp(
      this.zoom * Math.exp(-event.deltaY * 0.001),
      0.55,
      2.2,
    );
    this.resize();
  };

  private resize(): void {
    const rect = this.canvas.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
    this.width = Math.max(1, rect.width);
    this.height = Math.max(1, rect.height);
    this.canvas.width = Math.round(this.width * dpr);
    this.canvas.height = Math.round(this.height * dpr);
    this.context.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.context.lineJoin = "round";
    this.context.lineCap = "round";
    this.centerX = this.width * 0.5;
    this.centerY = this.height * 0.51;
    const minDimension = Math.min(this.width, this.height);
    this.scale = minDimension * 0.56 * this.zoom;
    this.ringRadius = minDimension * 0.34 * this.zoom;
  }

  private rebuildGeometry(): void {
    const network = (this.target.network ?? 0) / 100;
    const gpu = (this.target.gpu ?? 0) / 100;
    const count =
      this.target.workers === null
        ? NEUTRAL_FIBER_COUNT
        : Math.round(clamp(3 + this.target.workers * 1.18, 4, 160));
    const networkScale = 0.24 * network;
    const next: Curve[] = [];

    for (let lineIndex = 0; lineIndex < count; lineIndex += 1) {
      const fraction = count <= 1 ? 0.5 : lineIndex / (count - 1);
      const alpha = 0.18 + fraction * (HALF_PI - 0.36);
      const beta = lineIndex * 2.3999632297;
      const gpuTwistBase = gpu * 4.2 * (fraction - 0.5);
      const gpuWavePhase = fraction * TAU;
      const zwCos = new Float32Array(SAMPLE_COUNT);
      const zwSin = new Float32Array(SAMPLE_COUNT);
      const wavePhase = new Float32Array(SAMPLE_COUNT);
      const waveCos = new Float32Array(WAVE_LUT_SIZE + 1);
      const waveSin = new Float32Array(WAVE_LUT_SIZE + 1);

      fillWaveTrigLut(alpha, networkScale, waveCos, waveSin);

      for (let sampleIndex = 0; sampleIndex < SAMPLE_COUNT; sampleIndex += 1) {
        const theta = numberAt(sampleT, sampleIndex);
        const twisted =
          beta +
          gpuTwistBase +
          gpu * 0.95 * Math.sin(theta * 2 + gpuWavePhase);
        const zw = theta + twisted;
        zwCos[sampleIndex] = Math.cos(zw);
        zwSin[sampleIndex] = Math.sin(zw);
        let phase = (theta - fraction * 0.42) % THIRD_TAU;
        if (phase < 0) phase += THIRD_TAU;
        wavePhase[sampleIndex] = phase;
      }

      next.push({
        zwCos,
        zwSin,
        wavePhase,
        waveCos,
        waveSin,
        points: new Float32Array(SAMPLE_COUNT * 2),
        depth: 0,
      });
    }

    this.curves = next;
  }

  private readonly frame = (now: number): void => {
    const dt = clamp((now - this.lastFrame) / 1000, 0, 0.05);
    this.lastFrame = now;

    this.smooth.cpu = smoothToward(this.smooth.cpu, this.target.cpu ?? 0, dt, 2.8);
    this.smooth.memory = smoothToward(
      this.smooth.memory,
      this.target.memory ?? 0,
      dt,
      1.7,
    );
    this.smooth.network = smoothToward(
      this.smooth.network,
      this.target.network ?? 0,
      dt,
      5,
    );
    this.smooth.gpu = smoothToward(
      this.smooth.gpu,
      this.target.gpu ?? 0,
      dt,
      2.4,
    );
    this.smooth.workers = smoothToward(
      this.smooth.workers,
      this.target.workers ?? 0,
      dt,
      1.2,
    );

    this.draw(dt);
    this.frameRequest = requestAnimationFrame(this.frame);
  };

  private draw(dt: number): void {
    const cpu = this.smooth.cpu / 100;
    const memory = this.smooth.memory / 100;
    const network = this.smooth.network / 100;
    const gpu = this.smooth.gpu / 100;
    const cpuSquared = cpu * cpu;

    const speedXY = 0.035 + cpu * 0.42 + cpuSquared * 1.35;
    const speedXZ = cpu * 0.24 + cpuSquared * 0.95;
    const workerContribution =
      this.target.workers === null ? 0 : (this.smooth.workers / 16) * 0.1;
    const speedYZ = cpu * 0.15 + cpuSquared * 0.68 + workerContribution;
    const speedXW = memory * 0.72;
    const speedYW = memory * 0.08;
    const speedZW = this.target.gpu === null ? 0 : gpu * 1.55;
    const waveSpeed = (0.2 + network * 4.8) * network;
    const perspective = 2.55 - 0.55 * memory;

    this.angles.xy += dt * speedXY;
    this.angles.xz += dt * speedXZ;
    this.angles.yz += dt * speedYZ;
    this.angles.xw += dt * speedXW;
    this.angles.yw += dt * speedYW;
    this.angles.zw += dt * speedZW;
    this.networkWave += dt * waveSpeed;

    const context = this.context;
    context.clearRect(0, 0, this.width, this.height);
    fillRotationTrig(this.angles, this.rotation);

    const frameScale = this.scale * (0.92 + 0.38 * memory * memory);
    const rotation = this.rotation;
    const yawCos = Math.cos(this.yaw);
    const yawSin = Math.sin(this.yaw);
    const pitchCos = Math.cos(this.pitch);
    const pitchSin = Math.sin(this.pitch);

    let networkWave = this.networkWave % THIRD_TAU;
    if (networkWave < 0) networkWave += THIRD_TAU;

    for (const curve of this.curves) {
      const points = curve.points;
      let depthSum = 0;

      for (let sampleIndex = 0; sampleIndex < SAMPLE_COUNT; sampleIndex += 1) {
        let phase = numberAt(curve.wavePhase, sampleIndex) - networkWave;
        if (phase < 0) phase += THIRD_TAU;
        const lutPosition = phase * WAVE_LUT_SCALE;
        const lutIndex = Math.floor(lutPosition);
        const fraction = lutPosition - lutIndex;
        const cosine =
          numberAt(curve.waveCos, lutIndex) +
          (numberAt(curve.waveCos, lutIndex + 1) - numberAt(curve.waveCos, lutIndex)) * fraction;
        const sine =
          numberAt(curve.waveSin, lutIndex) +
          (numberAt(curve.waveSin, lutIndex + 1) - numberAt(curve.waveSin, lutIndex)) * fraction;

        let x = cosine * numberAt(sampleCos, sampleIndex);
        let y = cosine * numberAt(sampleSin, sampleIndex);
        let z = sine * numberAt(curve.zwCos, sampleIndex);
        let w = sine * numberAt(curve.zwSin, sampleIndex);
        let first: number;
        let second: number;

        first = x;
        second = y;
        x = first * numberAt(rotation, 0) - second * numberAt(rotation, 1);
        y = first * numberAt(rotation, 1) + second * numberAt(rotation, 0);

        first = x;
        second = z;
        x = first * numberAt(rotation, 2) - second * numberAt(rotation, 3);
        z = first * numberAt(rotation, 3) + second * numberAt(rotation, 2);

        first = y;
        second = z;
        y = first * numberAt(rotation, 4) - second * numberAt(rotation, 5);
        z = first * numberAt(rotation, 5) + second * numberAt(rotation, 4);

        first = x;
        second = w;
        x = first * numberAt(rotation, 6) - second * numberAt(rotation, 7);
        w = first * numberAt(rotation, 7) + second * numberAt(rotation, 6);

        first = y;
        second = w;
        y = first * numberAt(rotation, 8) - second * numberAt(rotation, 9);
        w = first * numberAt(rotation, 9) + second * numberAt(rotation, 8);

        if (this.target.gpu !== null) {
          first = z;
          second = w;
          z = first * numberAt(rotation, 10) - second * numberAt(rotation, 11);
          w = first * numberAt(rotation, 11) + second * numberAt(rotation, 10);
        }

        const denominator = Math.max(0.12, perspective - w);
        const inverse = 1 / denominator;
        x *= inverse;
        y *= inverse;
        z *= inverse;

        const yawX = x * yawCos - z * yawSin;
        z = x * yawSin + z * yawCos;
        x = yawX;

        const pitchY = y * pitchCos - z * pitchSin;
        z = y * pitchSin + z * pitchCos;
        y = pitchY;

        const offset = sampleIndex * 2;
        points[offset] = this.centerX + x * frameScale;
        points[offset + 1] = this.centerY - y * frameScale;
        depthSum += z;
      }

      curve.depth = depthSum / SAMPLE_COUNT;
    }

    this.curves.sort((left, right) => left.depth - right.depth);

    const alpha =
      0.38 + 0.34 * clamp(cpu * 0.55 + network * 0.2 + gpu * 0.25, 0, 1);
    const lineWidth = 0.72 + Math.min(1.05, gpu * 0.65 + cpu * 0.25);
    const colors =
      this.target.gpu === null
        ? {
            inside: `rgb(196 205 198 / ${alpha * 0.72})`,
            outside: `rgb(92 71 118 / ${Math.min(1, alpha * 0.9)})`,
          }
        : canonicalColor(cpu, gpu, alpha);

    const radiusSquared = this.ringRadius * this.ringRadius;
    const loci: Array<{ x: number; y: number; alpha: number }> = [];

    context.lineWidth = lineWidth;

    for (const curve of this.curves) {
      const inside = new Path2D();
      const outside = new Path2D();
      const points = curve.points;
      let previousX = numberAt(points, 0);
      let previousY = numberAt(points, 1);
      let previousOutside =
        (previousX - this.centerX) ** 2 +
          (previousY - this.centerY) ** 2 >
        radiusSquared;

      (previousOutside ? outside : inside).moveTo(previousX, previousY);

      for (let offset = 2; offset < points.length; offset += 2) {
        const x = numberAt(points, offset);
        const y = numberAt(points, offset + 1);
        const currentOutside =
          (x - this.centerX) ** 2 + (y - this.centerY) ** 2 > radiusSquared;

        if (currentOutside === previousOutside) {
          (currentOutside ? outside : inside).lineTo(x, y);
        } else {
          const deltaX = x - previousX;
          const deltaY = y - previousY;
          const fromX = previousX - this.centerX;
          const fromY = previousY - this.centerY;
          const quadraticA = deltaX * deltaX + deltaY * deltaY;
          const quadraticB = 2 * (fromX * deltaX + fromY * deltaY);
          const quadraticC =
            fromX * fromX + fromY * fromY - radiusSquared;
          const discriminant = Math.max(
            0,
            quadraticB * quadraticB - 4 * quadraticA * quadraticC,
          );
          const root = Math.sqrt(discriminant);
          let crossing =
            (-quadraticB + (previousOutside ? -root : root)) /
            (2 * quadraticA);
          if (!(crossing >= 0 && crossing <= 1)) {
            crossing =
              (-quadraticB + (previousOutside ? root : -root)) /
              (2 * quadraticA);
          }
          crossing = clamp(crossing, 0, 1);
          const crossX = previousX + deltaX * crossing;
          const crossY = previousY + deltaY * crossing;

          (previousOutside ? outside : inside).lineTo(crossX, crossY);
          (currentOutside ? outside : inside).moveTo(crossX, crossY);
          (currentOutside ? outside : inside).lineTo(x, y);

          const severity = clamp((memory - 0.68) / 0.32, 0, 1);
          const eased = severity * severity * (3 - 2 * severity);
          loci.push({
            x: crossX,
            y: crossY,
            alpha: 0.07 + 0.72 * eased,
          });
          previousOutside = currentOutside;
        }

        previousX = x;
        previousY = y;
      }

      context.strokeStyle = colors.inside;
      context.stroke(inside);
      context.strokeStyle = colors.outside;
      context.stroke(outside);
    }

    const memorySeverity = clamp((memory - 0.68) / 0.32, 0, 1);
    if (memorySeverity > 0.002 && loci.length > 0) {
      context.save();
      context.globalCompositeOperation = "lighter";
      context.fillStyle = "rgb(255 238 195 / 0.72)";
      for (const locus of loci) {
        context.globalAlpha = locus.alpha;
        context.beginPath();
        context.arc(locus.x, locus.y, 1.6 + locus.alpha * 2.2, 0, TAU);
        context.fill();
      }
      context.restore();
    }

    context.strokeStyle = "rgb(240 200 107 / 0.42)";
    context.lineWidth = 0.9;
    context.beginPath();
    context.arc(
      this.centerX,
      this.centerY,
      this.ringRadius,
      0,
      TAU,
    );
    context.stroke();
  }
}

function numberAt(values: ArrayLike<number>, index: number): number {
  const value = values[index];
  if (value === undefined) {
    throw new RangeError(`Hypillary numeric index ${index} is out of bounds`);
  }
  return value;
}

function finitePercent(value: number | null): number | null {
  return value === null || !Number.isFinite(value)
    ? null
    : clamp(value, 0, 100);
}

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.max(minimum, Math.min(maximum, value));
}

function mix(left: number, right: number, amount: number): number {
  return left + (right - left) * amount;
}

function smoothToward(
  current: number,
  target: number,
  deltaSeconds: number,
  rate: number,
): number {
  return mix(current, target, 1 - Math.exp(-rate * deltaSeconds));
}

function triangleFast(value: number): number {
  let wrapped = (value + Math.PI) % TAU;
  if (wrapped < 0) wrapped += TAU;
  wrapped -= Math.PI;
  const absolute = Math.abs(wrapped);
  const quadrant = absolute <= HALF_PI ? absolute : Math.PI - absolute;
  return TWO_OVER_PI * (wrapped < 0 ? -quadrant : quadrant);
}

function fillWaveTrigLut(
  alpha: number,
  networkScale: number,
  cosine: Float32Array,
  sine: Float32Array,
): void {
  for (let index = 0; index <= WAVE_LUT_SIZE; index += 1) {
    const phase = (index / WAVE_LUT_SIZE) * THIRD_TAU;
    const delta = phase > HALF_THIRD_TAU ? phase - THIRD_TAU : phase;
    const absolute = Math.abs(delta);
    let wave = 0;
    if (absolute < 0.62) {
      const envelope = 1 - absolute * WAVE_RADIUS_INVERSE;
      wave = envelope ** 1.35 * triangleFast(delta * 6.5);
    }
    const adjusted = clamp(
      alpha + networkScale * wave,
      0.06,
      HALF_PI - 0.06,
    );
    cosine[index] = Math.cos(adjusted);
    sine[index] = Math.sin(adjusted);
  }
}

function fillRotationTrig(
  angles: {
    xy: number;
    xz: number;
    yz: number;
    xw: number;
    yw: number;
    zw: number;
  },
  rotation: Float64Array,
): void {
  numberAt(rotation, 0) = Math.cos(angles.xy);
  numberAt(rotation, 1) = Math.sin(angles.xy);
  numberAt(rotation, 2) = Math.cos(angles.xz);
  numberAt(rotation, 3) = Math.sin(angles.xz);
  numberAt(rotation, 4) = Math.cos(angles.yz);
  numberAt(rotation, 5) = Math.sin(angles.yz);
  numberAt(rotation, 6) = Math.cos(angles.xw);
  numberAt(rotation, 7) = Math.sin(angles.xw);
  numberAt(rotation, 8) = Math.cos(angles.yw);
  numberAt(rotation, 9) = Math.sin(angles.yw);
  numberAt(rotation, 10) = Math.cos(angles.zw);
  numberAt(rotation, 11) = Math.sin(angles.zw);
}

function canonicalColor(
  cpu: number,
  gpu: number,
  alpha: number,
): { inside: string; outside: string } {
  const parameters = {
    gpuCool: 114,
    balanced: 193,
    cpuCool: 233,
    curve: 0.8,
    warnStart: 0.76,
    warnSoft: 0.5,
    cpuWarn: 348,
    cpuMid: 316,
    gpuWarn: 65,
    gpuMid: 26,
    owner: 10,
    chromaKeep: 1,
    whiteStart: 0.83,
    whiteSoft: 0.3,
    whiteLight: 98,
  };

  const green = srgbToOklab(hslToRgb(parameters.gpuCool, 96, 58));
  const cyan = srgbToOklab(hslToRgb(parameters.balanced, 96, 57));
  const blue = srgbToOklab(hslToRgb(parameters.cpuCool, 96, 57));

  const sum = cpu + gpu;
  const dominance = sum > 0.0001 ? (cpu - gpu) / sum : 0;
  const position = (dominance + 1) / 2;

  let base: Lab;
  if (position <= 0.5) {
    const amount = (position * 2) ** parameters.curve;
    base = labMix(green, cyan, smoothStep(amount));
  } else {
    const amount = ((position - 0.5) * 2) ** parameters.curve;
    base = labMix(cyan, blue, smoothStep(amount));
  }

  const cpuCompensation = smoothStep(clamp(gpu / 0.72, 0, 1));
  const gpuCompensation = smoothStep(clamp(cpu / 0.72, 0, 1));
  const cpuHue = shortestHue(
    parameters.cpuWarn,
    parameters.cpuMid,
    cpuCompensation,
  );
  const gpuHue = shortestHue(
    parameters.gpuWarn,
    parameters.gpuMid,
    gpuCompensation,
  );
  const cpuProjection = srgbToOklab(hslToRgb(cpuHue, 98, 65));
  const gpuProjection = srgbToOklab(hslToRgb(gpuHue, 98, 67));
  const whiteProjection = srgbToOklab(
    hslToRgb(0, 0, parameters.whiteLight),
  );

  const cpuHigh = smoothWindow(
    cpu,
    parameters.warnStart,
    parameters.warnSoft,
  );
  const gpuHigh = smoothWindow(
    gpu,
    parameters.warnStart,
    parameters.warnSoft,
  );
  const warningAmount = 1 - (1 - cpuHigh) * (1 - gpuHigh);
  const cpuOwner = softSign(cpu - gpu, parameters.owner);
  const cpuRaw = cpuHigh * (0.25 + 0.75 * cpuOwner);
  const gpuRaw = gpuHigh * (0.25 + 0.75 * (1 - cpuOwner));
  const rawSum = cpuRaw + gpuRaw;
  let cpuWeight =
    rawSum > 1e-8 ? warningAmount * (cpuRaw / rawSum) : 0;
  let gpuWeight =
    rawSum > 1e-8 ? warningAmount * (gpuRaw / rawSum) : 0;
  let baseWeight = 1 - warningAmount;

  const whiteWeight = smoothWindow(
    Math.min(cpu, gpu),
    parameters.whiteStart,
    parameters.whiteSoft,
  );
  const retain = 1 - whiteWeight;
  baseWeight *= retain;
  cpuWeight *= retain;
  gpuWeight *= retain;

  let lab = labWeighted([
    [base, baseWeight],
    [cpuProjection, cpuWeight],
    [gpuProjection, gpuWeight],
    [whiteProjection, whiteWeight],
  ]);

  const chromaticWeight = baseWeight + cpuWeight + gpuWeight;
  if (chromaticWeight > 1e-7) {
    const sourceChroma =
      (labChroma(base) * baseWeight +
        labChroma(cpuProjection) * cpuWeight +
        labChroma(gpuProjection) * gpuWeight) /
      chromaticWeight;
    const currentChroma = Math.hypot(lab[1], lab[2]);
    const targetChroma = sourceChroma * (1 - whiteWeight);
    const desired = mix(
      currentChroma,
      targetChroma,
      parameters.chromaKeep,
    );
    if (currentChroma > 1e-6) {
      const scale = Math.min(2.5, desired / currentChroma);
      lab = [lab[0], lab[1] * scale, lab[2] * scale];
    }
  }

  const rgb = oklabToSrgb(lab);
  const red = Math.round(rgb[0]);
  const greenChannel = Math.round(rgb[1]);
  const blueChannel = Math.round(rgb[2]);

  return {
    inside: `rgb(${red} ${greenChannel} ${blueChannel} / ${alpha})`,
    outside: `rgb(${255 - red} ${255 - greenChannel} ${255 - blueChannel} / ${Math.min(1, alpha + 0.16)})`,
  };
}

function normHue(value: number): number {
  return ((value % 360) + 360) % 360;
}

function smoothStep(value: number): number {
  return value * value * (3 - 2 * value);
}

function softSign(value: number, steepness: number): number {
  return 0.5 + 0.5 * Math.tanh((value * steepness) / 2);
}

function smoothWindow(
  value: number,
  start: number,
  softness: number,
): number {
  const half = Math.max(0.001, softness * 0.5);
  const amount = clamp((value - (start - half)) / (2 * half), 0, 1);
  return amount ** 3 * (amount * (amount * 6 - 15) + 10);
}

function shortestHue(left: number, right: number, amount: number): number {
  const delta = ((normHue(right) - normHue(left) + 540) % 360) - 180;
  return normHue(left + delta * amount);
}

function hslToRgb(hue: number, saturation: number, lightness: number): Lab {
  const h = normHue(hue);
  const s = saturation / 100;
  const l = lightness / 100;
  const chroma = (1 - Math.abs(2 * l - 1)) * s;
  const sector = h / 60;
  const x = chroma * (1 - Math.abs((sector % 2) - 1));
  let red = 0;
  let green = 0;
  let blue = 0;

  if (sector < 1) {
    red = chroma;
    green = x;
  } else if (sector < 2) {
    red = x;
    green = chroma;
  } else if (sector < 3) {
    green = chroma;
    blue = x;
  } else if (sector < 4) {
    green = x;
    blue = chroma;
  } else if (sector < 5) {
    red = x;
    blue = chroma;
  } else {
    red = chroma;
    blue = x;
  }

  const match = l - chroma / 2;
  return [
    (red + match) * 255,
    (green + match) * 255,
    (blue + match) * 255,
  ];
}

function srgbToOklab(rgb: Lab): Lab {
  const [red, green, blue] = rgb.map((value) => {
    const channel = clamp(value / 255, 0, 1);
    return channel <= 0.04045
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4;
  }) as Lab;

  const light =
    0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue;
  const medium =
    0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue;
  const short =
    0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue;

  const lightRoot = Math.cbrt(light);
  const mediumRoot = Math.cbrt(medium);
  const shortRoot = Math.cbrt(short);

  return [
    0.2104542553 * lightRoot +
      0.793617785 * mediumRoot -
      0.0040720468 * shortRoot,
    1.9779984951 * lightRoot -
      2.428592205 * mediumRoot +
      0.4505937099 * shortRoot,
    0.0259040371 * lightRoot +
      0.7827717662 * mediumRoot -
      0.808675766 * shortRoot,
  ];
}

function oklabToSrgb(lab: Lab): Lab {
  const [lightness, a, b] = lab;
  const lightRoot =
    lightness + 0.3963377774 * a + 0.2158037573 * b;
  const mediumRoot =
    lightness - 0.1055613458 * a - 0.0638541728 * b;
  const shortRoot =
    lightness - 0.0894841775 * a - 1.291485548 * b;

  const light = lightRoot ** 3;
  const medium = mediumRoot ** 3;
  const short = shortRoot ** 3;

  const red =
    4.0767416621 * light -
    3.3077115913 * medium +
    0.2309699292 * short;
  const green =
    -1.2684380046 * light +
    2.6097574011 * medium -
    0.3413193965 * short;
  const blue =
    -0.0041960863 * light -
    0.7034186147 * medium +
    1.707614701 * short;

  const encode = (value: number): number => {
    const channel = clamp(value, 0, 1);
    return (
      255 *
      (channel <= 0.0031308
        ? 12.92 * channel
        : 1.055 * channel ** (1 / 2.4) - 0.055)
    );
  };

  return [encode(red), encode(green), encode(blue)];
}

function labMix(left: Lab, right: Lab, amount: number): Lab {
  return [
    mix(left[0], right[0], amount),
    mix(left[1], right[1], amount),
    mix(left[2], right[2], amount),
  ];
}

function labChroma(color: Lab): number {
  return Math.hypot(color[1], color[2]);
}

function labWeighted(items: Array<[Lab, number]>): Lab {
  let lightness = 0;
  let a = 0;
  let b = 0;
  let weight = 0;

  for (const [color, itemWeight] of items) {
    lightness += color[0] * itemWeight;
    a += color[1] * itemWeight;
    b += color[2] * itemWeight;
    weight += itemWeight;
  }

  return weight > 0
    ? [lightness / weight, a / weight, b / weight]
    : [0, 0, 0];
}

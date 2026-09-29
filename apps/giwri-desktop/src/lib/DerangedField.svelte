<script lang="ts">
  import { onMount } from "svelte";
  import { resolveGpuPresentationTokens } from "./presentation-tokens";
  import type { UiIntensity } from "./presentation-tokens";

  type FieldMode = "off" | "preview" | "workstation";
  type FieldPresentation = {
    mode: FieldMode;
    intensity: UiIntensity;
  };

  let canvas: HTMLCanvasElement;
  let gpuTokens = resolveGpuPresentationTokens("deranged");

  onMount(() => {
    const context = canvas.getContext("webgl2", {
      alpha: true,
      antialias: false,
      powerPreference: "high-performance",
    });
    if (!context) return;
    const gl: WebGL2RenderingContext = context;

    const vertexSource = `#version 300 es
      precision highp float;
      out vec2 v_uv;
      void main() {
        vec2 point = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
        v_uv = point * 0.5;
        gl_Position = vec4(point - 1.0, 0.0, 1.0);
      }
    `;

    const fragmentSource = `#version 300 es
      precision highp float;
      in vec2 v_uv;
      out vec4 out_color;

      uniform vec2 u_resolution;
      uniform float u_time;
      uniform float u_strength;
      uniform float u_noise;
      uniform vec3 u_green;
      uniform vec3 u_violet;
      uniform vec3 u_gold;
      uniform vec3 u_cyan;

      float hash(vec2 point) {
        return fract(sin(dot(point, vec2(127.1, 311.7))) * 43758.5453123);
      }

      void main() {
        vec2 point = v_uv - 0.5;
        point.x *= u_resolution.x / max(u_resolution.y, 1.0);

        float radius = length(point);
        float angle = atan(point.y, point.x);
        float drift = u_time * 0.12;

        float ringA = 1.0 - smoothstep(0.010, 0.020, abs(radius - 0.255));
        float ringB = 1.0 - smoothstep(0.008, 0.018, abs(radius - 0.405));
        float orbit = 0.5 + 0.5 * sin(angle * 7.0 + drift + radius * 14.0);
        float spokes = pow(max(0.0, cos(angle * 5.0 - drift * 0.35)), 18.0);
        float triangle = abs(point.y + 0.19 - abs(point.x) * 0.58);
        float triangleLine = 1.0 - smoothstep(0.006, 0.017, triangle);
        float lattice = 1.0 - smoothstep(
          0.985,
          1.0,
          sin((point.x + point.y) * 31.0) * sin((point.x - point.y) * 31.0)
        );
        float grain = (hash(floor((point + 1.0) * 220.0)) - 0.5) * u_noise;

        vec3 color = vec3(0.0);
        color += u_violet * ringB * (0.10 + orbit * 0.10);
        color += u_gold * ringA * 0.13;
        color += u_green * triangleLine * 0.10;
        color += u_cyan * spokes * (1.0 - smoothstep(0.12, 0.46, radius)) * 0.07;
        color += mix(u_violet, u_cyan, 0.45) * lattice * 0.012;
        color += mix(u_violet, u_green, 0.35) * grain;

        float vignette = 1.0 - smoothstep(0.16, 0.78, radius);
        float alpha = clamp(length(color) * u_strength * 1.8, 0.0, 0.34) * vignette;
        out_color = vec4(color * u_strength, alpha);
      }
    `;

    function compile(type: number, source: string): WebGLShader | undefined {
      const shader = gl.createShader(type);
      if (!shader) return undefined;
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
        console.warn(
          "GIWRI Deranged field shader unavailable",
          gl.getShaderInfoLog(shader),
        );
        gl.deleteShader(shader);
        return undefined;
      }
      return shader;
    }

    const vertex = compile(gl.VERTEX_SHADER, vertexSource);
    const fragment = compile(gl.FRAGMENT_SHADER, fragmentSource);
    if (!vertex || !fragment) return;

    const program = gl.createProgram();
    if (!program) return;
    gl.attachShader(program, vertex);
    gl.attachShader(program, fragment);
    gl.linkProgram(program);
    gl.deleteShader(vertex);
    gl.deleteShader(fragment);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      console.warn(
        "GIWRI Deranged field program unavailable",
        gl.getProgramInfoLog(program),
      );
      gl.deleteProgram(program);
      return;
    }

    const resolutionLocation = gl.getUniformLocation(program, "u_resolution");
    const timeLocation = gl.getUniformLocation(program, "u_time");
    const strengthLocation = gl.getUniformLocation(program, "u_strength");
    const noiseLocation = gl.getUniformLocation(program, "u_noise");
    const greenLocation = gl.getUniformLocation(program, "u_green");
    const violetLocation = gl.getUniformLocation(program, "u_violet");
    const goldLocation = gl.getUniformLocation(program, "u_gold");
    const cyanLocation = gl.getUniformLocation(program, "u_cyan");

    const resize = () => {
      const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      const width = Math.max(1, Math.round(window.innerWidth * dpr));
      const height = Math.max(1, Math.round(window.innerHeight * dpr));
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
      }
      gl.viewport(0, 0, width, height);
    };

    const setColor = (
      location: WebGLUniformLocation | null,
      rgba: readonly [number, number, number, number],
    ) => gl.uniform3f(location, rgba[0], rgba[1], rgba[2]);

    const draw = (seconds: number) => {
      resize();
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.useProgram(program);
      gl.uniform2f(resolutionLocation, canvas.width, canvas.height);
      gl.uniform1f(timeLocation, seconds);
      gl.uniform1f(strengthLocation, gpuTokens.effects.ambientFieldOpacity);
      gl.uniform1f(noiseLocation, gpuTokens.effects.fieldNoiseAmplitude);
      setColor(greenLocation, gpuTokens.selectedRgba);
      setColor(violetLocation, gpuTokens.historicalRgba);
      setColor(goldLocation, gpuTokens.authorityRgba);
      setColor(cyanLocation, gpuTokens.dataRgba);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };

    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
    let frame: number | undefined;
    let origin: number | undefined;
    let mode: FieldMode = "off";
    let activeIntensity: UiIntensity = "deranged";

    const stop = () => {
      if (frame !== undefined) cancelAnimationFrame(frame);
      frame = undefined;
      origin = undefined;
    };

    const animate = (timestamp: number) => {
      origin ??= timestamp;
      draw((timestamp - origin) / 1000);
      frame = requestAnimationFrame(animate);
    };

    const readIntensity = (element: Element): UiIntensity | undefined => {
      const intensity = element.getAttribute("data-intensity");
      if (
        intensity === "subdued" ||
        intensity === "ritual" ||
        intensity === "deranged"
      ) {
        return intensity;
      }
      return undefined;
    };

    const readPresentation = (): FieldPresentation => {
      const preview = document.querySelector(
        ".intensity-shell[data-intensity]",
      );
      const workstation = document.querySelector(
        ".profile-host[data-intensity]",
      );
      const root = preview ?? workstation;
      if (!root) return { mode: "off", intensity: "subdued" };

      const intensity = readIntensity(root) ?? "subdued";
      const tokens = resolveGpuPresentationTokens(intensity);
      if (tokens.policy.ambientField === "off") {
        return { mode: "off", intensity };
      }
      return { mode: preview ? "preview" : "workstation", intensity };
    };

    const syncPresentation = () => {
      const next = readPresentation();
      const presentationChanged =
        next.intensity !== activeIntensity || next.mode !== mode;
      if (!presentationChanged && next.mode !== "preview") return;
      mode = next.mode;
      activeIntensity = next.intensity;
      gpuTokens = resolveGpuPresentationTokens(activeIntensity);
      stop();
      canvas.hidden = mode === "off";
      if (mode === "off") return;

      // Deranged explicitly spends presentation bandwidth on an animated
      // non-semantic field. The profile itself is the displayed source of this
      // motion: it never reports workflow liveness, health, progress, or
      // execution. Operational opacity is reduced by the workstation CSS so
      // host-backed graph state remains visually dominant.
      if (
        activeIntensity === "deranged" &&
        gpuTokens.policy.ambientField === "state-bound" &&
        !reducedMotion.matches
      ) {
        frame = requestAnimationFrame(animate);
      } else {
        draw(0);
      }
    };

    const handleResize = () => {
      if (
        mode === "workstation" ||
        (mode === "preview" && reducedMotion.matches)
      ) {
        draw(0);
      }
    };

    const observer = new MutationObserver(syncPresentation);
    observer.observe(document.documentElement, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["data-intensity"],
    });
    window.addEventListener("resize", handleResize);
    reducedMotion.addEventListener("change", syncPresentation);
    syncPresentation();

    return () => {
      stop();
      observer.disconnect();
      window.removeEventListener("resize", handleResize);
      reducedMotion.removeEventListener("change", syncPresentation);
      gl.deleteProgram(program);
    };
  });
</script>

<canvas
  bind:this={canvas}
  class="deranged-field"
  aria-hidden="true"
  data-presentation-only="true"
  hidden
></canvas>

<style>
  .deranged-field {
    position: fixed;
    inset: 0;
    z-index: 2;
    width: 100vw;
    height: 100vh;
    pointer-events: none;
    opacity: 0.62;
    mix-blend-mode: screen;
    mask-image: radial-gradient(
      ellipse at 50% 48%,
      black 0%,
      rgba(0, 0, 0, 0.82) 52%,
      transparent 88%
    );
  }
</style>

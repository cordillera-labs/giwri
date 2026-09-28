#!/usr/bin/env node
"use strict";

const fs = require("fs");
const path = require("path");
const { spawnSync } = require("child_process");

function arg(name, fallback) {
  const i = process.argv.indexOf(name);
  return i >= 0 && i + 1 < process.argv.length ? process.argv[i + 1] : fallback;
}

function probe(command) {
  const result = spawnSync("/bin/sh", ["-lc", command], { encoding: "utf8" });
  const text = `${result.stdout || ""}${result.stderr || ""}`.trim();
  return text || null;
}

const moduleRoot = process.env.BENCH_NODE_MODULES;
if (!moduleRoot) {
  throw new Error("BENCH_NODE_MODULES must point at the temporary benchmark node_modules directory");
}

const { chromium } = require(path.join(moduleRoot, "playwright"));
const ffmpegPath = require(path.join(moduleRoot, "ffmpeg-static"));

const baseUrl = arg("--url", "http://127.0.0.1:4173/design/prototypes/hyperspace-armillary/example-states.html");
const frames = Math.max(1, Number(arg("--frames", "180")));
const dt = Number(arg("--dt", String(1 / 60)));
const outputDir = path.resolve(arg("--output", "artifacts/armillary-benchmark"));
const viewportWidth = Math.max(320, Number(arg("--width", "1920")));
const viewportHeight = Math.max(240, Number(arg("--height", "1080")));
const rendererMode = arg("--renderer", "software");
const fps = Math.max(1, Math.round(1 / dt));

if (!["hardware", "software"].includes(rendererMode)) {
  throw new Error(`--renderer must be hardware or software, got ${rendererMode}`);
}

fs.mkdirSync(outputDir, { recursive: true });
const frameDir = path.join(outputDir, "frames");
fs.rmSync(frameDir, { recursive: true, force: true });
fs.mkdirSync(frameDir, { recursive: true });

const url = new URL(baseUrl);
url.searchParams.set("benchmark", "1");
url.searchParams.set("driver", "manual");
url.searchParams.set("frames", String(frames));
url.searchParams.set("dt", String(dt));

const hostGraphics = {
  dri: probe("ls -l /dev/dri 2>&1 || true"),
  renderNodeAccess: probe("for n in /dev/dri/renderD*; do [ -e \"$n\" ] || continue; printf '%s: ' \"$n\"; [ -r \"$n\" ] && [ -w \"$n\" ] && echo rw || ls -l \"$n\"; done 2>&1 || true"),
  groups: probe("id 2>&1 || true"),
  pci: probe("command -v lspci >/dev/null 2>&1 && lspci -nnk | grep -A3 -Ei 'vga|3d|display' || true"),
  vulkan: probe("command -v vulkaninfo >/dev/null 2>&1 && vulkaninfo --summary 2>&1 || true"),
  egl: probe("command -v eglinfo >/dev/null 2>&1 && eglinfo 2>&1 | head -n 160 || true"),
  opengl: probe("command -v glxinfo >/dev/null 2>&1 && glxinfo -B 2>&1 || true")
};

function chromiumArgs() {
  if (rendererMode === "hardware") {
    // Stay completely independent of X11/Wayland login sessions. ANGLE talks
    // to the kernel/Mesa Vulkan stack through the DRM render node and Chromium
    // uses a surfaceless headless platform. Software rasterization remains
    // disabled so this lane cannot silently turn into SwiftShader.
    return [
      "--enable-gpu",
      "--ignore-gpu-blocklist",
      "--disable-software-rasterizer",
      "--ozone-platform=headless",
      "--use-gl=angle",
      "--use-angle=vulkan",
      "--enable-features=Vulkan",
      "--disable-vulkan-surface"
    ];
  }
  return [
    "--enable-gpu",
    "--ozone-platform=headless",
    "--use-gl=angle",
    "--use-angle=swiftshader"
  ];
}

function rendererClass(renderer) {
  if (!renderer) return "unavailable";
  return /swiftshader|llvmpipe|software/i.test(renderer) ? "software" : "hardware";
}

(async () => {
  const browser = await chromium.launch({
    headless: true,
    channel: "chromium",
    args: chromiumArgs()
  });
  const context = await browser.newContext({
    viewport: { width: viewportWidth, height: viewportHeight },
    deviceScaleFactor: 1
  });
  const page = await context.newPage();

  // Benchmark capture owns simulation stepping. Suppress the page's ordinary
  // requestAnimationFrame driver before any prototype script runs so every
  // captured image corresponds to exactly one explicit deterministic step.
  await page.addInitScript(() => {
    window.requestAnimationFrame = () => 1;
    window.cancelAnimationFrame = () => {};
  });

  const browserVersion = browser.version();
  // `networkidle` is not a renderer-readiness signal and can hang on a
  // headless GPU host because of browser-owned background activity. Load the
  // document, then wait for the benchmark hook the page itself publishes.
  await page.goto(url.toString(), { waitUntil: "domcontentloaded", timeout: 30000 });
  await page.waitForFunction(
    () => typeof window.giwriArmillaryBenchmarkStep === "function",
    null,
    { timeout: 30000 }
  );

  const runtime = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    const gl = canvas.getContext("webgl2") || canvas.getContext("webgl");
    let vendor = null;
    let renderer = null;
    if (gl) {
      const info = gl.getExtension("WEBGL_debug_renderer_info");
      if (info) {
        vendor = gl.getParameter(info.UNMASKED_VENDOR_WEBGL);
        renderer = gl.getParameter(info.UNMASKED_RENDERER_WEBGL);
      } else {
        vendor = gl.getParameter(gl.VENDOR);
        renderer = gl.getParameter(gl.RENDERER);
      }
    }
    return {
      userAgent: navigator.userAgent,
      hardwareConcurrency: navigator.hardwareConcurrency,
      devicePixelRatio: window.devicePixelRatio,
      webglVendor: vendor,
      webglRenderer: renderer
    };
  });

  const actualRenderer = rendererClass(runtime.webglRenderer);
  if (rendererMode === "hardware" && actualRenderer !== "hardware") {
    const result = {
      schemaVersion: 4,
      benchmark: "giwri-hyperspace-armillary-four-panel",
      requestedRenderer: rendererMode,
      actualRenderer,
      status: "hardware-unavailable",
      browserMode: "headless-surfaceless-vulkan",
      url: url.toString(),
      framesRequested: frames,
      dt,
      nominalFps: fps,
      viewport: { width: viewportWidth, height: viewportHeight },
      renderer: { browser: "Chromium", browserVersion, ...runtime },
      hostGraphics
    };
    fs.writeFileSync(path.join(outputDir, "benchmark.json"), JSON.stringify(result, null, 2) + "\n");
    const summary = [
      "# GIWRI armillary stress benchmark",
      "",
      "- Requested renderer: hardware (software fallback disabled)",
      "- Browser mode: headless surfaceless Vulkan/DRM",
      `- Status: hardware unavailable`,
      `- Chromium: ${browserVersion}`,
      `- WebGL renderer: ${runtime.webglRenderer || "unavailable"}`,
      "- No frames were timed because Chromium did not expose a hardware WebGL renderer.",
      "- See benchmark.json for DRM render-node access, PCI, Vulkan, EGL, and OpenGL host probes.",
      ""
    ].join("\n");
    fs.writeFileSync(path.join(outputDir, "summary.md"), summary);
    console.log(summary);
    fs.rmSync(frameDir, { recursive: true, force: true });
    await context.close();
    await browser.close();
    return;
  }

  const captureStart = process.hrtime.bigint();
  for (let i = 0; i < frames; i++) {
    await page.evaluate(() => window.giwriArmillaryBenchmarkStep());
    const name = `frame-${String(i + 1).padStart(6, "0")}.jpg`;
    await page.screenshot({
      path: path.join(frameDir, name),
      type: "jpeg",
      quality: 86,
      fullPage: true,
      animations: "disabled"
    });
  }
  const captureEnd = process.hrtime.bigint();

  const pageMetrics = await page.evaluate(() => ({ ...window.__GIWRI_ARMILLARY_BENCHMARK__ }));
  const frameTimes = Array.isArray(pageMetrics.frameTimes) ? pageMetrics.frameTimes : [];
  const sortedFrameTimes = frameTimes.slice().sort((a, b) => a - b);
  const meanFrameMs = frameTimes.length
    ? frameTimes.reduce((sum, value) => sum + value, 0) / frameTimes.length
    : 0;
  const p95FrameMs = sortedFrameTimes.length
    ? sortedFrameTimes[Math.min(sortedFrameTimes.length - 1, Math.floor((sortedFrameTimes.length - 1) * 0.95))]
    : 0;
  const effectiveDrawFps = meanFrameMs > 0 ? 1000 / meanFrameMs : 0;

  const videoPath = path.join(outputDir, `armillary-benchmark-${rendererMode}.mp4`);
  const encodeStart = process.hrtime.bigint();
  const ffmpeg = spawnSync(
    ffmpegPath,
    [
      "-y",
      "-hide_banner",
      "-loglevel", "error",
      "-framerate", String(fps),
      "-i", path.join(frameDir, "frame-%06d.jpg"),
      "-c:v", "libx264",
      "-preset", "medium",
      "-crf", "22",
      "-pix_fmt", "yuv420p",
      "-movflags", "+faststart",
      videoPath
    ],
    { encoding: "utf8" }
  );
  const encodeEnd = process.hrtime.bigint();

  if (ffmpeg.status !== 0) {
    throw new Error(`ffmpeg failed (${ffmpeg.status}): ${ffmpeg.stderr || ffmpeg.stdout}`);
  }

  const nsToSeconds = ns => Number(ns) / 1e9;
  const captureSeconds = nsToSeconds(captureEnd - captureStart);
  const encodeSeconds = nsToSeconds(encodeEnd - encodeStart);

  const result = {
    schemaVersion: 4,
    benchmark: "giwri-hyperspace-armillary-four-panel",
    requestedRenderer: rendererMode,
    actualRenderer,
    status: "completed",
    browserMode: rendererMode === "hardware" ? "headless-surfaceless-vulkan" : "headless-swiftshader",
    url: url.toString(),
    frames,
    dt,
    nominalFps: fps,
    viewport: { width: viewportWidth, height: viewportHeight },
    renderer: {
      browser: "Chromium",
      browserVersion,
      ...runtime
    },
    hostGraphics,
    page: {
      totalRenderMs: pageMetrics.totalRenderMs,
      meanFrameMs,
      p95FrameMs,
      effectiveDrawFps
    },
    pipeline: {
      renderCaptureSeconds: captureSeconds,
      renderCaptureFps: frames / captureSeconds,
      encodeSeconds,
      totalSeconds: captureSeconds + encodeSeconds
    },
    artifacts: {
      video: path.basename(videoPath)
    }
  };

  fs.writeFileSync(
    path.join(outputDir, "benchmark.json"),
    JSON.stringify(result, null, 2) + "\n"
  );

  const summary = [
    "# GIWRI armillary stress benchmark",
    "",
    `- Requested renderer: ${rendererMode}`,
    `- Actual renderer class: ${actualRenderer}`,
    `- Browser mode: ${result.browserMode}`,
    `- Frames: ${frames}`,
    `- Deterministic dt: ${dt}s (${fps} nominal fps)`,
    `- Viewport: ${viewportWidth}×${viewportHeight}`,
    `- Chromium: ${browserVersion}`,
    `- WebGL renderer: ${runtime.webglRenderer || "unavailable"}`,
    `- Page draw mean: ${meanFrameMs.toFixed(3)} ms`,
    `- Page draw p95: ${p95FrameMs.toFixed(3)} ms`,
    `- Render + capture: ${captureSeconds.toFixed(3)} s (${(frames / captureSeconds).toFixed(2)} frames/s)`,
    `- Video encode: ${encodeSeconds.toFixed(3)} s`,
    `- Total pipeline: ${(captureSeconds + encodeSeconds).toFixed(3)} s`,
    ""
  ].join("\n");
  fs.writeFileSync(path.join(outputDir, "summary.md"), summary);

  console.log(summary);
  fs.rmSync(frameDir, { recursive: true, force: true });

  await context.close();
  await browser.close();
})().catch(error => {
  console.error(error && error.stack ? error.stack : error);
  process.exit(1);
});

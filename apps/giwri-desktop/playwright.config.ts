import { defineConfig } from "@playwright/test";

// The config runs in Node, but the desktop tsconfig is browser-only; declare
// the one Node global it reads instead of pulling in @types/node.
declare const process: { env: Record<string, string | undefined> };

// The layout witness drives the real frontend in WebKit, the engine family the
// Tauri host ships on Linux, at the native screenshot window size. Host facts
// come from a test-only fixture installed at the Tauri invoke boundary (see
// tests/layout/host-fixture.ts); the shipped browser mock is not used.
const port = 5174;

export default defineConfig({
  testDir: "tests/layout",
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  retries: 0,
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
  use: {
    baseURL: `http://localhost:${port}`,
    viewport: { width: 1100, height: 750 },
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [
    {
      name: "webkit",
      // The native capture runs at device scale 1; so does the witness.
      use: {
        browserName: "webkit",
        viewport: { width: 1100, height: 750 },
        deviceScaleFactor: 1,
      },
    },
  ],
  webServer: {
    command: `pnpm exec vite --port ${port} --strictPort`,
    url: `http://localhost:${port}`,
    reuseExistingServer: !process.env.CI,
  },
});

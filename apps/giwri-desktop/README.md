# giwri-desktop

The GIWRI desktop frontend: a Svelte + TypeScript + Vite web application that
runs in a plain browser during development, hosted on the desktop by a thin
Tauri 2 Rust crate (`src-tauri/`) that reaches GIWRI through the workspace's
Rust libraries directly.

## Authority boundary

- **Rust/GIWRI core owns canonical state and operations.** The Tauri host
  crate depends on workspace crates by path (currently only
  `giwri-protocol`) and calls their library functions directly. It never
  spawns the `giwri` CLI — the CLI is a sibling client of the same
  libraries, not the GUI's backend.
- **Svelte owns presentation and interaction state.**
- **Tauri transports structured requests, results, and events.** This
  scaffold establishes _where_ that transport enters the frontend — one
  module (`src/lib/host/bridge.ts`) with one mocked implementation
  (`mock.ts`) and one Tauri implementation (`tauri.ts`) — and deliberately
  does not define what travels through it.

## Rendering architecture

The current static Viewer uses DOM for text, controls, inspectors, and
accessibility; SVG for the canonical graph and its derived schema geometry;
and a separately mounted WebGL field where the presentation policy permits it.
That hybrid boundary follows `docs/gui-visual-design.md` §10 and may evolve
without changing which layer owns state.

The host currently exposes a validated static Ritual definition plus a
read-only **whole-machine resource telemetry** surface. Structure and Schema
therefore provide interactive inspection, rank isolation, incident binding
readouts, and analyzer-derived Expansion/Gather basins. Realized and Empirical
remain visibly unavailable until a later host contract supplies authoritative
GIWRI execution and longitudinal evidence. Whole-machine telemetry is a
separate host-scope fact and does not make either workflow projection
available.

The summoned Hypillary polls the Tauri host at 2 Hz while visible and projects
the measured host facts through the canonical prototype mapping:

- CPU utilization -> XY/XZ/YZ rotational velocity and line weight;
- memory capacity load, defined as `100 * (1 - available / total)` -> XW/YW
  rotation, 4D perspective, envelope expansion, and breach inversion;
- aggregate receive + transmit byte rate -> a documented logarithmic
  0..100 network-activity channel using 1 GiB/s as the saturation reference,
  which drives the travelling deformation;
- GPU utilization -> ZW rotation, fiber twist, and the canonical CPU/GPU OKLab
  colour projection when a trustworthy host counter exists;
- GIWRI worker count remains explicitly unbound until the runtime provides that
  fact. The renderer uses neutral structural density rather than inventing a
  worker count.

The host bridge transports raw measurements rather than Hypillary-normalized
values. A missing GPU counter is `null`, never zero; in that state the
CPU/GPU colour field is visibly unbound instead of falsely implying CPU
dominance. The initial GPU probe reads Linux DRM
`gpu_busy_percent` counters where exposed and otherwise reports the channel as
unavailable. Additional platform providers can extend that optional fact
without changing the Hypillary projection contract.

### Presentation tokens

`src/lib/presentation-tokens.ts` is the renderer-independent presentation
contract. It defines foundation, semantic, material, and effect tokens for
the Subdued, Ritual, and Deranged presentation profiles. The browser token
runtime resolves the profile selected by Svelte and publishes its DOM/SVG
values as `--giwri-*` custom properties; `src/presentation-tokens.css` maps
those properties into the current implementation.

All three profiles render one semantic UI tree and expose the same workflow
state and interactions. The profile resolves only the final rendering contract:

- **Subdued** keeps the GIWRI palette while using technical vocabulary, sparse
  construction, and minimal functional motion.
- **Ritual** is the default 4X-style command instrument. It uses rich hybrid
  DOM/SVG construction and restrained state-bound effects. GPU rendering is
  allowed for optional instruments such as the Hypillary when it is the useful
  data display rather than ambient spectacle.
- **Deranged** keeps the Ritual apparatus mechanically coherent but uses the
  full presentation bandwidth: the animated WebGL field, particle
  materialization, conduit energy, spectral echoes, reactive loci, bloom,
  layered ornament, and distortion. State-like effects still require
  authoritative state or an explicit UI transition; clearly presentation-scoped
  ambient field motion may persist because the selected profile itself is the
  displayed source and is not evidence of workflow activity.

The render-policy tokens make those boundaries available to DOM, SVG, and GPU
renderers without letting presentation intensity choose page composition or
invent state.

Future WebGPU/WebGL renderers must consume the same resolved profile through
`resolveGpuPresentationTokens()` rather than duplicating colors, glow levels,
noise, pulse, bloom, or distortion constants in shader-specific theme code.
The GPU-facing effect values are presentation parameters only: they may
control how a selected-node halo or traversed-edge pulse is rendered, but may
not decide that a node is selected or that an edge was traversed. Semantic
state remains owned by GIWRI/Svelte and is only projected through the token
system.

This separation deliberately makes reskinning compositional: a new profile
changes the token set while DOM, SVG, and GPU renderers keep the same semantic
bindings. Renderer-specific implementation details that are not design
choices should not become tokens.

## Least-privilege Tauri posture

`src-tauri/capabilities/default.json` grants no `core:default` aggregate
permission and no permission beyond what the one registered command
(`substrate_probe`) requires. `src-tauri/tauri.conf.json` sets an explicit
restrictive Content-Security-Policy rather than `null` or an unrestricted
remote-origin policy; the only allowance beyond `'self'` is the narrow
localhost/WebSocket access the Vite development server's HMR needs.
`substrate_probe` itself is a disposable linkage-witness scaffold probe, not
a command-vocabulary decision — see `src/lib/host/bridge.ts` and
`src-tauri/src/lib.rs`.

## Host requirements

- Node 22, pnpm 12.3.4 (`corepack enable`, or `npm install -g pnpm@12.3.4`).
- To run the desktop host (`pnpm tauri dev`) or compile-check the Tauri
  crate on Linux, the webkit2gtk development libraries:

  ```text
  sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev
  ```

  The web-only commands below (`dev`, `check`, `lint`, `build`) do not need
  these libraries.

## Commands

```text
pnpm install --frozen-lockfile --ignore-scripts     # from the repository root
pnpm --filter giwri-desktop dev                     # browser at http://localhost:5173, host bridge mocked
pnpm --filter giwri-desktop check                   # svelte-check
pnpm --filter giwri-desktop lint
pnpm --filter giwri-desktop build                   # production web build into apps/giwri-desktop/dist
pnpm --filter giwri-desktop tauri dev               # desktop host; needs the webkit2gtk packages
cargo check --manifest-path apps/giwri-desktop/src-tauri/Cargo.toml
bash scripts/desktop-check.sh                       # everything the desktop CI job runs
bash scripts/check.sh                               # all-repository gate, including desktop
```

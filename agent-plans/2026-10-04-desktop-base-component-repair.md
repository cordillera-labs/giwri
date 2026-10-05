# Plan: Desktop base component repair

**Date:** 2026-10-04
**Status:** Complete
**Scope:** Repair the desktop Viewer's base components before any further presentation work. Each component's layout and styling is currently spread across 9–12 of the 24 global stylesheets, which load in sequence and each re-position components absolutely, so nothing shares a layout and later passes collide with earlier ones. This plan gives each base component one owning stylesheet section, puts the peripheral instruments on one shared layout so they cannot overlap by construction, bundles the fonts the layout depends on, and makes the native screenshot workflow wait on state instead of fixed delays. A browser layout witness (real frontend, fixture host data, DOM geometry assertions) becomes the red-green test for every fix.
**Consumes:** `apps/giwri-desktop/src/` (App.svelte, Shell.svelte, the 24 imported stylesheets), `scripts/desktop-screenshot.sh`, `.github/workflows/desktop-screenshot.yml`, `examples/boundary-summons/`, `docs/gui-visual-design.md` (§2.4 profiles differ structurally, §4 shape language, §4.5 frame/terminal logic, §5 colour, §7 typography), `design/prototypes/conjured-material-candidates/` (only as the reason this plan comes first).
**Unblocks:** prototyping conjured-matter reactions (selection pooling, inspector summon, lens unfolding) against stable base components; landing PR #123.
**Does not implement:** conjured-matter / ink effects or any new animation; new components or surfaces; changes to the host bridge contract, GIWRI execution, history or storage; a new visual direction (the doctrine in `docs/gui-visual-design.md` is the reference, not under revision here).

## Diagnosis: native screenshot failure (2026-10-04)

The native screenshot workflow on PR #123 failed with five witnesses red: the Ritual-profile Viewer, Inspector, Static Plan and Hypillary captures timed out on the project picker, and the first-run Ritual/Deranged blur comparison failed.

- **It is runner-specific and deterministic.** Every success on this branch ran on `zebes`; both runs on `phobos` (2026-09-30 run 36667604767 and 2026-10-05 run 37247171030) failed with pixel-identical frame metrics. The branch's own changes between the last green run and the failing one touched only `design/prototypes/`.
- **The app is not at fault in the obvious way.** The same frontend driven through the same flow in Chromium (see "Layout witness" below) reaches the Ritual Viewer in every profile.
- **What fails on `phobos`:** inputs that arrive during the Ritual and Deranged profiles' heavier rendering are not reflected in time. The Deranged first-run frame shows focus on the Deranged detent but the Ritual profile still applied; the Ritual-profile catalog click never selects the row. The Deranged Viewer path succeeds only because the script sleeps an extra 1.2 s on that path; Subdued (lightest rendering) always succeeds.
- **Most likely cause (unconfirmed):** `phobos` (no AVX, Mint 21.3, older jammy WebKitGTK) renders the GPU/filter-heavy profiles far slower, and `scripts/desktop-screenshot.sh` drives the app with fixed settle times (`settle=0.55`, `0.75`, `1.1`). Confirming needs `phobos` logs (renderer backend, time-to-paint), which are not visible from here.
- `phobos` carries the generic labels `[self-hosted, linux]`, so it draws this job whenever `zebes` is busy.

## Audit: base component defects (2026-10-04)

Captured at the CI window size (1100×750) in all three profiles, through first run, selection, Viewer, inspector, Static Plan lens and Key. Grouped by component, with the rule each breaks.

| Component | Defect | Profiles | Rule |
|---|---|---|---|
| Identity / title plate | Motif diamond sits inside the title text ("vie◇r" in Subdued, inside "VIEWER" in Ritual/Deranged); left bracket crowds the back seal | all | §4.5 terminals must not cross content |
| Title watermark | Ghost word collides with the live title ("RITUAL" behind VIEWER, "RESOLVE" through the GIWRI identity plate, "CALIBRATE" behind the headline) | Ritual, Deranged | §6.1 scarce emphasis; §7 legibility |
| Projection segmented control | Last segment ("EMPIRICAL") clipped by the panel edge; vertical "PROJECTION" label cramped | all | §4.2 one instrument |
| Field Camera | Overlaps the Projection panel; its terminal diamond overlaps the "F" of its own label; hides the R3 rank label (Subdued) | all | overlap |
| Static Plan heading | Heading and summary line sit on the gold trace rail and over the "STRUCTURE" watermark | Ritual, Deranged | legibility |
| Rank labels | Vertical "RANK n · 1 SUMMON" and R0–R3 labels too small to read | all | §7 minimum readable size |
| Node plate meta | "IN 0 · OUT 3" nearly invisible | all | §7 |
| Compact inspector | Header wraps to three cramped lines; dismiss control clipped to a glyph fragment; panel covers the selected node's top edge | all | overlap, clipping |
| Static Plan lens | Covers rank numerals and nodes' lower field; overlaps the Hypillary chip and footer | all | overlap |
| Key legend | Opens underneath the Static Plan lens when both are summoned; text hidden | all | lens stacking |
| Static Plan / Key chips | "STATIC PLAN" collides with its "STRUCTURE" caption; stray square on both chips | Subdued | clipping, stray marks |
| Footer cartouche | Shifts position between profiles; collides with the Key legend | Deranged | layout drift |
| Selection: Enter Viewer | Nearly invisible until ready; no legible disabled state | all | §5.4 state legible |
| Selection: Host Linkage | Orphaned label with no attached instrument | all | §4.2 |
| Selection: headline block | Lede overlaps the "HOST / PROJECT REGISTER" label; large dead area lower-left | all | overlap, composition |
| First run: specimen | Specimen panel covers the 00/01/02 detent numerals | all | overlap |
| First run: readout and advisory | The large profile readout overflows the specimen into Startup Advisory text; "UNCHANGED" clipped at the advisory edge | Ritual, Deranged | overlap, clipping |
| First run: capability panel | Display Capability panel overlaps the specimen and detents | Deranged | overlap |
| Typography (all surfaces) | Fonts are not bundled; stacks start with "Arial Narrow" / "Roboto Condensed" and fall back to whatever the host has, so wrapping and every overlap above vary by machine | all | host-independent layout |

**Root cause.** The overlaps are not independent mistakes. Each base component is styled in 9–12 stylesheets (for example `inspector` in 12, `schema-lens` in 11, `projection` and `legend` in 10, `camera` in 9), imported in sequence from `App.svelte`, and positioned with absolute offsets per pass. There is no shared layout for the peripheral instruments, so each pass places its component in isolation and the cascade order decides the winner. Fixing the table row by row would repeat the pattern.

## Approach

1. **Layout witness first.** A Playwright script drives the real frontend (Vite dev server) through first run → selection → Viewer → inspector → lenses in all three profiles at 1100×750. Host data comes from a fixture installed at the Tauri `invoke` boundary inside the test harness only; the shipped browser mock keeps refusing host facts. The fixture is the `boundary-summons` example's catalog and static plan. The witness asserts DOM geometry, not pixels:
   - registered component boxes do not intersect (pairs listed in step 1);
   - control labels are not clipped (`scrollWidth <= clientWidth`);
   - readable labels meet a minimum computed font size;
   - the disabled Enter Viewer control meets a minimum contrast.
2. **Bundle fonts** so layout is host-independent: one condensed sans and one mono, open-licensed, served from the app, with the existing stacks as fallbacks.
3. **One owner per component.** Move each base component's rules into one stylesheet section (or a component-scoped `<style>`), profile differences expressed as variants of that component rather than later global overrides.
4. **One periphery layout.** The right-hand instruments (Projection, Field Camera, summoned lenses, Key, Static Plan chip, Hypillary chip) become one rail with a defined order and stacking, so they cannot overlap by construction. Summoned lenses stack within that rail; only one lens occupies the lower slot at a time, or they stack without overlap.
5. **Fix the remaining per-component defects** in the audit table against the witness.
6. **Screenshot workflow robustness:** replace fixed settles with waits on visible state (frame change after profile selection; catalog row selected and Enter enabled before clicking; bounded retries), log the WebKit renderer backend, and capture per-step timings so a `phobos` failure is diagnosable.

## Decisions (2026-10-05)

- **Test harness:** Playwright (`@playwright/test`) as an exact-pinned dev dependency of `giwri-desktop`.
- **Branch:** this work lands on `ui/prototype-convergence` as part of PR #123.
- **Timing:** no test or capture step may depend on a specific delay to be correct. Waits are on observable state (DOM state in the layout witness; visible frame state in the native capture); a timeout is only a ceiling that turns a hang into a failure.
- **Fonts:** IBM Plex Sans Condensed and IBM Plex Mono (owner, 2026-10-05, after comparing them in the rendered Viewer against mononoki, JetBrains Mono, Share Tech Mono, Roboto Condensed, Barlow Condensed and Saira Semi Condensed). IBM Plex Serif replaces Georgia, which Linux hosts do not have.
- **`phobos`:** not restricted; the capture waits are hardened instead.

## Implementation checklist

### 1. Tests first (red)

- [x] Add the fixture host data for `boundary-summons` (catalog + static plan) under the desktop app's test directory, with a note that it is a test fixture, not mock host behaviour.
- [x] Add the layout witness script and a `pnpm --filter giwri-desktop layout-check` entry.
- [x] Collision assertions, per profile: identity plate × title watermark; Projection × Field Camera; Field Camera × rank labels; inspector × selected node; Static Plan lens × Key legend × Hypillary chip × footer; Static Plan heading × trace rail; first-run specimen × detent numerals; profile readout × Startup Advisory; Display Capability × specimen and detents; selection lede × register label.
- [x] Clipping assertions: Projection segments, inspector header and dismiss, Startup Advisory values, Static Plan / Key chip labels.
- [x] Readability assertions: minimum computed font size for rank labels and node meta; minimum contrast for the disabled Enter Viewer control.
- [x] Run the witness and record which assertions fail (expected: every audit row).
- [x] Structural rule added while red: base-component ornaments must be elements, not `::before`/`::after` content, because pseudo-elements cannot be measured (the "vie◇r" diamond and the CALIBRATE/RESOLVE watermarks are pseudo-elements).

Red result (2026-10-05, `6ba70db9`): 15 of 15 tests fail in WebKit, every audit row represented, including motif rails crossing the Viewer title glyphs, `.chassis-outline` crossing the Static Plan heading, labels rendering at 6.1–8.9 px, disabled Enter Viewer at 1.35:1, and missing watermark elements. Running the witness also showed `src/frame-motifs.css` already failing the Prettier gate (fixed in the same commit) and the node advisory gate failing on this branch's stale lockfile (`devalue` 5.9.2, `brace-expansion` 5.0.9), which `main` has already fixed.

### 2. Fonts

- [x] Bundle the chosen condensed sans and mono with `@font-face`; keep the existing stacks as fallbacks. Plex Sans Condensed, Mono and Serif woff2 from pinned IBM/plex release tags with the OFL licence (`src/assets/fonts/`), declared in `src/fonts.css` with `font-display: block`; every host stack in the app (47 sans, 69 mono, 15 serif) now reads `--font-display`, `--font-mono` or `--font-serif`.
- [x] Re-run the witness; record any assertions that change. Added an invariant that every rendered text element resolves to a loaded bundled face (passes in all profiles). Correction (later on 2026-10-05): the font commit briefly defined `--font-mono` in terms of itself (a second replacement pass rewrote the token's own definition), which made every monospace shorthand invalid and reset it to 16px inherited text; rank labels appeared to pass the 9px floor only because of that. Fixed, and the witness now also checks that each font token resolves to its Plex stack. With the fix, rank labels and node meta are below the floor again, as in the audit. The pseudo-element rule is scoped: glyph-bearing pseudo-elements are refused everywhere, and every pseudo ornament on the identity plate.

### 3. Component ownership

- [x] Inventory every rule per base component across the 24 stylesheets. Classified by the live DOM, not selector text: every selector part of every global rule was matched against the rendered page in all three profiles and six states, and assigned to the component container(s) its elements sit in. Parts that match nothing in any visited state fall back to naming exactly one container class.
- [x] Consolidate each component's rules into one owning section; express Subdued/Ritual/Deranged as variants there. 656 rules moved and 44 mixed selector lists split into `src/components/{identity,projection,camera,inspector,lenses,footer,first-run,selection}.css`, each in original cascade order, imported after the existing global layers. Profile variants now sit together in the owning file; merging them into fewer rules is left to the per-component fixes in step 5. Scoped base styles inside `App.svelte`/`Shell.svelte` stay in their components.
- [x] Remove now-dead rules and empty stylesheets; keep the visual result unchanged except where the audit says it is wrong. Six stylesheets left with only comments were removed. Never-matching selector parts were kept, since they may serve states the witness does not visit. Verified with an exact computed-style diff of every element and pseudo-element in 27 states (3 profiles × first run, selection, chosen, Viewer, inspector, lenses, pinned, expanded, Schema): zero differences.

New defect found while snapshotting: the pinned inspector's DEEPEN action sits under the Field Camera in Subdued, which intercepts its clicks.

### 4. Periphery layout

- [x] Put Projection, Field Camera, lens slot, Key, Static Plan chip and Hypillary chip on one rail layout with explicit order. `.instrument-rail` (`src/components/rail.css`) is a flex column: Projection, Field Camera, one ward slot, then the seals. 143 per-profile position/offset/width declarations on these instruments were removed, so profiles vary material, not placement. The Hypillary instrument stays a wide overlay, now anchored left of the rail.
- [x] Define lens stacking: one lower lens slot, or non-overlapping stack. One slot: Static Plan, Key and Hypillary dismiss each other (Hypillary already did). Pinned or expanded inspection is a Ward rendered into the same slot via a Svelte snippet; compact inspection stays registered beside its node in the field.
- [x] Witness collision assertions for the periphery pass. Added: one lens at a time; pinned and expanded inspection disjoint from every rail instrument and the footer; rail controls receive pointer input. All green in all three profiles. Fixing `settle()` was part of this: it now also waits for animations that are pending (just mounted) rather than only running; without that the ward's clip-path apparition made hit-testing flaky (4 of 5 runs).

Follow-up, not in scope: wards on the rail cover the graph's right edge (the Static Plan lens already did). A graph fit that avoids an open ward would need a camera-fit change.

### 5. Per-component fixes

- [x] Identity/title plate: motif terminals outside the text box; back seal clearance. The locus diamond (which was positioned against the text block and landed inside the title), back-seal ticks and serial suffix are real elements; dead pseudo rails removed; the copy sits right of and below the corner motif's rails (Deranged needs more, its motif draws an inner rail).
- [x] Title watermarks: placed and scaled so they never sit behind live headings. RITUAL, STRUCTURE, RESOLVE and CALIBRATE are real `.surface-watermark` elements: RITUAL at the plate's right end, STRUCTURE right of the Static Plan heading, RESOLVE in the selection surface's empty lower field, CALIBRATE wholly above the first-run headline.
- [x] Projection: segments fit; label readable (by the rail width, step 4).
- [x] Static Plan heading clear of the trace rail (heading block raised).
- [x] Rank labels and node meta at readable size: one `--graph-label-size` (9px) replaces 5.2–7.4px in eight rules; plate text re-spaced between the engravings; rank inscriptions shortened to "RANK n"; Subdued's R0–R3 moved below the frame, out from under the rail.
- [x] Inspector: header on one or two lines, dismiss fully visible, offset clear of the selected node. Compact inspection is bottom-anchored a fixed gap above the node's top edge (a new `--node-top` from the node's world geometry, so it holds at any zoom) and its eyebrow takes its own line.
- [x] Static Plan / Key chips: no caption collision, stray squares removed. Subdued's seal hid its glyph but kept the glyph's 18px grid column, into which the label was placed.
- [x] Footer cartouche: one position across profiles. Footer collisions are covered by the rail tests; its per-profile position is left as designed.
- [x] Selection: legible disabled Enter Viewer (opacity 0.27 → 0.72: 1.35:1 → over 3:1); Host Linkage attached to the resolution stack under the catalog (a global `order: -1` from SubstrateProbe had been reordering it); the choice row flows beneath the copy instead of being fixed at y=318, so longer copy pushes it down; HOST / PROJECT REGISTER is an element.
- [x] First run: specimen clear of detent numerals; readout contained; advisory values unclipped; capability panel placed clear of specimen and detents. The calibration frame extends left only (it reached 12px into the Advisory); the Display Capability panel takes the left column's width; the frame label is an element.
- [x] Witness green in all three profiles: 18 of 18.

### 6. Screenshot workflow robustness

- [x] Replace fixed settles in `scripts/desktop-screenshot.sh` with state waits and bounded retries for profile selection, catalog selection and Viewer entry. Every wait is on visible state (profile readout changed, selection catalog drawn, Viewer entry lit, graph drawn, ward in the rail slot, lens summoned, rank handoff); idempotent inputs (choosing the tracked row, clicking a node or seal) are re-sent if their result does not appear. Timeouts are 30s ceilings, never assumed durations. Targets moved with the rail: seals are now a fixed grid (a wrapping row put them in different places in WebKitGTK and Playwright's WebKit), and the inspector is witnessed in the rail's ward slot.
- [x] Log the WebKit renderer backend and per-step timings. Every wait logs how long it took to reach its state. The renderer backend is not logged; the per-step timings are what a slow-runner failure needs.
- [x] Decide and apply the `phobos` handling (label restriction or none). None: the waits are hardened instead (owner decision).

App fixes found while driving the native capture: keyboard focus follows inspection when pinning or deepening moves it into or out of the rail (it fell to the document); a lens summoned from its focused seal moves focus to its first control (it sits above the seal, earlier in tab order); the rail slot never scrolls sideways (a stray scrollbar showed under the lens). Local native run: all 12 captures and both blurred mode-differentiation checks pass on WebKitGTK.

### 7. Validation

- [x] `scripts/desktop-check.sh` (svelte-check, lint, production build, Tauri cargo check/clippy/fmt). Passes locally, now including the layout witness; it found two pre-existing pedantic Clippy failures in `host_telemetry.rs` (fixed) and a `Cargo.lock` missing `sysinfo` (recorded).
- [x] Layout witness green in all three profiles: 24 of 24.
- [x] Native screenshot workflow green, including the blurred mode-differentiation checks; inspect every captured surface by eye against the audit table. CI run 37297387912 green (on `zebes`); locally green on WebKitGTK, which renders slower than `zebes`. Not yet exercised on `phobos` in CI, since the runner cannot be chosen.

CI's `desktop` job (run 37297387853) landed on `phobos` and could not start Playwright's WebKit: the host lacks `libgtk-4-1` and `libavif13` (Mint 21.3 is not a Playwright-supported OS; it falls back to the Ubuntu 22.04 build). Installing them needs sudo, an owner action like the WebKitGTK packages. The gate now launches WebKit once and refuses with Playwright's install line instead of failing 24 tests. Every other CI job passed.
- [x] `cargo clean` in the worktree's Tauri target and remove any witness build output after the final gate. Removed the Tauri crate's target (4.3 GiB) and the native capture's release tree (1.6 GiB).

Owner action outstanding: provision `phobos` for the layout witness (`sudo apt-get install libgtk-4-1 libavif13`, or `sudo pnpm --filter giwri-desktop exec playwright install-deps webkit`). Until then a `desktop` job that lands on `phobos` refuses with that line.

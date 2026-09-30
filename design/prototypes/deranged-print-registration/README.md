# Deranged print-registration prototype

This standalone prototype isolates one proposed **Deranged-only presentation effect**: hard-edged spot-colour plates on explicitly conjured surfaces periodically drifting out of registration and returning to exact alignment.

It is a visual-design experiment, not workflow semantics.

## Design question

Thin-line geometry does not make print misregistration legible enough to carry a strong visual identity. The experiment therefore introduces a deliberately narrow class of **plate-bearing conjured matter**: faceted title slabs, inspector underprints, summoned lenses, projection cartouches, and similar presentation surfaces with enough blocked area for colour separation to become obvious.

The durable apparatus remains crisp and registered.

> **No plate, no misregistration.**

The intended distinction is:

- **structural machinery** — graph chassis, durable frame rails, node housings, rank scaffolds, permanent instrument registration: never displaced by presentation intensity;
- **Ritual conjured matter** — may use the same blocked spot-colour plates, tightly registered;
- **Deranged conjured matter** — the same plate geometry may drift apart and return to alignment over time.

This preserves the current doctrine that Deranged is the same coherent machine at higher presentation bandwidth rather than a damaged or mechanically unstable version of Ritual.

## Why blocked fills

Misregistration of one-pixel rails tends to read as glow, antialiasing error, or generic chromatic aberration. A hard-edged filled region produces a much clearer print-registration effect because the viewer can see one colour plate physically extending beyond another.

The plate must also carry **interior paint**, not merely the outer silhouette. If only the outside edge moves, the effect reads as a coloured halo around a stable panel. More importantly, a fixed filled inner panel creates a second visual chassis: the eye treats that inset edge as the "real" surface and demotes the moving colour to decoration.

The current prototype therefore removes the fixed interior panel entirely. The void/substrate is stable. Each spot-colour separation owns a fragmented set of blocked regions, internal bars, seams, stencil marks, and other paint. One transform moves all paint belonging to that separation coherently. Stable text and hit geometry may float above the substrate, but they do not receive a filled backing or fixed perimeter.

Blocked regions should not become ordinary SaaS cards. Candidate forms are:

- faceted underprints behind an inspector;
- narrow title or identity slabs;
- stepped cartouches;
- rank bands and active projection plates;
- asymmetric stencil fields;
- partial opaque regions inside otherwise open instruments;
- summoned analytical surfaces.

The fill is presentation material, not a new containment model.

## Motion model

The prototype uses a shared periodic **alignment envelope**. All colour plates return to zero offset together, then separate along independent direction vectors before returning again. This makes the effect read as registration slipping in and out rather than permanent chromatic shadowing.

Readable text and interaction geometry remain fixed for usability, but they float
over the stable substrate rather than sitting on a fixed inner panel. The
misregistration therefore remains visible at outer edges, internal seams,
cutouts, bars, and stencil marks throughout the conjured graphic.

Controls expose:

- Ritual / Deranged presentation;
- maximum separation;
- alignment-cycle duration;
- ink density;
- field energy;
- depth/parallax;
- overlap interference;
- field warp;
- forced snap-to-registration;
- re-conjuration;
- optional plate-locus debug marks.

Reduced-motion implementations should render the plates aligned rather than depending on animation.

## GPU field pass

The current prototype now includes a dependency-free **WebGL2 mask-field renderer**.

The authored SVG separations remain the canonical prototype geometry and are
retained in the document as a fallback. At startup, each separation is
rasterized to a mask texture. The GPU renderer samples those exact masks rather
than maintaining a second hand-authored approximation of the plate shapes.

The same mask drives several presentation channels:

- **plate fill** — the hard-edged spot-colour body;
- **edge emission** — energy is derived from mask discontinuities rather than a
  generic box glow;
- **depth/parallax** — gold, cyan, and violet occupy slightly different
  presentation-depth planes in Deranged mode;
- **overlap interference** — coincident plate regions can develop transient
  interference structure as separations drift;
- **field warp** — a thin apparition field forms near plate and cutout edges;
- **edge motes** — sparse particles are emitted only near geometry actually
  present in the plate mask;
- **materialization threshold** — the same masks are revealed through a spatial
  noise threshold when the surface is re-conjured.

This is deliberately a WebGL2 baseline rather than a second frontend
architecture. A future WebGPU backend can consume the same conceptual inputs:

```text
authored plate geometry
        |
   raster / SDF mask
        |
  +-----+-------------------+
  |     |      |      |     |
 fill  edge  overlap depth  field
        |
 presentation backend
```

The experiment therefore tests a stronger rendering law:

> **The visible construction and the field holding it together come from the
> same geometry.**

Ritual keeps registration exact and strongly damps depth, interference, warp,
and edge-field energy. Deranged exposes those rendering channels without moving
the canonical interaction geometry or durable apparatus.

The renderer falls back to the authored SVG plates if WebGL2 is unavailable.

## Sampling-stability pass

Thin authored marks exposed two temporal artifacts in the first GPU pass:
short dash segments flickered as they crossed subpixel boundaries, and the
derived edge field shimmered because small alpha changes were being amplified
by raw neighbor-difference sampling.

The prototype now treats temporal stability as part of the conjured material
contract:

- plate masks are rasterized at **4×** the authored SVG coordinate resolution;
- fine plate ink has a larger minimum stroke footprint, with dashed marks
  slightly heavier than continuous fine lines;
- supersampled mask textures use **trilinear mipmapped minification**;
- plate fill and edge extraction use screen-space derivatives (`fwidth`) to
  stabilize the mask's 0.5 coverage contour under motion and scale;
- the wider apparition halo uses an eight-direction neighborhood rather than an
  axial four-tap maximum;
- tiny presentation-scale breathing is reduced so it does not continuously
  phase-shift thin geometry;
- animated registration offsets are quantized to **quarter-pixel** increments,
  retaining visible drift without perpetual micro-crawl.

These are rendering constraints, not new visual semantics. The goal is for fine
conjured marks to look delicate without being numerically fragile.

> **If a feature is important enough to glow, drift, or interfere, it must have
> enough sampling footprint to survive those effects.**

## Semantic boundary

The prototype does **not** encode failure, uncertainty, stale state, execution progress, or instability. Deranged presentation preference is the only source of the ambient registration motion shown here.

If a future operational surface maps registration stability to actual measured state, that mapping must be explicit and inspectable under the normal ambient-state rules. Presentation-driven registration drift must not silently acquire semantic meaning.

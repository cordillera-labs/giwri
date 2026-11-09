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

The authored SVG separations remain the canonical prototype geometry. They now
also remain the **normal visible hard-ink layer** rather than asking the raster
shader to reproduce every crisp print edge. At startup, the same SVG
separations are rasterized to mask textures for the GPU field pass. This keeps
the visible print temporally stable while the field effects remain derived from
exactly the same authored geometry.

The same mask drives several presentation channels:

- **plate fill during materialization** — WebGL temporarily carries the
  appearing spot-colour body during re-conjuration, then hands the stable image
  back to the vector plate;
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
- presentation-scale breathing is removed from the plate sampling path so it
  cannot churn texture LOD on thin geometry;
- normal hard print edges are rendered by the authored SVG vector plates while
  the GPU concentrates on field emission, halo, interference, and transient
  materialization;
- registration motion remains continuous rather than quarter-pixel quantized,
  because quantization itself produced visible stepping once the vector layer
  became the stable ink surface.

These are rendering constraints, not new visual semantics. The goal is for fine
conjured marks to look delicate without being numerically fragile.

> **If a feature is important enough to glow, drift, or interfere, it must have
> enough sampling footprint to survive those effects.**


## Vector-ink / GPU-field split

The second stability pass makes the rendering boundary explicit:

- **SVG vector plates own the settled visible ink.**
- **WebGL owns the field around that ink.**
- During re-conjuration, the GPU temporarily owns the materializing fill and
  cross-fades back to the vector plate near the end of the reveal.
- Each colour has **one canonical presentation transform**. Registration drift
  and depth/parallax are composed once in CSS-pixel space, then consumed by
  both the SVG plate and its WebGL field mask. The shader must not add an
  independent per-colour motion.
- WebGL converts that shared transform to framebuffer pixels using the current
  device-pixel ratio before mask sampling, so high-DPI canvases cannot cause the
  field to lag behind its vector ink.

This avoids treating a raster mask as the final hard edge of the graphic while
still preserving the central experiment: the same authored plate geometry
drives both the visible image and the field holding it together.

Re-conjuration also no longer uses coarse value-noise threshold cells. The
materialization front is generated from domain-warped, multi-octave gradient
noise and its threshold width is expanded with screen-space derivatives. The
goal is a continuous apparition density field rather than visible rectangular
or cellular discontinuities.


The shared-transform pass also separates **hard ink** from **field visibility**:

- the SVG owns the settled hard edge;
- the GPU edge field deliberately extends beyond that edge using the wider mask
  halo, so the field remains visible without reproducing a second hard
  silhouette;
- interference is computed from overlap of those per-colour conjuration fields,
  with solid-ink overlap as a secondary contribution;
- interference contributes to **alpha as well as colour**. A transparent field
  layer must not rely on RGB contribution alone or it can disappear even when
  its colour math is correct.

This preserves the invariant that vector ink and GPU field share one transform
per colour while allowing the field to remain visually energetic.


## Outline field revision

A later visual pass removed the sparse point-mote channel. The motes read as
decorative particles placed over the surface rather than energy belonging to
the plate geometry.

The field is now organized into three material bands derived from each colour's
mask:

1. **vector ink** — the settled authored SVG plate;
2. **outline ring** — a distinct luminous exterior band immediately outside the
   vector edge;
3. **outer field** — a softer, wider apparition halo beyond the outline.

The outline and halo share the same canonical per-colour transform as the
vector ink. Interference is formed from overlap between those continuous
per-colour fields and uses broad traveling bands rather than isolated particle
speckles.

> **Energy follows the plate geometry; it is not sprinkled over it.**

## Semantic boundary

The prototype does **not** encode failure, uncertainty, stale state, execution progress, or instability. Deranged presentation preference is the only source of the ambient registration motion shown here.

If a future operational surface maps registration stability to actual measured state, that mapping must be explicit and inspectable under the normal ambient-state rules. Presentation-driven registration drift must not silently acquire semantic meaning.

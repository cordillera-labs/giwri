# Conjured material candidates

This prototype compares three candidate **substances** for GIWRI conjured
matter. It is a visual-design experiment, not workflow semantics.

It succeeds `deranged-print-registration/`, which stays in place as the
baseline. That study established the structure: durable apparatus versus
conjured matter, one shared transform per colour layer, and a field derived
from the same authored geometry. Its surfaces still read as flat digital
vector panels with a glow. This pass asks a different question:

> **What does magic look like?**

The target is a real user interface made of conjured magic instead of digital
electronics. Anti-real design and maximalism are inspirations. Print techniques
(misregistration, overprint, colour mixing) are lifted and repurposed to
suggest embedded physicality, not reproduced as print and not rendered as a
clean sci-fi hologram.

## Candidates

All three share identical geometry, drift, binding, pointer response and
particle emission rules. Only the substance differs.

| | Substance | Overprint means | Drift means | Shedding |
|---|---|---|---|---|
| A | **Suspension**: pigment held in a liquid that is not there | clouds of pigment diffuse into new colours | layers pull through the medium, trailing tendrils | pigment flecks on slow currents |
| B | **Lamina**: thin sheets of conjured mineral, stacked | stacked translucent sheets deepen and saturate | laminae slide; cleavage veins catch light | sparse glints |
| C | **Cinder**: smouldering light held in shape | overlaps burn hotter and paler | strained edges flare and smoke | rising embers |

## Shared material rules

- **Varying translucency.** Density varies inside every shape; the void shows
  through thin regions. No candidate uses a flat uniform fill.
- **Texture belongs to the layer.** Grain, cells and veins are computed in the
  layer's own coordinates, so texture moves with its matter.
- **Overprint is coverage mixing.** Overlapping layers produce their own pair
  colours (gold and cyan make GIWRI green) instead of z-stacking.
- **Matter lags its transform.** Each layer samples where it was a moment ago,
  so motion leaves trails rather than sliding rigidly.
- **Organic drift with binding.** Separation follows several incommensurate
  timescales, with a small tremor only while strained, and repeatedly
  returns to exact registration. On return the binding takes hold: boundaries
  tighten, the wobble stills, and loose particles are drawn home.
- **Particles are shed, not sprinkled.** Emission comes from the authored
  edges, weighted by how far each layer is strained, with velocity from the
  edge normal and the layer's motion. A curl-noise flow field keeps them
  swirling instead of pooling.
- **Attention holds the binding.** Near the pointer, matter thickens and bends
  back toward registration, and loose particles are stirred. This responds to
  the operator, never to workflow state.
- **The apparatus never moves.** Rails, loci and readable text are fixed and
  carry no backing panel.

Hologram tells to avoid: scanlines, RGB split, uniform edge glow, glitch
streaks, flicker, and perfectly even transparency.

## Using it

- **Compare** shows the three candidates side by side on the same specimen.
- **Focus** shows one candidate in a fuller composition. Keys `1`/`2`/`3`
  switch candidates, `f` toggles the view, `b` forces a binding, `r`
  re-conjures, and space pauses.
- **Ritual** keeps registration exact and the motion slow; **Deranged**
  exposes strain, trails, tendrils, smoke and more shedding.
- Reduced motion renders aligned and still, with no particles.

Capture aids: `?fixed=1` advances a fixed 1/30 s per frame, and `warm(seconds)`
in the console advances the simulation without rendering. Software-rendered
headless browsers run this at about 1–2 fps, so captures without these show
almost no elapsed time.

## Semantic boundary

As with the baseline study, nothing here encodes failure, uncertainty,
staleness, progress or instability. The Deranged presentation preference and
the operator's pointer are the only sources of motion. Any future mapping from
measured state to strain or shedding must be explicit and inspectable under the
normal ambient-state rules.

## Open questions

- Which substance, or which blend? Suspension's bloom and tendrils, Lamina's
  cleavage, and Cinder's rim flare could each serve different surface roles.
- Cinder's cyan veins can read as electrical plasma; a warmer vein model may be
  needed if it survives.
- Particle density and size need judging at real frame rates on hardware GPUs.
- Readable text over dense matter still relies on a void-coloured text shadow.

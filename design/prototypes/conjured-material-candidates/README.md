# Conjured material candidates

This prototype explores the **substance** for GIWRI conjured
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

## Material pass (c4c826e7): Suspension chosen

The first pass compared three substances on identical geometry:

- **Suspension** (pigment held in a liquid that is not there) was closest.
- **Cinder** (smouldering light, rising embers) was interesting but too
  visually distracting: constant flicker and bright veins pull the eye even
  when nothing is happening.
- **Lamina** (stacked mineral sheets) read as stained glass rather than magic:
  hard cells and facets look assembled, not conjured.

Lesson: the matter should be quiet at rest and lively only under strain, and
it should read as one substance, not as pieces. Lamina and Cinder remain in
history at that commit.

## Current pass: Suspension variations

| | Variation | Character |
|---|---|---|
| 1 | **Dense ink** | heavy pigment, firm edge hold, little clear void, short trails; the most present |
| 2 | **Vapour** | thin pigment, mostly void, long tendrils and rising wisps, many long-lived flecks; the most ghostly |
| 3 | **Pigment bloom** | colour gathers in clouds and edge rings; overprint mixing pushed so meetings read as new colour |

Each variation is a parameter set on one Suspension shader: density range,
cloud contrast and scale, edge bloom, edge hold, tendril strength and reach,
grain, pair-colour boost, and text-clearing strength.

Two shared additions in this pass:

- **Edge hold**: a narrow, broken inner band of pigment that keeps the
  faceted silhouette legible without becoming a drawn outline.
- **Text clearing**: the matter thins around readable text with an irregular,
  slowly moving margin, so text is legible without a backing panel.
- **Spark** (optional, off by default): the one idea kept from Cinder, a faint
  travelling brightening along strained edges at peak strain only.

## Selection study: Dense ink reacting to selection

Dense ink was preferred among the variations. The **Selection** view (`s`)
tests matter that reacts to selection. Selection is real interface state the
operator chose, so matter that responds to it is honest in the same way as
the pointer response.

> **Selection is where the binding holds.**

- **Radio group as one pool of ink.** The options share one body of
  pigment, joined by a channel. The selected option holds dense, registered
  ink; the rest of the pool is thin and keeps drifting. Changing the choice
  sends a slug of pigment through the pool, with flecks travelling from the
  old option to the new one, and the ink settles under the new choice.
- **Selectable cards.** Unselected cards are only their rails. Selecting a
  card condenses ink beneath it through a density front, with flecks drawn in
  from around it; releasing it lets the ink disperse.
- **Press** gives a brief compression pulse under the pressed option.
- Geometry comes from the live DOM layout and is rebuilt on resize.
- Keyboard: arrow keys move the radio selection (roving tabindex); Space or
  Enter toggles a card.

Guardrails:

- The ink shows only that something is selected, never quality, health or
  progress.
- Every option also carries a plain state mark (a filled diamond), so the
  selection never depends on the effect, the GPU or motion.
- With reduced motion, weights change immediately with no transfer or
  particles.
- All options use the same palette. A colour-to-meaning mapping would need to
  be documented first.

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

- **Compare** shows the three variations side by side on the same specimen.
- **Focus** shows one variation in a fuller composition. Keys `1`/`2`/`3`
  switch variations, `f` toggles the view, `b` forces a binding, `r`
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

- Dense ink is preferred; does it hold up on larger surfaces such as an
  inspector, or only on small controls?
- Which other controls should react to selection (tabs, projection switches,
  graph node selection)?
- Should the variation depend on surface role (for example, Dense ink for
  inspectors, Vapour for transient apparitions)?
- Is Spark worth keeping at all?
- Particle density and size still need judging at real frame rates on hardware
  GPUs.

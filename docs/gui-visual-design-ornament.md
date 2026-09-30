# GIWRI GUI ornament, ambient fields, and reactive seals

**Status:** product/interface design direction; non-normative with respect to execution semantics  
**Scope:** extension of the symbol, ornament, texture, and GPU-field guidance in [`gui-visual-design.md`](gui-visual-design.md)  
**Authority boundary:** this document defines presentation rules only. Any ornament derived from GIWRI state remains a projection of canonical state, never a second source of truth.

**Related design note:** [`gui-instrument-materiality.md`](gui-instrument-materiality.md) distinguishes physical, conjured, and hybrid instruments and narrows the allowed mechanical use of jewels, pivots, gears, and other constructed components.

This note develops the visual doctrine around three related ideas:

- ritual ornament should come from a coherent construction grammar rather than unrelated decoration;
- some ornament may have real rendering mechanics, including particle fields and state-derived behavior;
- decorative richness may suggest physical or magical instrumentation, but apparent components should imply a plausible function rather than exist only because they look occult.

The governing constraint remains the main GUI doctrine:

> **The interface may be theatrical. The state may not be fictional.**

---

## 1. Geometric ornament as executable field grammar

GIWRI's ritual geometry should not merely resemble a functional symbolic system. Where practical, the rendering implementation should give that geometry **actual visual mechanics**.

A useful compositional precedent from historical seals and talismanic diagrams is the placement of heterogeneous symbols between concentric boundaries. GIWRI may borrow this compositional principle without copying historical glyph vocabularies directly. A ring may contain several distinct marks because each mark is a locus in the visual field rather than because the surface needed more decoration.

For GPU-backed instruments, identity marks, and high-intensity presentation modes, a visible glyph may correspond to an implicit field operator such as:

- attractor or repulsor;
- vortex or tangential-flow source;
- particle emitter or sink;
- species-selective affinity;
- falloff radius;
- oscillation or phase source;
- local noise or instability source;
- boundary or containment influence.

The field does not need to be drawn explicitly. Particle motion, glow, local distortion, or other secondary effects may reveal it indirectly. A design/debug view may expose the underlying influence envelopes when useful.

This produces a useful distinction:

**decorative meaning** may remain ambiguous, while **visual mechanics** should be deliberate.

A glyph need not claim that a Ritual is healthy, failing, probable, or causally influenced by that glyph merely because particles gather around it. But if the glyph visually behaves as an attractor, the renderer should actually contain an attractor at that locus rather than approximating the effect with unrelated random motion.

> **If a symbol bends the field, the renderer should know where the symbol is.**

This principle is especially appropriate for concentric identity seals. Rather than populating the annulus between two rings with repeated identical ticks, GIWRI may use a small vocabulary of heterogeneous field-bearing marks. Different glyph families can have stable rendering behaviors: hooked forms may induce circulation, radial forms may emit or repel, nested circles may collect, broken forms may introduce unstable or intermittent influence, and directional forms may bias flow.

These mappings are part of the **visual system**, not automatically GIWRI execution semantics. On operational graph surfaces, field motion must still obey the motion doctrine and should derive from real displayed state or an explicit UI transition. Identity marks, appearance previews, astronomical flavor instruments, and other explicitly non-semantic surfaces may use persistent field behavior as part of their declared presentation mode, provided it cannot be mistaken for workflow evidence.

### 1.1 Tetractys and constrained geometric scaffolds

The **tetractys** — ten points arranged in rows of one, two, three, and four — is a particularly promising geometric scaffold for GIWRI.

Its value is not that GIWRI should paste Pythagorean symbolism into the interface. It provides a compact triangular lattice with several useful properties:

- hierarchical depth is inherent in the `1 -> 2 -> 3 -> 4` arrangement;
- ten stable loci are available for particles, ornament, anchors, or construction lines;
- the same points can generate triangles, diagonals, nested relations, and symmetric/asymmetric subsets;
- simple numerical ratios can govern distance, timing, radius, or cadence;
- the structure remains recognizable when only part of it is visible.

A tetractys may therefore exist beneath an instrument without being drawn literally. Its ten loci can become particle emitters, attractors, registration points, intersection sites, animation phase origins, or anchors for secondary geometry. A more explicit instrument may expose the lattice when doing so serves the interaction.

Likewise, Pythagorean ideas of ratio and harmony are useful as **construction discipline**. Ring radii, subdivision counts, animation periods, and geometric intervals can be related through simple documented ratios rather than arbitrary hand-tuned numbers. This can give complex ritual surfaces an underlying coherence even when the operator never sees the generating scaffold.

> **Sacred geometry should be constructed from constraints, not pasted on as texture.**

The strongest form of this idea is a rendering system in which changing the geometric construction also changes the behavior of the surrounding field. Moving a locus moves its attractor. Changing a ratio changes the resulting cadence. Removing a symbol removes its influence. The visible diagram and the visual simulation are then two projections of the same construction.

This does **not** establish a universal magical geometry or spell algebra in Necroburough lore. Existing compositional-magic canon establishes that geometry can be one of the variables on which magical behavior depends while explicitly rejecting a globally derivable hard magic system. Pythagorean ritual geometry and the tetractys are therefore, at present, **GIWRI visual-design hypotheses and potential lore research directions**, not established setting physics.

> **Ornament may be non-semantic. It should not be mechanically arbitrary.**

---

## 2. Ambient perceptual learning

GIWRI may deliberately encode real project, Grimoire, Ritual, execution, and historical-summary state into **ambient ornament and field behavior**.

The purpose is not merely to make the interface more visually elaborate. Ambient encoding provides a low-bandwidth perceptual channel that operators can learn through repeated exposure.

A new operator may initially perceive particles gathering around certain glyphs, one region of a Ritual appearing more fractured than another, a seal whose outer field is unusually turbulent, dense violet echoes around a frequently reused path, or a quiet tightly registered instrument beside a noisy displaced one. At first these may simply read as visual character. With repeated use, the operator may begin associating those patterns with the underlying system state before consciously inspecting the corresponding metrics.

The intended progression is:

```text
spectacle
    |
recognition
    |
familiarity
    |
preattentive intuition
    |
explicit inspection when needed
```

> **The operator should be able to learn the weather of the system.**

This does not replace explicit analytical presentation. Ambient encoding should exist alongside exact values, labels, inspectors, legends, provenance, uncertainty, and cohort definitions.

A useful hierarchy is:

**Explicit analytical state**  
Exact values, records, distributions, warnings, identities, and explanations.

**Structural visual state**  
Graph topology, region boundaries, port families, authority relations, containment geometry, and other directly inspectable structure.

**Ambient perceptual state**  
Contour weathering, field turbulence, particle behavior, orbital cadence, registration stability, echo density, glow character, and other secondary visual effects derived from the same underlying evidence.

Ambient channels should be stable enough that operator familiarity transfers between sessions and projects. If elevated temporal dispersion causes one visual behavior today, the same measurement should not arbitrarily produce a different behavior tomorrow merely because another effect looked attractive.

The mapping does not need to be obvious at first glance. It does need to be discoverable.

> **A state-derived ornament may be mysterious at a glance. It must never be arbitrary.**

When a visual behavior is derived from real state, inspection should expose at least:

- the source metric or state;
- the transformation used to drive the visual channel;
- applicable cohort or time basis;
- support and uncertainty where relevant;
- the visual-mapping version where reproducibility matters.

Critical warnings, authority decisions, failures, and operator actions must never depend on ambient recognition alone. They require explicit textual or structural presentation. Ambient encoding is an additional perceptual channel, not a substitute for accessible state communication.

Likewise, reduced-motion, subdued, and GPU-disabled modes must preserve the underlying information through static geometry or explicit inspection even when animated field behavior is absent.

The long-term objective is not that an expert memorize an occult legend. It is that repeated correspondence between state and appearance produces useful intuition naturally.

> **First impressive, then familiar, then informative.**

---

## 3. Reactive identity seals

The primary GIWRI sigil and related project/Ritual seals may function as **reactive identity instruments** rather than completely static logos.

A reactive seal has four conceptually separate layers.

### 3.1 Canonical skeleton

The recognizable identity of the mark remains invariant. For the current GIWRI sigil this includes the major triangular, axial, circular, and central-core relationships.

The canonical skeleton must remain recognizable:

- with animation disabled;
- without GPU rendering;
- at small sizes;
- in monochrome or reduced-color use;
- across different projects and execution states.

A reactive identity system must never require transient effects to reconstruct the actual logo.

### 3.2 Derived identity ornament

Secondary features may be deterministically derived from stable project or Ritual properties.

Possible channels include:

- annular glyph selection;
- glyph orientation and ordering;
- registration marks;
- subdivision pattern;
- secondary radial geometry;
- tetractys or other latent construction loci;
- stable attractor locations;
- phase offsets;
- selected symmetry breaks.

This layer gives different projects or Rituals distinctive seals without changing the canonical GIWRI skeleton.

Stable identity variation should preferably derive from a stable explicit identity or visual seed rather than incidental properties such as an absolute filesystem path.

### 3.3 Historical weathering

Longitudinal observations may alter secondary construction and field characteristics.

Examples include:

- reliability affecting contour closure or fracture;
- uncertainty affecting registration solidity;
- temporal dispersion affecting phase stability;
- reuse or revenance influencing violet echo structures;
- traversal concentration influencing orbital density;
- sample support influencing whether construction appears faint, provisional, or firmly etched.

These mappings should reuse the same visual grammar used elsewhere in the application rather than creating a special unrelated statistical language for the logo.

### 3.4 Live field behavior

Current execution state may affect the seal's dynamic field without changing its canonical geometry.

Examples include:

- active Wakings energizing one or more field loci;
- a pending Vigil activating an authority orbit;
- current traversal producing a localized perimeter pulse;
- competing or unresolved state increasing controlled interference;
- particle flow responding to glyph attractors;
- replay causing the seal to reconstruct historical field state at the selected display time.

The seal may therefore appear alive while remaining an explainable projection of actual state.

> **A seal may feel alive. It must still be reproducible.**

The annulus between major rings is especially suitable for this treatment. Heterogeneous visible glyphs may each correspond to an implicit particle or field operator. Their arrangement can simultaneously provide project identity and influence animated behavior.

The operator does not need to understand these correspondences to recognize the project. But the rendering system should actually use them. Moving or changing a glyph should change the associated field rather than leaving an unrelated particle effect in its place.

> **The visible construction and the rendered behavior should come from the same geometry.**

Presentation intensity is a separate concern. A subdued presentation may render only the canonical skeleton and static derived ornament. A ritual presentation may add restrained trace motion, slow orbital movement, or subtle field response. A deranged presentation may expose richer particle simulation, distortion, interference, bloom, and GPU field behavior.

Changing presentation intensity must not change the underlying state mapping.

Conceptually:

```text
canonical geometry
       +
stable identity parameters
       +
historical derived state
       +
current displayed state
       |
visual field model
       +
presentation intensity
       |
rendered seal
```

Reactive seals should have an inspect/debug presentation capable of revealing generated glyph loci, particle field operators, latent geometric scaffold, metric-to-visual mappings, stable seed or identity source, current field parameters, and visual-mapping version.

Reproducibility here means that the **construction and field parameters** are deterministically recoverable from their inputs. GPU simulation does not necessarily need bit-identical raster output across hardware when floating-point or timing differences make that impractical.

> **The seal changes because the system changed, not because the renderer wanted something interesting to do.**

---

## 4. Functional loci: lenses, crystals, cores, and jewels

Some existing visual prototypes use jewel-like or crystalline elements. They are compatible with GIWRI's visual language only when they read as **instrument components with implied function**, not treasure-like decoration.

> **No decorative jewels. Only functional loci.**

A jewel-like element, lens, crystal, inset stone, or luminous core should suggest a plausible role in the visual instrument grammar. Useful interpretations include:

- **magic scintillator** — visibly responds to nearby field activity or particle flux;
- **lens** — focuses, samples, refracts, or selects a visual field;
- **aether flux core** — a stabilized energetic or field-shaping medium, analogous in visual role to a magnetic core, ferrite, transformer steel, optical medium, or other engineered material that constrains a field;
- **registration crystal** — alignment, calibration, synchronization, or phase reference;
- **containment capsule** — visibly holds or bounds an active field;
- **witness stone / signal jewel** — a compact state transducer or threshold indicator.

Where practical, functional loci should participate in the same ambient-state system as surrounding ornament. Their visible properties may derive from real project, Ritual, execution, or historical-summary context.

Possible channels include:

- brightness -> activity or field intensity;
- pulse cadence -> timing or event cadence;
- color bias -> a documented state family;
- clarity/cloudiness -> uncertainty, weak support, or incomplete resolution;
- flicker, fracture, or unstable internal registration -> instability where a documented mapping exists;
- internal particulate flow -> active execution or field interaction;
- phase lag -> delayed or stale displayed state;
- violet ghosting or multiple reflections -> reuse/revenance/history where that mapping is appropriate.

These mappings remain redundant with explicit state presentation. A crystal must never become the only way to know that a warning, gate, failure, or authority condition exists.

Functional loci should be **scarce**. Good locations include the center of an identity seal, important ring intersections, triangle or frame transfer points, selected-object instruments, Vigil authority surfaces, astronomical instruments, and other places where the surrounding construction plausibly needs a sensor, core, lens, registration point, or field medium.

A practical rejection test is:

> **If removing the jewel changes nothing about the implied mechanism, it probably should not be there.**

Material appearance may vary with implied function. Smoky glass, opalescent lenses, translucent green flux material, cyan optical media, violet fractured cores, or dark metallic housings with internal emission are all plausible when the choice reinforces a defined visual role. They should not become a collectible-fantasy material palette detached from the instrument's behavior.

---

## 5. Textured filigree, borders, and gold ornament

GIWRI's linework does not need to remain perfectly clean flat vector geometry everywhere. Selected borders, filigree runs, gold ornament, inscriptions, and major ceremonial frames may use **controlled surface texture** to avoid reading as generic pristine HUD line art.

Promising treatments include:

- distressed or incomplete gilding;
- speckled metallic deposition;
- etched or engraved roughness;
- plotted-line variation;
- slight thickness irregularity;
- tiny interruptions or pits;
- subtle color variation across a nominally gold contour;
- restrained registration offset between ornamental layers;
- localized wear or weathering when derived from real history rather than applied uniformly.

The target is closer to **gilded filigree integrated into a dark instrument surface** than to a photoreal brass frame. Texture should enrich anti-real graphic construction rather than turn the UI into a simulated physical prop.

Texture is especially promising for:

- major instrument borders;
- identity seals;
- cartouches and title frames;
- gold inner contours;
- sparse filigree around functional loci;
- ceremonial Vigil framing;
- project/Ritual seals;
- longitudinal weathering that already has a documented empirical mapping.

Avoid covering every line with the same procedural distress. Ordinary graph edges, machine-readable geometry, small controls, and dense analytical regions usually benefit from remaining crisp. Textured ornament should create hierarchy by contrast with precise technical linework.

When texture carries no data meaning, it may still be aesthetic, but it should remain reproducible through a stable seed or repeatable material procedure where feasible. When texture *does* encode historical or current state, that mapping must be inspectable under the ambient-perceptual rules above.

A useful construction split is:

```text
precise technical geometry  -> crisp
stable ceremonial structure -> lightly textured
historical weathering       -> state-derived texture
active field                 -> light / motion / particles
```

> **Ornament may show its material history without pretending the whole interface is made of material.**

### 5.1 Blocked spot-colour plates and haunted registration

A stronger registration effect requires more than offset line art. One-pixel
rails have too little visual mass; small offsets tend to look like bloom or
chromatic aberration rather than independent print plates.

A useful Deranged-specific experiment is therefore to give selected **conjured**
surfaces hard-edged blocked underprints rendered as multiple spot-colour layers.
The same faceted silhouette can be rendered separately in authority gold,
inspection cyan, historical violet, or another constrained palette derived from
the normal GIWRI colour system.

The compositing model is approximately:

```text
canonical conjured silhouette
        |
  +-----+-----+
  |     |     |
 gold  cyan  violet     <- hard-edged presentation plates
  |     |     |
  +-----+-----+
        |
registration envelope   <- Deranged presentation only
        |
stable dark/ink layer   <- text, controls, hit targets stay registered
```

The important split is between **plate geometry** and **machine geometry**.

A plate should carry its **interior paint as well as its outer silhouette**. Offsetting only a surface perimeter produces a coloured halo rather than convincing registration error. Interior underprints, bars, title slabs, block fills, and other paint marks assigned to a given separation should therefore share one transform with that plate. Text, hit targets, and the stable dark/ink interaction layer may remain fixed above the shifting colour separations for legibility.

Machine geometry remains canonical:

- graph topology and route geometry;
- durable node housings;
- primary frame rails;
- permanent instrument registration;
- interaction bounds and controls.

Plate geometry may separate only when the surface is explicitly conjured:

- inspector underprints;
- summoned lens fields;
- title slabs and cartouches;
- active projection plates;
- rank or selection underlays;
- other blocked apparition surfaces.

> **No plate, no misregistration.**

The strongest motion is not random jitter. All plates should periodically return
to exact registration so the operator sees both the intended construction and
its Deranged separation. A shared low-frequency alignment envelope can drive the
magnitude of the effect while each colour plate has its own fixed or slowly
varying direction vector.

This suggests:

```text
offset_plate_i(t) = alignment_envelope(t)
                    * amplitude
                    * direction_i(t)
```

where the alignment envelope reaches zero at repeatable moments. The plate
vectors may wander slightly between those moments, but the canonical silhouette
never changes.

The effect should remain sparse. If every surface carries three moving fills,
the interface becomes muddy and the registration stops reading as special.
Blocked plate-bearing matter should therefore be concentrated on surfaces that
already behave like apparitions or summoned analytical objects.

This is currently a **presentation experiment**, not an empirical-state mapping.
Deranged preference may justify the ambient motion because the presentation
profile is its source. The effect must not imply instability, uncertainty,
failure, or stale data unless a future explicit mapping says so. If an
operational mapping is later introduced, it must remain inspectable and distinct
from the presentation-only baseline.

The isolated experiment lives at
[`design/prototypes/deranged-print-registration/index.html`](../design/prototypes/deranged-print-registration/index.html).

---

## 6. Candidate reactive-seal mapping profile

The following is a design hypothesis for future prototypes, not a frozen semantic contract.

| Source | Scope | Candidate visual channel | Constraint |
| --- | --- | --- | --- |
| stable project identity / visual seed | project | outer-ring glyph vocabulary and ordering | non-semantic; must not imply quality |
| Ritual structural fingerprint | Ritual revision | latent scaffold / radial subdivision | projection must be versioned and explainable |
| tetractys scaffold | presentation | ten hidden field loci | visual-design hypothesis only |
| historical completion rate | cohort | closure of a secondary contour | never live progress |
| sample support | cohort | construction solidity | expose support/cohort |
| timing/outcome dispersion | cohort | registration stability / field turbulence | use a named documented statistic |
| p50 duration | cohort | temporal coil or slow cadence | never a deadline |
| retry behavior | cohort | nested attempt marks | distinguish from revenance |
| exact reuse | cohort/current | violet echo density | preserve reuse semantics |
| revenance | cohort/current | returning violet orbital structures | distinct from retry |
| traversal concentration | cohort | particle traffic / stream affinity | bound normalization |
| active Wakings | live | energized loci / bounded particle population | exact counts remain inspectable |
| pending Vigil | live | gold authority orbit / locus | must not imply outcome |
| unresolved input state | current | localized interference/refraction | pair with explicit warning |
| severe terminal failure | current | localized red discontinuity | red remains scarce |
| historical regime comparison | cohort comparison | displaced ghost architecture | identify compared cohort |
| replay time | UI state | field reconstruction at display timestamp | follows display clock |
| appearance intensity | preference | rendering amplitude only | must not change source-state semantics |

A useful implementation layering is:

```text
L0 — CANONICAL
GIWRI invariant skeleton

L1 — IDENTITY
stable project/Ritual-derived variation

L2 — HISTORY
longitudinal statistical weathering

L3 — LIVE
current execution projection

L4 — EXPRESSION
subdued / ritual / deranged rendering intensity
```

The critical constraint is that **L4 never feeds backward**. Deranged presentation may reveal much richer simulation of the same L1-L3 state, but it must not invent new state.

For particle-backed ornament, the SVG/scene glyph and GPU field source should share one underlying locus rather than duplicating geometry by eye:

```text
visible glyph locus ----+
                        +--> one shared field source
GPU attractor ----------+
```

That is the distinction between a shader decorating a diagram and a shader exposing behavior latent in the diagram.
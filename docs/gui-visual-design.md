# GIWRI GUI visual design

**Status:** product/interface design direction; non-normative with respect to execution semantics  
**Scope:** visual language, interaction posture, rendering architecture, responsive surfaces, and UI conventions for a future GIWRI GUI  
**Authority boundary:** technical semantics remain owned by the architecture documents. The GUI is a projection and authoring client over those semantics, never a second source of truth.

This document records the visual and interaction direction developed through GIWRI interface prototypes. It intentionally sits above the execution kernel and below any one frontend implementation.

The current product architecture already establishes several constraints that the GUI must respect:

- a future GUI editor calls the same structured workflow-authoring/history operations used by CLI and agents rather than maintaining a parallel model;
- raw-text Ritual editing remains valid and may produce unregistered workflow changes that require reconciliation rather than fabricated lineage;
- GIWRI remains semantically opaque to node purpose;
- data flows by immutable value reference;
- retries and revenance are different operations with different identities;
- Capture and Publish are explicit engine-side mutable-boundary operations;
- a future Vigil selects among declared continuations and does not mutate the authority of an existing Waking.

The visual design should make those distinctions easier to see, not hide them behind decorative lore.

---

## 1. Product posture

The GUI should feel closer to a **systems strategy game, creative tool, or command instrument** than to a conventional enterprise workflow dashboard.

The target is not gamification. There should be no fake scores, achievements, decorative progress bars, or invented "AI thinking" indicators. The useful borrowing from games is the ability to maintain situational awareness over many interacting entities and to make a complex system spatially explorable.

A useful shorthand is:

> **A systems strategy game whose world happens to be your actual computation.**

The interface should reward long-term operator familiarity. Stable regions, repeatable visual grammar, peripheral signals, and deep drill-down matter more than presenting every concept as a friendly self-contained card.

GIWRI should look like one coherent computational instrument, not a pile of reusable SaaS components.

---

## 2. One ontology, two renderings

GIWRI may expose two presentation modes over the same underlying state.

### 2.1 Grounded technical mode

Grounded mode uses canonical engineering language and minimizes theatrical interpretation.

Examples:

- Activation
- Waking
- ResolvedInputSet
- InputConflict
- ReuseDecision
- ActivationResolution
- Capture
- Publish
- RuntimeResolution
- control traversal
- exact reuse
- RitualRevision
- Bloodline

This mode is appropriate for debugging, implementation work, architecture review, formal explanation, paper figures, reproducibility, and situations where visual ambiguity would be costly.

### 2.2 Deranged lore mode

Lore mode may use the established GIWRI mnemonic vocabulary and stronger visual treatment.

Examples:

- Ritual
- Summon
- Vigil
- Mori's Index
- Stash
- Revenance
- Bell Tower
- Ossuary / Reliquarian language where already established

Lore mode is not a different semantic model. It is a rendering layer.

> **One ontology, two renderings.**

A lore label must always resolve to a technical object or action. The UI must never invent lore-only state that cannot be explained in canonical terms.

### 2.3 Mixed presentation

A mixed mode is often desirable. For example:

- **Vigil Gate** as the large presentation label;
- **durable human judgment gate** as the technical subtitle;
- exact record identities and policy details in the inspector.

This is preferable to hiding the technical model in favor of metaphor.

### 2.4 Presentation profiles must differ structurally

The desktop currently exposes **Subdued**, **Ritual**, and **Deranged** presentation profiles over the same canonical system. They are not three semantic modes and should not collapse into a single interface with different brightness, saturation, or ornament density.

Their defaults should remain visibly distinct at the level of expressive bandwidth:

- **Subdued** — grounded technical registration: orthogonal geometry, restrained drafting marks, explicit datums, hard housings, sparse ornament, and minimal motion;
- **Ritual** — the canonical hybrid GIWRI workstation: constructed and conjured geometry in balance, beveled circuit-like conduits, faceted authored frames, diamond/chevron loci, ceremonial typography, peripheral seals, and restrained state-bound effects;
- **Deranged** — **Ritual at maximal presentation bandwidth**: the same machine skeleton, node positions, rank buses, cradles, instrument registers, and durable control geometry remain stable while the renderer adds richer field layers, animated conduits, spectral echoes, particles, luminous secondary contours, stronger parallax, denser ornament, and more elaborate GPU/WebGL/WebGPU effects where available.

The profiles may share exact node positions, graph connectivity, ports, identities, host-backed facts, and most durable instrument geometry. That continuity is desirable: Deranged is not a damaged or mechanically unstable Ritual interface. Small phase offsets, echo copies, field drift, or registration noise may appear as **effects**, but tilting panels, scattering controls, breaking rank alignment, or making the apparatus look physically disassembled should not be the primary distinction.

Ritual is the canonical high-authorship machine grammar. Deranged inherits that grammar and spends a much larger rendering budget on top of it. A user moving from Ritual to Deranged should recognize the same authored apparatus immediately; what changes is the amount of animated, luminous, layered, and ornamental information the presentation system is willing to render.

A useful coarse acceptance test is:

> **Blur the three Viewer screenshots until labels and fine ornament disappear. Subdued should remain obviously quieter; Ritual and Deranged may retain substantially similar durable silhouettes, but Deranged should still read as denser, more field-filled, and more visually energetic.**

The native screenshot workflow may automate a coarse-signature check, but that check must not force Deranged to distort the physical chassis merely to obtain a larger pixel-distance score. Density, field extent, layering, and energy are valid differentiators.

This criterion exists to prevent presentation profiles from degenerating into palette swaps without turning structural instability into a requirement.

### 2.5 Startup surfaces are instruments, not onboarding pages

The first-run and project/Ritual selection surfaces should use the same authored
workstation grammar as the Viewer rather than falling back to conventional
centered product-choice or setup-page composition.

The first-run surface is a **presentation calibration instrument**. It owns one
decision only: the local Subdued / Ritual / Deranged presentation preference.
It should expose one dominant live specimen whose construction changes as the
operator moves among indexed profile detents. The profile controls are positions
on one instrument, not three miniature product previews. Structural typography,
calibration datums, and the changing specimen should do the explanatory work;
equal cards, recommendation badges, and duplicated current-profile panels should
be avoided because they restore conventional onboarding-page hierarchy. Ritual
may remain the initial/default detent without being marketed as a superior tier.

The calibration apparatus itself must inherit the selected profile's rendering
grammar, not merely recolour a fixed drawing. Subdued should become a compact
orthogonal drafting/scope machine with explicit datums and restrained type.
Ritual should become the canonical asymmetric hybrid apparatus, with constructed
plates, authored conduits, ceremonial typography, and restrained effects.
Deranged should keep that same apparatus mechanically coherent while demonstrating
the additional rendering bandwidth of the profile: denser field layers, animated
route traces, spectral echo geometry, stronger bloom, richer orbital/ritual
ornament, phase copies, and more elaborate motion. The first-run capture should
teach that Deranged means **more rendering**, not **a machine falling apart**.

Ritual and Deranged calibration may also borrow the Viewer's **graph field
grammar** so the profile preview teaches the operational visual language before
a project is opened. Long-span conduits, rank-like registers, sparse node/port
marks, ghost indices, and shallow route traces are appropriate as
presentation-only specimen geometry. They must not depict a real project graph,
execution state, readiness, progress, or host-backed topology. Ritual should
show this grammar crisply with restrained motion. Deranged should reuse the same
geometry and connectivity while adding animated dash travel, spectral copies,
field modulation, halos, and ornamental overlays; the graph chassis itself
should remain registered. Subdued should retain only ordinary drafting datums
rather than the richer graph field.

The selection surface is a **resolution machine**. Its visible facts are
host/project resolution, project-authored tracked bindings, the current selected
binding, and the available continuation into the Viewer. Those facts may be
registered spatially as a host/project register facing an authored-binding
chamber with a downstream Viewer terminus. Static registration seams are useful;
arrows, pulses, or other marks that imply runtime dataflow are not.

Both surfaces should remain recognizable as part of the same instrument family
as the operational Viewer: severe sans display type, peripheral reference rails,
asymmetric massing, hard constructed boundaries, and sparse conjured geometry.
They should not become visually quieter merely because they occur before the
Viewer.

---

## 3. Anti-real magitek direction

The visual target is **anti-real magitek**: an outrageous synthesis of high technology, ritual notation, ethereal computation, and municipal occult engineering.

The desired result should not look like:

- generic cyberpunk;
- generic dark fantasy;
- a gothic tomb with software panels placed on top;
- an industrial control panel with ritual symbols pasted on;
- a modern SaaS app with neon gradients;
- "AI dashboard" concept art whose complexity is mostly decorative.

It should look like a computational culture with its own mature symbolic language.

### 3.1 Anti-real means designed, not simulated

The interface should not rely primarily on photoreal material simulation.

Prefer:

- flat or lightly textured dark fields;
- precise line work;
- diagrammatic geometry;
- symbolic framing;
- hard graphic contrast;
- selective bloom;
- etched or plotted marks;
- abstract sigils;
- sparse grain, halation, registration drift, and signal noise.

Avoid trying to make every panel look physically made of brass, stone, glass, or bone. The interface is not a photograph of a prop.

The design should communicate magic by changing the **graphic logic of the system**, not by surrounding ordinary UI with fantasy objects.

### 3.2 Plate-bearing conjured matter and Deranged registration

Print-style misregistration is only visually useful when there is enough filled
area for separate colour plates to become legible. Offsetting thin rails alone
usually reads as glow, antialiasing error, or generic chromatic aberration.

GIWRI therefore distinguishes **durable structural geometry** from a narrower
class of **plate-bearing conjured matter**.

Durable structure includes graph chassis, node housings, rank scaffolds, primary
frame rails, permanent instrument registration, and other geometry that defines
the machine itself. This geometry remains aligned in all presentation profiles.

Plate-bearing conjured matter may include:

- faceted underprints behind a summoned inspector;
- narrow title or identity slabs;
- stepped cartouches;
- active projection plates;
- rank bands;
- asymmetric stencil fields;
- blocked regions inside an otherwise open instrument;
- summoned analytical lenses and similar apparition surfaces.

These filled regions are not a return to SaaS cards. They should remain partial,
faceted, asymmetric, and subordinate to the larger instrument. Their purpose is
to provide graphic material that can behave like a printed spot-colour plate.

Ritual may use these surfaces in **tight registration**. Deranged may render the
same canonical silhouette as several hard-edged spot-colour layers whose
registration periodically separates and returns to exact alignment.

> **No plate, no misregistration.**

The effect is presentation-scoped:

> **The apparatus stays aligned. Only conjured representation may drift.**

Misregistration should not move controls, text hit targets, graph topology, or
durable framing. Stable interaction geometry and readable text may remain fixed,
but they should not require a second filled inner panel or fixed perimeter.
Where the substrate is intentionally exposed, text may float directly over that
stable void while coloured print separations move around and behind it. Any
visible blocked surface matter should belong to a separation. This preserves
readability without making the drifting plates look like a halo around an
ordinary card.

Deranged registration should normally vary **in and out of alignment**, not sit
at one permanent offset. A shared alignment envelope can periodically bring all
plates back to canonical registration while individual plate vectors determine
how they separate between those moments. Reduced-motion presentation should
prefer aligned plates.

Presentation-driven registration drift does not imply failure, uncertainty,
staleness, progress, or any other workflow state. If registration is later
mapped to measured state on an operational surface, that mapping must be explicit
and inspectable under the normal ambient-state rules.

---

## 4. Shape language

The most important current correction is to reject the rounded-card defaults of contemporary app design.

### 4.1 Rounded rectangles are exceptional

Rounded rectangles should not be the default container shape.

They currently read as:

- SaaS;
- fintech;
- generic mobile design systems;
- "friendly futuristic app";
- interchangeable AI-generated component design.

Preferred forms include:

- hard rectangles;
- clipped or chamfered corners;
- split-corner frames;
- bracketed apertures;
- inset rails;
- cartouches;
- asymmetric plates;
- notched headers;
- open-sided containment frames.

Circles and rounded forms remain appropriate when their geometry has meaning, especially:

- ports;
- sigils;
- timers;
- orbital/radial diagrams;
- identity seals;
- status or field indicators.

For durable construction grammar, curves should be exceptional rather than a
generic signal for "more magical" or "more expressive." GIWRI's strongest
construction vocabulary is rectilinear, chamfered, stepped, and faceted.

> **Curves are semantic geometry, not ornamental construction.**

Smooth curves are strongest when they describe something intrinsically radial,
orbital, optical, temporal, field-like, or otherwise continuous. Frames, rails,
panel corners, graph housings, and ordinary conduit construction should default
to straight runs, chamfers, diamonds, chevrons, stepped joints, and explicit
angular terminals.

### 4.2 One instrument, not cards all the way down

The screen should read as one integrated instrument whose surface contains chambers, rails, apertures, and inscriptions.

Avoid vertically stacking several self-contained cards with equal spacing and equal visual weight.

Prefer:

- regions subdivided by shared framing;
- lines or geometry that cross section boundaries;
- one dominant surface with embedded detail zones;
- shared alignment spines;
- integrated action chambers;
- occasional deliberate overlap.

### 4.3 Controlled asymmetry

Perfect symmetry and evenly distributed component spacing quickly become generic.

Use controlled asymmetry for authorship and hierarchy:

- title mass may be left-heavy while state is right-heavy;
- supporting instruments may be narrow vertical strips;
- action regions may have unequal widths;
- decorative geometry may deliberately break one boundary;
- one selected object may pull the surrounding visual field toward it.

Asymmetry must remain systematic enough that operators can learn the interface.


### 4.4 Chamfers describe construction

A clipped corner is not automatically interesting. A lone transparent chamfer often reads as missing material or as an exposed CSS/SVG trick rather than as part of the instrument.

> **Chamfers should describe construction, not merely silhouette.**

When a corner is cut, some other element should explain the cut:

- a second contour;
- an inset structural rail;
- a containment field;
- a seal;
- an adjacent plate;
- an overlapping frame;
- another piece of geometry that visually completes the construction.

Ordinary internal regions and small nodes should usually keep a solid plate behind their outline. Do not remove the plate material merely to produce a more complicated silhouette.

This applies to **major shell panels as well as graph nodes**. A top instrument, inspector, or decision chamber should not clip away its own background merely because its border is chamfered. The preferred implementation is a solid plate with one or more overlaid chamfered contours. Empty/open corner cutouts are reserved for cases where another visible layer actually occupies or completes that negative space.

The current preferred hierarchy is:

- **ordinary/internal regions** — solid hard-edged plates; minimal or no chamfer;
- **important instrument regions** — double contour or inset frame;
- **selected/active regions** — state-colored outer contour around a stable inner structural contour;
- **structurally special nodes** such as a Vigil or Expansion — may use a distinctive double-frame construction, but should not rely on empty corner cutouts alone.

The double frame discovered in the mobile Vigil prototype is a useful recurring construction:

- a **gold inner contour** reads as stable ritual structure / authored instrument framing;
- a **green outer contour** may read as current, selected, active, or contained state;
- a **violet outer/secondary contour** may read as reuse, revenance, or historical echo where that semantic mapping applies.

Do not double-frame every component. The effect is strongest when reserved for the graph viewport, the current selection, major inspector boundaries, and a small number of structural nodes. The gap between contours is also a natural place for a GPU field or short-lived state effect.

### 4.5 Corner-first framing and terminal logic

Open or asymmetric framing must look **authored**, not like a rectangle whose
other edges failed to render.

> **Design partial frames from the corner outward, not by deleting sides from a box.**

GIWRI's canonical frame construction is **angular and faceted**. Presentation
intensity may increase articulation, layering, light, and motion, but it should
not progressively replace strong geometric construction with ornamental curves.

> **GIWRI construction is rectilinear, chamfered, and faceted. Presentation intensity increases articulation, layering, and energy — not curvature.**

A visible frame fragment should normally establish three things:

1. a deliberate **corner turn** or structural joint;
2. a **line hierarchy** such as a primary rail plus a secondary/echo rail;
3. an explicit **terminal or locus** where the open edge resolves.

Preferred construction primitives include:

- 45-degree chamfers and short diagonal transfers;
- stepped orthogonal joints;
- single and double rails;
- diamonds and nested diamonds;
- chevrons and triangular branch marks;
- split rails and short secondary branches;
- datum ticks and perpendicular caps;
- asymmetric bracket forms;
- offset echo contours derived from the same angular skeleton.

A blunt line ending is valid only when the bluntness is itself clearly part of a
repeated machined grammar.

The three presentation profiles use the **same family of primitives**:

- **Machined / Subdued** — the sparsest expression: hard single/double rails,
  simple chamfers, datum ticks, one diamond locus, restrained caps, little or no
  secondary branching;
- **Ritual** — a richer faceted construction: nested rails, stepped or doubled
  chamfers, split terminals, offset diamonds, chevrons, articulated brackets,
  and compact angular knots concentrated at corners and transitions;
- **Spectral / Deranged** — the same Ritual skeleton with luminous echo rails,
  traveling dash energy, phase copies, halo treatment, field interaction, and
  activated loci. The durable geometry remains registered and mechanically
  coherent.

Ritual should therefore never become "Subdued plus curls." Deranged should never
become "Ritual plus more complicated curves." The authored skeleton remains easy
to reproduce with ordinary SVG/CSS geometry and robust under resizing,
non-uniform scaling, and dense composition.

Diamonds are especially useful as a canonical GIWRI construction primitive. A
common motif sequence may read:

```text
rail -> chamfer -> diamond locus -> branch / termination
```

Ritual may elaborate that sequence:

```text
double rail -> stepped chamfer -> nested/offset diamond -> split terminal
```

Deranged then activates rather than redesigns it:

```text
same geometry -> luminous locus -> spectral copies -> travelling energy
```

Smooth curves remain appropriate when the geometry itself is semantic: orbital
instruments, seals, lenses, radial diagrams, temporal coils, Hypillary
projection geometry, field boundaries, and other genuinely continuous or
rotational phenomena. They should not be used merely to make a frame feel more
ceremonial.

Frame **families** (Temple, Split Rail, Ward, Open Rail) and frame **motifs** are
orthogonal. The family says whether a surface is closed, inset, redundant, or
open. The motif says how its visible edges begin, turn, branch, locate, and
terminate.

High-visibility identity plates, selector rows, and other deliberately open
frames should use this motif system instead of relying on bare one- or two-sided
CSS borders.

This is an instrument-level coverage rule, not merely a preference for hero
surfaces:

> **A partial perimeter around an instrument is authored geometry. A plain CSS
> side-border is only a datum or separator, never the instrument's frame.**

Presentation Boundary, Startup Advisory, project/readout instruments, host
linkage, projection controls, field-camera controls, compact inspectors, and
similar peripheral instruments should therefore select an authored rail motif
when they are intentionally open. Internal row dividers, measurement ticks,
registration axes, table rules, and other subordinate technical datums may
remain simple strokes when their start/end logic is already obvious from the
larger instrument.

Near a product mark or identity sigil, frame ornament should become quieter
rather than more emblematic. Prefer one locus, one transfer, and one resolved
terminal over repeated chevrons or triangular constructions that could read as
a second logo.

---

## 5. GIWRI color system

Purple and green are the strongest GIWRI-specific color pair and should carry the identity of the interface.

Gold and blue/cyan are useful secondary magical/technical colors but should not dominate the product identity.

### 5.1 Primary colors

**Green / acid-lime / spectral emerald**
- live;
- active;
- selected;
- ready;
- resolved positively where a positive/negative distinction is actually meaningful;
- current focus or authorized path;
- containment field for the current object.

**Purple / violet**
- reuse;
- revenance;
- historical echo;
- alternate path;
- remembered/substituted relationship;
- ghosted comparison;
- lineage or recurrence overlays where appropriate.

Purple should not automatically mean error.

### 5.2 Secondary colors

**Gold / pale ritual brass**
- framing;
- authority;
- ceremony;
- gate/judgment state;
- provenance marks;
- stable structural notation;
- inscriptions.

**Blue / cyan**
- neutral data movement;
- ordinary immutable dataflow;
- information;
- unselected technical state;
- inspection.

### 5.3 Warning/error colors

Warnings and errors should not be represented through industrial hazard styling.

No hazard stripes.

Use:

- localized amber/gold warning marks;
- red only for severe failure/refusal/error when technically justified;
- shape or icon changes in addition to color.

### 5.4 Color is semantic only when documented

Not every decorative line needs a semantic color meaning. But where a color does represent semantic state, that mapping must remain stable.

The UI must remain legible under reduced saturation and common color-vision deficiencies. Shape, line style, iconography, and text remain necessary.

---

## 6. Light, glow, and texture

Uniform glow is another generic "AI sci-fi" failure mode.

### 6.1 Glow is scarce

Most of the interface should be crisp.

Prefer:

- off-white/gold structural lines;
- dark fields;
- sharp node outlines;
- sparse luminous state;
- concentrated bloom at important transitions.

Reserve strong bloom for:

- current selection;
- newly traversed edge;
- active gate;
- significant boundary transition;
- short-lived event pulse.

### 6.2 Texture

Useful subtle textures:

- screen-print grain;
- faint raster or scan structure;
- plotted-line roughness;
- slight edge registration offsets;
- very low amplitude star/noise fields;
- sparse spectral interference.

Avoid:

- faux leather;
- stone walls;
- excessive metal textures;
- smoky fantasy backgrounds;
- glassmorphism blur as a primary design language.

---

## 7. Typography and notation

Typography should carry more of the worldbuilding than literal props.

Use a three-level system:

1. **Display / ceremonial heading**  
   severe, sans-serif, and highly authored; reserved for a small number of major surface identities. It may be maximal in scale, weight, compression, layering, cropping, and composition while remaining sparse in vocabulary. Dominant Ritual typography should not rely on serif type as shorthand for ceremony or occult character.

2. **Condensed technical UI face**  
   the primary operational family for Ritual and Subdued: panel labels, navigation, node names, table headings, action labels, structural captions, secondary inscriptions, and most instrument titles. Weight, width, tracking, orientation, and scale should create hierarchy before switching type genre.

3. **Monospace / machine text**  
   record identities, exact values, commands, digests, timestamps, schema details, routing facts, and tiny instrument marginalia.

Typography is not merely content placed inside the instrument. In Ritual presentation it may participate in the instrument's construction.

Useful characteristics:

- extreme scale contrast between ceremonial identity and machine annotation;
- spaced capitals and deliberate small caps;
- strict label/value hierarchy;
- cropped or partially occluded display words where the underlying copy remains recoverable elsewhere;
- vertical or rotated inscriptions registered to actual structural rails;
- oversized rank/section numerals used as low-contrast architectural marks;
- microtext belts attached to conduits, frames, apertures, and instrument edges;
- split ceremonial/technical labeling: mnemonic name at display scale with exact identity nearby in machine text;
- controlled registration-offset copies or overprint layers that read as plotted/printed construction rather than glow;
- background display type treated as **mass rather than contour**: fill-only, faint or translucent, never outlined merely for effect and never given generic neon glow;
- typographic rules, brackets, and baselines that complete frame geometry;
- no arbitrary fantasy alphabet replacing readable copy.

Microtext has two distinct roles and should not blur them:

- **readable instrumentation** — exact state, values, identities, or controls that the user may need to inspect at ordinary working scale; this must remain legible and must not depend on decorative density;
- **microtext material** — low-priority repeated inscriptions, rail notation, registration fragments, or machine marginalia that contribute texture and construction grammar. This may sit below comfortable reading size, but it must never be the sole carrier of important state or interaction meaning.

> **Ceremonial typography may be maximal in scale, layering, and composition while remaining sparse in vocabulary.**

> **Dominant Ritual typography is sans-serif. Maximalism comes from scale, compression, weight, spacing, layering, orientation, and composition—not from switching to a decorative type genre.**

Subdued should remain comparatively conventional: horizontal baselines, restrained scale contrast, condensed technical labels, and monospace exact values. Ritual should use type as structural geometry. Deranged should keep durable labels and exact machine-readable identities registered while allowing secondary overprints, ghost copies, cropped display mass, shimmer, or phase echoes to become more elaborate. Any temporal treatment must still obey the motion doctrine and remain clearly attributable either to real state or to the explicitly selected presentation profile.

Runic/sigil notation should behave like engineering notation: repeatable, learnable, and sparse.

---

## 8. Symbol and ornament grammar

The interface should use a small, repeatable family of symbols rather than large amounts of unrelated ornament.

Preferred motifs:

- triangles;
- split circles;
- nested rings;
- orbital marks;
- alignment crosses;
- bracket corners;
- containment seals;
- vertical index rails;
- small state diamonds;
- open geometric wards;
- edge notches.

Avoid overusing:

- skulls;
- candles;
- bones;
- hooded figures;
- gothic furniture;
- literal reliquary props.

Those motifs may exist in broader lore art, but they should be rare in the working GUI.

A useful target is:

> **Adept ritual instrumentation, not cemetery decoration.**

---

## 9. Motion doctrine

Motion must communicate state.

> **Motion represents an event, transition, measurement, or changing relationship — never merely "the AI is thinking."**

Good uses:

- an Activation becomes reachable;
- a Waking begins or terminalizes;
- a control edge is traversed;
- immutable data becomes available;
- exact reuse traces a source relationship;
- a revenant Activation appears;
- a gate becomes pending;
- a boundary operation changes state;
- a selected causal neighborhood is revealed;
- replay scrubbing moves through real history.

Bad uses:

- constantly moving "intelligence" backgrounds with no information;
- undulating strategy manifolds presented as if they encode system state when they do not;
- random particles attached to idle nodes with no presentation or semantic explanation;
- perpetual pulsing that can be mistaken for liveness, health, progress, or execution;
- motion whose only purpose is to imply sophistication.

A narrow exception exists for **explicit presentation-profile demonstration**.
The first-run calibration specimen may animate non-semantic field, conduit,
particle, halo, and phase treatments specifically to demonstrate what Ritual or
Deranged rendering looks like. Operational Deranged may also retain clearly
presentation-scoped ambient motion when it cannot reasonably be confused with
workflow state. Such effects must stay visually subordinate to host-backed state,
must not resemble progress/activity indicators, and must respect reduced-motion
preferences.

### 9.1 GPU effects

GPU effects should be concentrated around actual graph geometry and meaningful UI boundaries.

Useful effects include:

- edge-local traveling pulses;
- spectral reuse echoes;
- containment halos around selected DOM cards;
- perimeter energy moving around active nodes;
- orbiting ticks or glyphs around a pending Vigil;
- short-lived distortion where competing input projections are being inspected;
- zoom-dependent field detail.

Effects should follow shared scene geometry rather than discovering DOM geometry on every frame.

### 9.2 Effects must share the transformed coordinate space

A GPU or Canvas overlay attached to DOM objects must move in the same coordinate space as those objects.

This matters especially for:

- horizontally scrollable causal bands;
- mobile momentum scrolling;
- pannable graph scenes;
- zoom transforms;
- virtualized lists;
- nested inspectors.

A traveling pulse drawn between two DOM nodes is wrong if the nodes scroll while the pulse remains screen-fixed. The same is true of a containment halo that stays behind when its card moves.

Preferred implementations share camera/scroll transforms directly. Where DOM geometry must be measured, every transform owner that can move the element — not only the window — must invalidate the renderer. Small bounded surfaces may re-measure on scroll; large graph surfaces should share model/world coordinates rather than repeatedly sampling layout.

> **If an effect belongs to an object, it must remain registered to that object through pan, scroll, zoom, resize, and animation.**

---

## 10. Rendering architecture

The visual target does not require a game engine for the entire application.

The preferred frontend direction is a hybrid web renderer that can support both local desktop packaging and a future hosted product.

Conceptually:

```text
GIWRI Rust core
      |
structured API / IPC
      v
web frontend
  |- DOM: text, controls, inspector, accessibility
  |- SVG/Canvas: graph geometry and hit-independent visualization
  |- WebGPU/WebGL: fields, conduits, particles, overlays
  |- desktop shell: local application packaging
  `- hosted transport: future service API
```

### 10.1 DOM responsibilities

Keep in DOM:

- node cards where text readability matters;
- forms;
- property inspectors;
- logs;
- tables;
- command palette;
- tab/order controls;
- action buttons;
- accessible hit targets;
- keyboard navigation.

### 10.2 Scene responsibilities

Use SVG/Canvas/WebGPU for:

- graph edges;
- pan/zoom world;
- invocation geometry;
- animated fields;
- edge particles;
- selection halos;
- provenance overlays;
- replay visualizations;
- large-scale graph rendering.

### 10.3 Shared geometry

The UI model owns node position and size wherever the surface itself owns layout.

Do not call `getBoundingClientRect()` on every node every animation frame.

The preferred flow is:

```text
scene model
  |- DOM transform
  `- GPU transform
```

For DOM-owned layouts such as a small mobile causal strip, the renderer may measure DOM bounds, but it must also subscribe to the strip's own scroll/transform state. A window-level scroll listener is insufficient because element scrolling does not reliably produce a window scroll event.

Use resize observation only when card dimensions materially change, and treat nested scroll/pan containers as first-class transform owners.

### 10.4 The view is not the history

The GUI may cache, index, transform, animate, or spatially reorganize state for presentation. None of those projections become authoritative GIWRI history.

Likewise, editing gestures should call structured authoring operations, not directly mutate durable records or treat UI graph coordinates as semantic graph state.

---

## 11. Desktop, tablet, and mobile are different product surfaces

Do not treat mobile as a responsive shrink of the desktop editor.

### Desktop

Primary verbs:

- construct;
- interrogate;
- compare;
- debug;
- author;
- replay;
- analyze.

Desktop may sustain very high information density and peripheral awareness, but it should not achieve that density by reverting to conventional IDE chrome or by scaling the mobile composition upward.

#### 11.1 Desktop as a conjured ritual control workstation

The desktop surface should feel as though a **magical sentient control system has been summoned into the operator's space on demand**.

The target is closer to a dense 4X strategy-game command interface floating in front of the operator than to either:

- a conventional desktop application framed by permanent sidebars and toolbars; or
- a tablet/mobile surface enlarged to fill a monitor.

A useful mental model is a future VR adaptation: the Ritual graph hangs in front of the operator as the primary computational object while secondary instruments appear around it, dock to it, or collapse back into latent marks when not needed. The 2D desktop implementation should borrow that spatial logic without pretending to be literal 3D.

> **Do not scale up the mobile screen. Summon a spatial workstation around the Ritual.**

And more specifically:

> **The graph is the conjured machine. Panels are auxiliary apparitions.**

#### 11.2 Spatial composition

The desktop composition should have three broad classes of surface.

**The central conjured field**

- the Ritual graph is the dominant object;
- it occupies most of the visual field;
- structural schema geometry, empirical weathering, and live execution effects remain attached to it;
- the field may use restrained depth, parallax, overlap, and scale separation so it feels suspended rather than painted onto a flat page;
- the graph should remain visually stronger than application chrome.

**Peripheral anchors**

A small amount of stable interface may remain continuously available:

- a thin command/status rail;
- compact Ritual/project navigation;
- a small mode/overlay anchor;
- a concise execution/attention strip.

These should act as anchors for orientation, not as heavy permanent sidebars.

On desktop, the top orientation area may be composed as an **asymmetric cluster of interlocking blocks** rather than one centered title card plus a conventional toolbar. The Ritual's authored name should be the primary identity; generic view labels such as `RITUAL SCHEMA`, GraphInstance identity, mode, revision, and interaction hints are secondary instruments around it.

Prefer:

- the Ritual name as the dominant top label;
- smaller schema/view labels as kickers or cartouches;
- GraphInstance/revision/profile/help as offset blocks that visually register with the Ritual identity without forming one long horizontal toolbar;
- irregular widths, stepped baselines, overlaps, and deliberate gaps that preserve the conjured-workstation posture;
- one measured top cluster whose lower extent reserves graph space, so no block can clip above the viewport or disappear behind the graph.

Avoid recentering every top element into a symmetrical dashboard header.

### 11.2.1 Astronomical flavor instruments

The desktop workstation may carry a small amount of **real astronomical state** as environmental flavor, provided it is visually and semantically separate from Ritual state.

A compact **lunar-cycle instrument** is a good candidate for an always-visible peripheral anchor because it can remain small while still communicating a real external cycle. It should use actual astronomical state rather than a decorative repeating animation. At minimum, the rendered phase should correspond to the real current lunar phase / illuminated fraction for the displayed time. If eclipse integration is added, eclipse markers must come from real predicted or observed astronomical events rather than being triggered decoratively.

A larger **ecliptic / planetary instrument** should be summoned or toggleable rather than permanently consuming graph space. It may render real geocentric ecliptic positions of the Moon, Sun, and planets, conjunctions/oppositions, eclipse geometry, or other astronomical relationships, but the coordinate frame, epoch/time, and ephemeris source must be inspectable.

These instruments are **flavor surfaces**, not GIWRI analytical projections. They must not imply workflow state, probability, execution health, or graph causality. Their value is that the workstation can be theatrically occult while still refusing to fabricate what the sky is doing.

Prefer:

- a tiny lunar phase seal or dial that can remain visible continuously;
- eclipse state integrated into that lunar instrument when relevant;
- a summonable ecliptic/orrery view for planetary positions and alignments;
- explicit current time / reference frame / ephemeris provenance on inspection;
- graceful fallback to “astronomical data unavailable” rather than invented celestial state.

Avoid:

- fake moon phases advanced by UI animation;
- decorative eclipses;
- planetary positions without a defined reference frame;
- treating astronomical ornament as if it were derived from Ritual execution.

> **If the workstation shows the heavens, the heavens must be real.**

The current desktop design specimen implements this with a fixed browser build of **Astronomy Engine 2.1.19**. It computes the Moon phase/illumination, global lunar/solar eclipse events, and geocentric apparent Sun/Moon/planet vectors locally in the browser, then converts those vectors to true ecliptic-of-date coordinates. The external library dependency is prototype infrastructure, not a frozen production choice. If it does not load, the instrument reports the ephemeris as unavailable rather than substituting decorative state.

A future execution-replay or simulation surface creates an especially strong interaction between the Ritual timeline and these astronomical flavor instruments. This is a **GUI time-binding proposal**, not currently frozen GIWRI execution semantics.

The astronomical instruments should bind to the surface's explicit **display clock**:

- **Live** — display clock follows real current UTC;
- **Replay** — display clock follows the recorded historical execution timestamp being viewed;
- **Simulation** — display clock follows the simulation's virtual timestamp.

If playback is accelerated, the Moon, planets, retrograde states, conjunction geometry, eclipse markers, and other astronomical ornament should advance at the same accelerated display-clock rate. A 100× replay therefore makes the sky advance 100× as fast without inventing any celestial state: every rendered position is still computed from the ephemeris at the displayed timestamp.

This can make long replays or simulations visually memorable — lunar phases visibly advancing, planetary cards drifting and reversing, eclipse geometry assembling and separating — while remaining semantically orthogonal to Ritual causality. An eclipse occurring during a replay is a timestamp coincidence, not an explanation for graph behavior.

The time source must always be inspectable. Pausing or scrubbing execution should pause or scrub the astronomical instruments to the same displayed instant. Jumping between historical runs should immediately recompute the sky for the selected run time rather than animating through unrelated wall-clock time.

> **The sky follows the clock, not the workflow.**

**Summoned instruments**

Most detailed work surfaces should appear only when needed:

- selected-object inspector;
- Mori's Index / Why view;
- Values and History views;
- legend;
- empirical analysis;
- schema-overlay controls;
- Vigil queue or decision surface;
- compare/replay instruments.

They may float over the graph, dock to an edge, attach near a selected object, or expand from a small latent marker. Their placement should preserve a sense that they belong to the graph rather than to a generic app shell.

#### 11.3 Density without dashboard chrome

Desktop should exploit screen area aggressively. It may show several instruments simultaneously when the operator is debugging, comparing, or authoring.

However, density should come from **spatially composed instrumentation**, not from filling every edge with equally weighted permanent panels.

Prefer:

- overlapping or offset plates with clear depth hierarchy;
- narrow peripheral rails;
- contextual instruments near the object they explain;
- detached analysis lenses;
- partial transparency only where it helps preserve graph context;
- shared construction lines or containment geometry that visually bind an instrument to the graph.

Avoid:

- four permanently occupied application quadrants;
- full-height left/right sidebars as the default;
- large header/footer bars that make the graph feel like content inside a website;
- evenly spaced card grids;
- glassmorphism as a substitute for actual spatial hierarchy.

#### 11.4 Contextual instrumentation

Selection may summon instrumentation near the selected graph object.

Examples include:

- local incoming/outgoing edge statistics;
- a compact Why lens;
- status and retry/revenance detail;
- bound values and provenance;
- contextual authoring actions;
- local empirical measurements;
- the exact structural overlay responsible for a region boundary.

A contextual instrument does not have to replace the full inspector. It may act as a fast local lens while a larger detached inspector remains available for sustained work.

The operator should be able to move between:

```text
look at graph
    -> select object
    -> summon local explanation
    -> expand into deeper instrument
    -> dismiss back to graph
```

without repeatedly crossing the entire screen.

#### 11.5 Apparition and dismissal motion

Desktop may use a richer motion vocabulary for **interface invocation itself** in addition to execution-state animation.

Good apparition behavior includes:

- a contour tracing itself into existence;
- a plate resolving from a faint geometric scaffold;
- rails extending from an anchor;
- a local lens unfolding near the selected node;
- related glyphs moving into registration as an instrument becomes active;
- an instrument collapsing back into a compact seal or edge mark when dismissed.

This motion represents a real UI state transition — invoked, focused, docked, dismissed — and is therefore distinct from meaningless ambient animation.

Avoid ordinary generic app transitions where possible:

- full-height drawers sliding in from screen edges;
- modal cards simply fading over a dimmed page;
- every panel using the same scale/fade animation.

#### 11.6 Depth is compositional, not fake 3D

The desktop GUI may suggest depth through:

- overlap;
- parallax;
- scale;
- shadow;
- glow falloff;
- occlusion;
- separated construction planes.

Do not require perspective-transformed text, difficult 3D hit testing, or decorative camera motion merely to prove that the interface is spatial.

The operator should still be able to read, point, select, and navigate precisely.

A future VR implementation may make this spatial model literal. The desktop design should therefore prefer concepts that translate cleanly into three dimensions — anchored graph objects, floating instruments, contextual lenses, and depth-separated analysis planes — without making VR a current product requirement.

### Tablet

Primary verbs:

- construct;
- supervise;
- inspect;
- compare;
- review.

Tablet may expose a serious graph editor but with fewer simultaneous inspectors.

### Phone

Primary verbs:

- supervise;
- inspect;
- intervene.

A phone should be optimized for:

- run status;
- selected-object inspection;
- `why` / Mori's Index;
- pending Vigils;
- named human decision/branch selections;
- small parameter changes;
- failure evidence;
- concise lineage/history;
- notifications and attention.

A phone should not pretend to be the full desktop graph workstation.

---

## 12. Vigil Gate mobile pattern

The Vigil is a particularly strong phone surface because it is naturally an operator-decision task.

The screen should feel like a **handheld judgment instrument**, not a mobile dashboard.

The architecture is intentionally generic. A Vigil is not inherently an approval gate, publication gate, safety gate, or binary yes/no gate. It durably suspends graph progress for structured human judgment and then selects or supplies one of the Ritual's **declared outcomes/continuations**.

A publication approval is one valid specimen, not the product definition.

### 12.1 Structure

A good Vigil phone surface has:

1. Vigil identity, authored name, and pending state;
2. one dominant integrated decision chamber;
3. concise request/intent summary;
4. bound input/evidence values and their provenance;
5. optional operation-message annotation;
6. causal context band;
7. declared outcome/continuation choices;
8. structured response fields when the future gate contract declares them;
9. evidence/history available by progressive disclosure.

Do not show desktop palette + graph + inspector + console at the same time.

### 12.2 Integrated plate, not stacked cards

The Vigil screen should avoid the "cards all the way down" pattern.

Prefer one main framed surface subdivided into chambers by:

- rails;
- partial borders;
- notches;
- labels;
- shared geometry;
- small apertures.

The causal context can be a horizontal strip or scrollable band embedded inside that surface. GPU conduits, traveling marks, and selection fields must remain registered to the actual scrolling node geometry.

### 12.3 Request and evidence presentation

A Vigil may be reached because an ordinary Summon produced a result that requires human judgment. The GUI should therefore be able to present **the values that actually reached the gate**, rather than reducing every request to a hard-coded "reason" field.

Useful presentation affordances include:

- bound upstream slot name;
- producer / Activation identity;
- immutable value identity;
- human-readable preview where a safe renderer exists;
- provenance / `why` expansion;
- operation message, clearly labeled as annotation rather than policy;
- typed-result-envelope fields once that architecture is implemented;
- explicit presentation schema chosen by the workflow author or a typed harness.

The accepted operation-message semantics are especially useful here: an agent or other Summon may compute explanatory text as ordinary immutable data, which can later annotate an authority-bearing observation. The UI may surface that text prominently while keeping it visually distinct from machine-readable decision state.

**Current-schema caution:** GIWRI's implemented command-Summon slot kinds are presently `file`, `tree`, and `collection`; there is not yet a first-class arbitrary JSON-object slot in the authored surface. A prototype may render JSON contained in a file value when an explicit presentation contract says it is JSON, but must not imply that a generic `json/object` slot already exists. The typed result-envelope contract is also reserved for future policy predicates rather than implemented V1 syntax.

A future structured-value or typed-harness design could make an agent-produced decision request look conceptually like:

```json
{
  "summary": "Candidate B is stronger on correctness but slower.",
  "recommended_outcome": "promote",
  "alternatives": ["revise", "retain"],
  "evidence": {
    "quality_score": 0.91,
    "runtime_delta": 0.18
  }
}
```

That object is a **proposal for presentation/dataflow shape**, not frozen GIWRI syntax.

### 12.4 Named decision outcomes

The action surface is generated from the Vigil's declared outcomes. Do not hard-code Approve / Reject as the generic gate UI.

Examples of valid named outcomes:

- Promote candidate
- Return for revision
- Retain as evidence
- Increase budget
- Continue without optional stage
- Route to specialist review
- Select A / Select B / Select C
- Accept / decline, where the workflow genuinely is binary

Each action should show both:

- a human-facing label;
- the exact declared continuation/outcome identity available in technical detail.

If the gate accepts structured human input in addition to outcome selection, those fields belong to the declared gate contract and are submitted atomically with the selected outcome.

A secondary **Defer / inspect** control may leave the gate unresolved and open evidence/history, but it is not itself a semantic outcome unless the Ritual explicitly declares one.

The visual ceremony may be strong, but the consequence must remain unambiguous.

### 12.5 GPU treatment

The pending Vigil may justify the strongest mobile GPU treatment on the screen:

- a green containment field around the actionable surface;
- violet causal echoes behind the current path;
- a gold authority ring or rotating judgment marks;
- short pulses along the causal context band;
- one selected gate halo.

The animation must stop, change, or resolve when the state changes, and all object-bound effects must share the same scroll/pan/zoom transform as the objects they decorate.

---

## 13. Graph editor conventions

The ritual graph editor should emphasize the graph canvas rather than outer chrome.

### 13.1 Node purpose remains generic

GIWRI should not present privileged engine node types such as "agent", "evaluator", or "planner" unless those are ordinary author-provided labels.

Canonical structural types include the generic concepts GIWRI actually owns:

- Summon;
- Expansion;
- Gather;
- Capture;
- Publish;
- future Vigil;
- declared control/data relations;
- Runtime and resource configuration;
- reuse policy.

### 13.2 Data and control

Dataflow and control must remain visually distinguishable.

A current working mapping is:

- cyan/blue solid conduit — immutable dataflow;
- orange/gold or other clearly distinct dashed path — control traversal;
- purple trace — reuse/revenance/history relationship;
- green containment or highlight — current/active selection.

The exact palette may evolve, but line style must not rely on color alone.

### 13.3 Edge attachment and routing

Graph edges should attach to **computed ports on the node boundary**, not to one fixed center point per side.

The renderer should treat the four cardinal node edges — top, right, bottom, and left — as available attachment surfaces and choose among them from current geometry. Port placement is a view/layout concern, not authored Ritual semantics.

A useful routing posture is:

- choose source and destination sides from the relative geometry of the two nodes rather than assuming left-to-right flow;
- permit mixed side pairs such as right-to-top, bottom-to-left, top-to-bottom, or left-to-right when those produce a clearer route;
- distribute multiple incident edges along each occupied side instead of stacking them at the midpoint;
- order distributed ports by the position of their opposite endpoint where possible, reducing local crossings;
- keep a short outward tangent from each node before the route bends, so the conduit reads as attached to the node rather than cutting through it;
- recompute attachment sides and port positions when nodes move.

The routing heuristic should optimize legibility rather than imply semantic direction that the Ritual does not contain. A graph laid out vertically should be just as natural as one laid out horizontally.

For high-degree nodes, side load is part of the routing problem: an otherwise slightly longer route may be preferable if it avoids collapsing many conduits onto the same small boundary segment.

Geometric flexibility should yield to **structurally meaningful port families** when the graph already supplies such a family. Related relations may move together as one boundary bundle even though the bundle's chosen side remains a layout decision.

Current examples include:

- all declared Vigil outcome/continuation edges should normally leave the Vigil from one shared side, with the individual outcomes distributed along that side;
- all Expansion population/member fan-out relations should normally leave the Expansion from one shared side;
- all Gather population-member observations should normally enter the Gather through one shared side;
- unrelated inputs, outputs, recurrence, or ordinary dependencies remain free to choose other sides.

The renderer should choose the side for the **family as a unit** from current geometry, then distribute members along that side in an order that minimizes crossings. Side congestion should also encourage unrelated input and output families to separate naturally where possible.

After ports are assigned, edge routing should treat other node bodies as **hard visual obstacles with a clearance margin**. A conduit may bend around unrelated nodes, but it should not pass through them merely because a direct Bézier is shorter.

Routing should separate **pathfinding** from **edge-shape rendering**. The router first finds a collision-free guide path; a presentation style then renders that same path family. This prevents obstacle avoidance from creating a second visual language that appears only when an edge happens to collide.

A practical routing order is:

1. determine any structural port-family constraints;
2. assign source and destination sides and positions;
3. compute a collision-free guide path through graph space, using the simple direct route where it is valid and a detour where it is not;
4. simplify the guide path;
5. render it using the active edge-shape style.

The desktop viewer may expose routing style as a **view preference**, not graph semantics. Useful styles include:

- **Freeform** — continuous curves; obstacle detours become smooth curves through the collision-free guide points rather than suddenly changing to orthogonal corners;
- **Rounded orthogonal** — horizontal/vertical runs with radius-softened corners;
- **Beveled orthogonal** — horizontal/vertical runs with short diagonal chamfers, similar to circuit-board trace routing;
- **Hard orthogonal** — horizontal/vertical runs with literal right-angle corners.

Presentation profiles may choose different routing defaults while still allowing an operator override. The current desktop defaults are:

- **Subdued → Hard orthogonal**;
- **Ritual → Beveled orthogonal**;
- **Deranged → Beveled orthogonal**.

An operator-selected routing override is a local presentation preference. It does not mutate authored Ritual state, and selecting Beveled routing in Subdued or Deranged does not change the active presentation profile.

All edges in one graph view should use the selected style consistently. Changing style must not change connectivity, port-family membership, or authoritative Ritual state. Obstacle avoidance must operate in every style, and the selected path should still clear the same node envelopes.

> **The router chooses where the conduit may pass. The edge style chooses how that route is drawn.**

The source and destination nodes are not obstacles to their own edge before the edge leaves its assigned port, but their bodies become obstacles to any later detour. Other nodes are always obstacles. Clearance belongs to presentation and may depend on zoom/density, but it should remain large enough that labels, empirical shells, and selection framing are not visually pierced by unrelated edges.

Obstacle avoidance should recompute when nodes move. It should preserve the already-selected structural port family instead of solving a collision by silently scattering related Vigil, Expansion, or Gather ports across unrelated sides.

This first obstacle-avoidance layer does **not** imply globally optimal edge routing. Edge-edge crossing minimization, shared trunks, explicit bridge/jump notation, and large-graph routing may be later routing stages.

This is not a new execution semantic. The family and graph connectivity must be derived from actual GIWRI structure — for example a Vigil's declared outcomes or an Expansion/Gather population relation — rather than guessed from authored labels.

> **A semantic family may share a port side without making that side semantic. The family is structural; its compass direction is presentation.**

> **Ports belong to the layout. Edges belong to the graph. Do not confuse the current attachment geometry with authored structure.**

### 13.4 Retry versus revenance

The GUI should make it difficult to mistake retry for recurrence.

Retry:
- multiple physical attempts beneath one semantic Activation.

Revenance:
- another semantic Activation reached through declared recurrence.

A future replay/realized graph view should show those as structurally different visual relations.


### 13.5 Derived ritual-schema overlays

The graph surface may reveal **derived schema overlays** computed from graph structure. These overlays are analysis projections, not decorative backgrounds and not new authoritative state.

Useful structural overlays include:

- **Vigil jurisdiction / gate reachability** — which graph regions can be reached only after one or more specific Vigils, and which effectful/permanent operations are reachable without required human judgment;
- **authority regions** — which subgraphs can eventually exercise particular external-effect or boundary authority;
- **parallel execution strata** — a topological/rank-like projection showing nodes that can become independently runnable under the declared graph;
- **critical-path or bottleneck structure** — structurally constraining paths and reconvergence points;
- **Expansion/Gather basins** — mapped multiplicity regions and their reconvergence structure;
- **failure influence / containment regions** — where failure, conflict, or missing values can propagate under declared connectivity;
- **reuse influence regions** — subgraphs whose execution is commonly bypassed or causally affected by exact substitution.

Different analyzers may induce incompatible partitions. The GUI must not pretend there is one canonical sacred partition of a Ritual.

Instead, the editor/viewer may expose multiple named overlays that can be toggled, compared, or blended. Their projection method/version and evidence basis must remain inspectable where interpretation matters.

> **The background geometry may be theatrical; the region boundary must come from an explainable analysis.**

A useful rendering hierarchy is:

- broad background geometry for static structural projections;
- node/edge construction for longitudinal empirical projections;
- light and motion for current execution state.

This lets the interface feel like a ritual schema without making decorative geometry indistinguishable from actual graph analysis.

### 13.6 Longitudinal statistics as data-derived ornament

EAGE longitudinal statistics may influence both explicit analytical overlays and the low-level visual construction of the graph.

Examples of derived metrics include:

- Summon completion / terminal-disposition rates;
- branch-selection and edge-traversal probabilities;
- node/edge coverage;
- realized path distributions;
- retry recovery;
- revenance frequency/depth;
- exact-reuse frequency;
- duration distributions;
- resource-use distributions;
- fault-campaign outcomes;
- cohort differences;
- change across Ritual revisions.

The GUI may render these in two layers.

**Explicit analytical overlays** show the actual numbers, uncertainty, cohort definition, sample support, and analysis method.

**Ambient empirical encoding** may alter otherwise decorative graph detail so that the "greebling" is derived from real evidence rather than invented texture.

Possible ambient encodings include:

- fractured/disjoint contours for elevated failure rates;
- phase-jittered or doubled contours for high outcome variance;
- sparse/incomplete inscription for weak sample support;
- denser settled linework for well-supported estimates;
- edge ornament cadence derived from routing probability;
- concentric load rings or field density derived from resource demand;
- violet echo structures derived from exact-reuse or revenance frequency;
- nested attempt marks derived from retry behavior;
- faint displaced "ghost architecture" derived from earlier longitudinal regimes.

Two node-local empirical instruments are particularly promising because their mappings can be both strange and exact:

**Completion closure seal**

A longitudinal completion estimate `c ∈ [0,1]` may be shown as a small closure seal whose bright perimeter covers `c` of a full revolution. The missing angular gap is therefore exactly `1-c`. The visual should read as a historically observed closure rate, not live task progress; it belongs only to an empirical projection and its hover/inspection text must name the metric explicitly.

This is intentionally simpler than the more expressive failure/variance weathering. The closure seal answers one narrow question at a glance: **how often does this thing complete in the selected cohort?**

**Logarithmic temporal coil**

Latency spans orders of magnitude, so a linear bar is a poor ambient encoding. A timing statistic such as median / p50 duration may instead be rendered as a compact logarithmic spiral or "temporal coil."

For the current prototype, the reproducible mapping uses **seconds** as the logarithmic unit and gives the sub-second decade its own first revolution:

```text
turns = max(0, 1 + log10(duration_seconds))
```

Each full revolution still means a ×10 increase in duration, but the visual scale is less over-wound for ordinary workflow timings:

- 100 ms -> 0 turns;
- 1 s -> 1 turn;
- 10 s -> 2 turns;
- 100 s -> 3 turns;
- 1000 s -> 4 turns.

Equivalently, each revolution spans one base-10 exponent interval in seconds. The exact reference unit and transform must be visible in the legend or hover surface. A production implementation may choose another explicit reference, but it must not silently rescale each node independently.

The coil can use impossible/interlocking construction language, but the measured quantity must remain reconstructible from the geometry. A promising form is a **double-strand temporal helix**: a cyan primary logarithmic strand, a phase-shifted violet strand, and alternating gold decade bridges that create an intentionally impossible over/under construction without changing the numerical mapping.

Motion may carry a second empirical channel. The useful split is:

- **static winding / number of turns** -> p50 duration;
- **phase motion / precession frequency** -> temporal dispersion.

The current prototype does not yet have a canonical dispersion statistic such as `p90 / p50`. It already carries an explicitly illustrative normalized `variance ∈ [0,1]` field, so the design specimen may use that field only to test the motion language:

```text
phase_hz = 0.15 + 0.85 * clamp(variance, 0, 1)
```

A stable node therefore phase-walks slowly while a high-variance node exhibits faster counter-running phase motion. This mapping is **prototype-only**; production must bind animation frequency to a named, reconstructible dispersion statistic before treating the motion as analytical evidence. A scale-free tail measure such as a documented `p90 / p50` transform is a likely candidate once the measurement projection actually supplies it.

Hover should expose at least the exact p50 statistic, duration, logarithmic transform/reference, motion statistic and transform, cohort/support, and available uncertainty or dispersion. Reduced-motion presentation must preserve the same information textually or statically rather than discarding the metric.

> **Static geometry says how long. Motion says how unstable the time is.**

**Future live-Waking overlay**

When GIWRI exposes live runtime execution in the desktop viewer, the same helix could become a direct comparison between historical expectation and the currently executing physical attempt.

A promising presentation is:

- a **greyed historical ghost helix** fixed at the selected cohort's p50 Waking execution duration;
- a brighter **current-Waking helix** that accumulates outward from zero using the same logarithmic-seconds transform as elapsed execution time increases;
- the live helix reaching the ghost helix exactly when the current Waking reaches historical p50;
- continued winding beyond the ghost making a long-running outlier immediately visible without replacing the exact elapsed-time readout.

The comparison is only valid when both geometries represent the **same timing quantity**. A current Waking's elapsed execution time should be compared with a historical Waking execution-duration distribution, not with queue time, graph-instance wall time, or a differently filtered cohort.

The ghost must identify its cohort/projection and remain clearly historical rather than appearing to be a timeout or execution limit. The accumulating helix is current observed elapsed time, not a prediction of eventual completion.

A later version could add faint percentile landmarks such as p90 or p99, but those should remain secondary to the p50 ghost and exact numerical inspection.

This is intentionally deferred from the current static design specimen until live Waking lifecycle data is available.

> **The ghost is expectation. The growing helix is observation. Neither is a deadline.**

> **A strange empirical glyph is acceptable when its strangeness has a formula.**

These mappings are visual hypotheses, not frozen semantics. They must be documented and interrogable rather than relying on occult-looking ambiguity.

#### Support and uncertainty

Point estimates alone are insufficient for ambient encoding.

A visual treatment derived from a longitudinal metric should conceptually have access to at least:

- estimate;
- sample/support size;
- uncertainty or dispersion where meaningful;
- cohort/projection definition;
- analysis revision/method.

A node with one failure in two observations must not automatically look more catastrophically unstable than a node with a well-estimated 8% failure rate over twenty thousand observations.

The visual system may encode **epistemic solidity** separately from the metric itself, for example:

- weak support -> incomplete/dotted construction;
- strong support -> firmly etched construction;
- high uncertainty -> displaced/doubled geometry;
- low uncertainty -> tight registration.

#### Ambient encoding profiles

Do not drive every decorative channel from every metric simultaneously.

A surface may expose named profiles such as:

- **Reliability** — completion, failure class, retry recovery, outcome variance;
- **Performance** — duration, critical-path contribution, resource use;
- **Traversal** — branch probability, coverage, path concentration, recurrence;
- **Reuse** — substitution frequency, historical-source patterns, avoided work.

The default profile should remain restrained enough that the graph is readable without consulting a legend.

> **Structure determines the sacred geometry. History weatherizes the instrument. Current computation animates it.**


### 13.6 Legend and inspectable visual grammar

As the graph accumulates structural overlays, state colors, status symbols, and data-derived ornament, the GUI needs an explicit **legend surface**.

The legend should be available from every serious graph view and should be especially easy to reach on mobile. It may be collapsed/toggleable by default so it does not permanently consume graph area.

The legend should explain at least:

- edge color and line-style meanings;
- node/state outline colors;
- status symbols;
- selection/focus treatment;
- schema-region geometry visible in the current view;
- active ambient empirical encoding profile;
- any metric-derived ornament currently enabled.

Legend entries should use canonical technical meaning first, with optional lore labels as a secondary rendering. A color or glyph must not require lore knowledge to interpret.

Where a visual treatment is derived from longitudinal evidence, the legend should provide a path to the exact metric/projection definition. The selected object inspector should expose the underlying estimate, support/cohort, uncertainty/dispersion where applicable, and analysis revision rather than forcing the operator to infer numbers from ornament.

The legend may be **mode-aware**. For example:

- Realized view emphasizes data/control/revenance paths and current state symbols;
- Schema view additionally explains rank strata, jurisdiction regions, basins, and other derived structural overlays;
- Empirical view additionally explains failure/variance/support/reuse ornament and routing-frequency marks.

Color remains redundant with shape, line style, symbol, or text. The legend is an explanation and discovery surface, not a substitute for accessibility.

> **Dense visual grammar is acceptable when the operator can ask what every mark means.**

---

## 14. Anti-slop rejection checklist

Before accepting a GUI component or screen, ask:

- Is this mostly a rounded rectangle because that was the design-system default?
- Does this screen read as a stack of interchangeable cards?
- Is glow applied uniformly instead of semantically?
- Could the same UI be recolored and passed off as a crypto or AI dashboard?
- Are decorative glyphs random, or do they belong to a repeatable grammar?
- Are frame/rail curves carrying real radial or field meaning, or merely replacing stronger faceted construction?
- Are there generic pill tabs where a stronger integrated control could exist?
- Is the composition perfectly balanced simply because grid/flex made it easy?
- Is literal fantasy decoration doing work the graphic system should do?
- Does motion represent real state?
- Can every important visual state be explained from GIWRI data?
- Are technical labels still available?
- Would the interface remain legible with GPU effects disabled?
- Does the mobile surface have a real mobile interaction model, or is it a compressed desktop screen?

If several answers are wrong, the screen should be redesigned before adding more polish.

---

## 15. Explicitly rejected visual shortcuts

The following are not part of the current GIWRI direction:

- hazard stripes as recurring ornament;
- skull-and-candle clutter;
- generic cyberpunk neon;
- glassmorphism as the dominant panel style;
- rounded friendly cards as the default container;
- random "AI thinking" animations;
- fake confidence/intelligence meters without a real defined metric;
- decorative 3D charts with no decision value;
- large amounts of photoreal gothic furniture;
- hard-coded lore concepts that redefine technical semantics;
- ornamental curls, loops, and spline-heavy frame terminals used merely as a shorthand for Ritual/Deranged intensity.

---

## 16. Current implementation experiments

The current prototypes are experiments, not frozen product architecture.

Representative standalone interactive references are kept under [`design/prototypes/`](../design/prototypes/):

- [mobile Vigil](../design/prototypes/mobile-vigil/index.html);
- [mobile Ritual viewer](../design/prototypes/mobile-ritual-viewer/index.html);
- [desktop Ritual viewer](../design/prototypes/desktop-ritual-viewer/index.html).

The preserved prototype files are design evidence and interaction references, not normative semantics or production frontend architecture.

Useful findings so far:

- plain DOM/CSS can establish layout but tends to drift toward conventional dashboard geometry;
- SVG/scene rendering significantly improves the graph-editor feel;
- keeping text/controls in DOM while placing GPU underlay/overlay effects around them is promising;
- mobile requires a dedicated product surface;
- the strongest current visual direction is anti-real magitek with purple/green GIWRI identity and restrained gold/blue secondary magic;
- removing rounded-card defaults and industrial hazard motifs improves specificity;
- the strongest frame/rail identity is angular: chamfers, diamonds, stepped joints, split rails, and faceted terminals scale more coherently than decorative curves and match the graph language better.
- Escher-like interlocking geometry and sacred-geometry scaffolds are promising when they are tied to real graph structure rather than used as arbitrary decoration;
- derived schema regions and longitudinal statistics can provide data-driven "greebling" whose visual complexity remains explainable from analysis;

The next prototypes should test whether this visual grammar remains coherent under:

- very large graphs;
- grounded technical mode;
- lore mode;
- low-power mobile rendering;
- reduced-motion accessibility;
- keyboard-only desktop operation;
- color-vision constraints;
- GPU-disabled fallback;
- dense `why`/provenance inspection;
- real structured authoring operations rather than mock state.

---

## 17. Design law

A concise statement for future UI work:

> **The interface may be theatrical. The state may not be fictional.**

And a corresponding visual target:

> **More deranged, but reproducible.**

And for construction grammar:

> **Faceted machinery; curves only when the geometry itself earns them.**

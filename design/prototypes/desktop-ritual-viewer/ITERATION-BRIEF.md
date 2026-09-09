# Desktop Ritual Viewer — conjured-workstation iteration brief

**Status:** next prototype direction after `desktop-ritual-viewer/index.html` v3  
**Purpose:** preserve the current GIWRI visual grammar while correcting the desktop composition away from tablet-like full-frame UI  
**Non-goal:** production frontend architecture, stable protocol design, or new GIWRI execution semantics

## Problem to correct

The current desktop prototype successfully imports much of the newer mobile Ritual-viewer grammar:

- hard plates and closed double contours;
- cyan immutable dataflow;
- gold control traversal;
- violet reuse/revenance;
- Realized / Schema / Empirical modes;
- derived rank / basin / Vigil-jurisdiction geometry;
- data-derived empirical ornament;
- mode-aware legend;
- Why / Values / History inspection.

But its overall composition is still too close to a large tablet surface. It gives too much visual authority to a persistent application shell and not enough to the Ritual graph itself.

The next prototype should instead feel as though a magical sentient control system has been **conjured into the operator's space**.

Think: a dense 4X command interface that could plausibly become a VR workstation someday, not a desktop dashboard decorated with ritual graphics.

## Central design law

> **Do not scale up the mobile screen. Summon a spatial workstation around the Ritual.**

> **The graph is the conjured machine. Panels are auxiliary apparitions.**

The visual language from mobile remains valid. The composition model changes.

## Required composition

### 1. Central conjured Ritual field

The graph should dominate the default view.

It should:

- occupy roughly 65–80% of the useful visual field when no deep inspector is open;
- feel suspended in a dark spatial field rather than enclosed by one large application panel;
- retain sacred-geometry scaffolds, rank strata, schema regions, empirical weathering, and execution effects;
- support pan/zoom without the surrounding UI visually reading as the graph's container;
- remain readable if every optional floating instrument is dismissed.

The graph field itself may have a faint containment perimeter, but it should not resemble a large bordered card.

### 2. Peripheral anchors, not permanent sidebars

Keep only a small stable skeleton around the graph:

- **upper-left:** project / Ritual identity anchor;
- **upper-center or upper-right:** current mode and execution-state anchor;
- **edge or corner seal:** legend summon control;
- **lower edge:** compact attention / current-execution strip if needed.

These anchors should be narrow and asymmetrical. They orient the operator without turning the application into a fixed four-sided shell.

### 3. Summoned inspector

Selecting a node should summon a floating inspection instrument.

Default behavior:

- appears near, but does not cover, the selected node;
- connected visually to that node by a thin containment/registration relation;
- initially shows a compact summary;
- can expand into a larger **Why / Values / History** instrument;
- can be pinned/docked if the operator wants sustained inspection;
- can collapse back to a small seal/marker.

The compact local version should be useful enough that ordinary inspection does not require eye travel to the far right side of the screen.

### 4. Summoned legend

The legend remains mandatory but should no longer consume permanent workspace.

It should:

- appear as a floating ritual key;
- be mode-aware;
- explain line styles, node-state symbols, schema geometry, and empirical ornament;
- optionally point directly to examples in the graph while an entry is hovered/focused;
- dismiss cleanly back to a small key/seal control.

### 5. Analysis lenses

Prototype at least two detached "lens" surfaces:

- **Schema lens** — rank strata / jurisdiction / basin explanation;
- **Empirical lens** — completion, support, variance, routing probability, reuse/revenance measurements.

A lens is not another dashboard panel. It should feel like a temporary analytical instrument brought close to the graph.

The lens may:

- float near a selected region;
- project a local overlay back onto the graph;
- be expanded into a larger analysis surface;
- preserve the underlying graph context through overlap/translucency.

### 6. Vigil presence

A pending Vigil should have a strong spatial presence without converting the whole workstation into a Vigil screen.

Possible behavior:

- the Vigil node develops its gold structural frame and active containment field;
- a compact decision seal appears near it;
- invoking the seal summons the fuller Vigil decision instrument;
- the rest of the graph remains visible enough to preserve causal context.

The mobile Vigil remains the dedicated handheld interaction specimen; desktop should reinterpret it as a summoned workstation instrument.

## Visual hierarchy

### Background plane — latent structure

Use for:

- faint sacred-geometry scaffold;
- broad schema regions;
- rank strata;
- graph-wide jurisdiction or basin geometry.

This plane should feel furthest away.

### Graph plane — primary machine

Use for:

- nodes;
- data/control/revenance conduits;
- structural frames;
- empirical weathering;
- node-local annotations.

This is the dominant plane.

### Instrument plane — summoned operator surfaces

Use for:

- inspector;
- legend;
- analysis lenses;
- Vigil interaction;
- compare/replay controls.

These may overlap the graph but should feel spatially distinct.

### Effect plane — current state and transitions

Use for:

- edge pulses;
- active containment;
- selected-object glow;
- current traversal;
- apparition/dismissal traces;
- short-lived state transitions.

## Motion brief

The next prototype should add **apparition motion** alongside execution-state motion.

Use motion for:

- contour tracing when an instrument is summoned;
- rails extending from an anchor;
- a compact seal unfolding into a larger instrument;
- an instrument collapsing back into a latent mark;
- local registration lines forming between a selected node and its inspector;
- analysis geometry illuminating when a lens becomes active.

Do not use:

- generic slide-in drawers;
- identical fade/scale transitions for every surface;
- ambient "AI thinking" particles;
- perpetual motion on idle instruments.

## Depth brief

Suggest depth with:

- overlap;
- shadow separation;
- glow falloff;
- subtle parallax between background geometry, graph, and instruments;
- selective translucency;
- scale hierarchy.

Do **not** use perspective-transformed body text or theatrical camera motion that harms precision.

The interface should be plausible in 2D desktop and conceptually portable to VR.

## Features from mobile v6 that must survive

The next desktop prototype must not regress on:

- closed chamfer / double-contour construction;
- hard solid node plates;
- green current/selected containment;
- gold structural/Vigil framing;
- violet reuse/revenance/history treatment;
- cyan dataflow;
- gold dashed control;
- distinct recurrence/revenance relation;
- Realized / Schema / Empirical modes;
- derived parallel/topological rank geometry;
- Expansion/Gather basin;
- Vigil jurisdiction;
- longitudinal empirical ornament;
- support/uncertainty distinction;
- routing-frequency edge marks;
- toggleable legend;
- blocked vs resolved status-symbol distinction;
- Why / Values / History inspection;
- object-bound effects remaining registered through pan/zoom.

## Desktop-only opportunities to demonstrate

The iteration should show at least some things the phone cannot comfortably do:

- two simultaneous floating instruments;
- local contextual inspection beside a selected node;
- one pinned/docked analysis lens while the graph remains interactive;
- broader graph-scale schema geometry;
- multiple regions visible at once;
- comparison between two node histories or two analysis projections if it can be shown without fake data.

## Explicitly avoid

- a full-width app header plus full-height sidebars plus fixed footer;
- tablet-style single-column or two-column large plates;
- conventional property-pane UI as the main inspection model;
- glassmorphic floating cards;
- meaningless translucent rectangles;
- UI chrome that visually outweighs the graph;
- fake metrics or fake semantic node kinds;
- decorative perspective that makes text or hit targets harder to use.

## Suggested first composition

A concrete first pass:

```text
        [Ritual identity seal]             [mode / execution anchor]

                 ╭────────────────────────╮
                 │                        │
 [navigator]     │   CENTRAL RITUAL       │      [floating legend]
   latent        │      FIELD             │
                 │                        │
                 │        ◇ selected      │
                 │          ╲             │
                 │           [local inspector]
                 │                        │
                 ╰────────────────────────╯

        [schema lens]                 [empirical lens / pinned]

                 [compact execution / attention rail]
```

The graph boundary in this sketch is conceptual, not a request for one large visible rectangle.

## Interaction sequence to prototype

The next artifact should visibly support this sequence:

1. default graph-only workstation with minimal anchors;
2. select a Summon;
3. local inspector materializes near it;
4. expand the inspector into Why / Values / History;
5. summon the legend;
6. toggle Schema and reveal rank / jurisdiction geometry;
7. summon a Schema lens explaining one region;
8. switch to Empirical and reveal data-derived ornament;
9. summon an Empirical lens showing the underlying metric/support;
10. dismiss instruments back to the uncluttered central Ritual field.

## Acceptance test

The prototype succeeds if a viewer's first impression is:

> "This is a command system conjured around a live computational graph."

rather than:

> "This is a tablet dashboard."

or:

> "This is VS Code with occult styling."

It should remain obvious that every graph mark and state effect can be traced back to real GIWRI structure, history, analysis, or interaction state.

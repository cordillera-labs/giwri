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

The plate must also carry **interior paint**, not merely the outer silhouette. If only the outside edge moves, the effect reads as a coloured halo around a stable panel. In the prototype, each spot-colour separation therefore owns both its outer blocked silhouette and a set of internal title bands, bars, slabs, and registration marks. One transform moves all paint belonging to that separation coherently.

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

The dark interaction/ink layer remains fixed for readability. The effect is therefore strongest at the perimeter of blocked underprints rather than by moving controls or text.

Controls expose:

- Ritual / Deranged presentation;
- maximum separation;
- alignment-cycle duration;
- blocked plate density;
- forced snap-to-registration;
- optional plate-locus debug marks.

Reduced-motion implementations should render the plates aligned rather than depending on animation.

## Semantic boundary

The prototype does **not** encode failure, uncertainty, stale state, execution progress, or instability. Deranged presentation preference is the only source of the ambient registration motion shown here.

If a future operational surface maps registration stability to actual measured state, that mapping must be explicit and inspectable under the normal ambient-state rules. Presentation-driven registration drift must not silently acquire semantic meaning.

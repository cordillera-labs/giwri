# Resource telemetry monitor

**Status:** interface design direction; implementation contract not yet frozen  
**Scope:** resource-telemetry presentation, machine/worker visual grouping, and the hyperspace-armillary monitor concept  
**Authority boundary:** this document defines a proposed visualization over factual resource telemetry. It does not add execution semantics, define scheduler behavior, or claim that telemetry channels not yet exposed by the host/kernel exist.

## 1. Purpose

GIWRI should expose resource telemetry as a legible computational instrument rather than a conventional dashboard of unrelated gauges. The current candidate is a four-dimensional **hyperspace armillary**: a family of linked projected fibers whose geometry, motion, and colour encode measured machine state.

The armillary is intended to make both local parallelism and heterogeneous distributed execution readable at a glance while remaining consistent with the GUI doctrine that the interface is a projection of actual computation, not a source of invented state.

The working visual studies live under `design/prototypes/hyperspace-armillary/`. They are fixture-driven design references. Their controls and values are not evidence of an existing telemetry API.

## 2. Core model: one swarm, machine-local bundles

The monitor should model an execution swarm as **one armillary containing one coherent fiber bundle per machine**.

A machine is not merely a colour applied to a global telemetry field. Each machine has its own resource telemetry, and its bundle should be driven independently by that machine's measurements. This is important for heterogeneous runs: a GPU-heavy remote host may twist strongly while a CPU-saturated host rotates rapidly and an idle host remains sparse and calm.

The visual hierarchy is:

- **swarm** — the complete armillary and its shared camera/composition;
- **machine** — a coherent bundle with a stable colour family and spatial origin;
- **workers on that machine** — fiber density and local colour-spectrum breadth;
- **machine telemetry** — motion and deformation of that machine's bundle.

Global aggregation should not replace machine-local telemetry. Aggregate values may support secondary readouts or whole-instrument framing where useful, but the primary geometry should preserve per-machine differences.

## 3. Current telemetry-to-geometry mapping

The prototype has converged on the following candidate grammar.

| Factual input | Visual channel | Notes |
| --- | --- | --- |
| machine identity | colour-family anchor + shared bundle origin | Stable within a displayed swarm; colour alone must not be the only machine cue. |
| worker count per machine | fiber density | More workers produce more visible fibers in that machine's bundle. |
| worker count per machine | breadth of local colour spectrum | One worker is nearly monochromatic; increasing local parallelism widens the palette around the machine's colour-family anchor. |
| CPU utilization per machine | rotational velocity | Nonlinear response is preferred: low/mid utilization remains readable while the high end becomes substantially faster. |
| memory utilization per machine | 4D projection depth/distortion | Changes the apparent hyperspatial deformation rather than merely changing brightness. |
| network activity per machine | sharp traveling packet-crests | A small number of angular impulses travel along that machine's existing fibers. The current prototype deliberately uses a restrained wave speed. |
| GPU utilization per machine | coherent twist/braiding | GPU load changes the topology-like appearance of the same fiber family and remains visually distinct from network packets. |

This mapping follows a useful general rule: **slow or structural quantities should primarily affect structure; fast quantities should primarily affect motion.**

## 4. Machine identity and origin separation

Colour families alone are insufficient to distinguish, for example, eight workers on one machine from eight workers distributed across several machines. Machine identity therefore gets a second, non-colour cue: all fibers belonging to one machine share a slightly displaced origin.

The current prototype target is approximately **15% of armillary radius** for machine-origin separation. This is a presentation parameter, not a resource metric. It is large enough to make bundles perceptually separable while preserving the impression of one overlapping armillary rather than several independent objects.

The earlier experiment with only a small shared phase offset was too subtle to carry machine grouping by itself. A small phase bias may remain as secondary texture, but origin displacement is the preferred structural cue.

Machine colour families should remain within the established GIWRI gamut rather than expanding into an arbitrary rainbow. The prototype currently explores violet, green, gold, and cyan neighbourhoods. Within each neighbourhood, worker count controls spectrum breadth.

The exact palette assignment strategy for swarms larger than the immediately distinguishable colour-family set remains open. Machine identity must also be available through labels/inspection and must not depend on colour perception alone.

## 5. Motion and the synchronization non-channel

The origin-offset prototype experimented with slowly floating machine origins and a synthetic `synchronization coherence` control. The visual result was acceptable, but there is not currently a canonical GIWRI quantity that clearly deserves that mapping.

Therefore **synchronization is not part of the proposed telemetry contract**.

For implementation, machine origins should use a fixed presentation posture unless and until a factual quantity justifies relative motion. Acceptable presentation choices include:

- static machine origins; or
- extremely slow, fixed ambient/common drift that carries no telemetry meaning.

If ambient drift is used, it must not be labelled or exposed as measured synchronization. A future real quantity such as clock skew, barrier participation, distributed progress, or another explicitly defined coordination measure may motivate a separate mapping, but that decision belongs to the semantics of that measurement rather than to this visual prototype.

## 6. Temporal behavior

Resource telemetry should be smoothed before it reaches presentation channels so ordinary sampling noise does not produce visual jitter. Smoothing is a rendering concern and must not rewrite or obscure the underlying sampled values available to inspection.

Different channels may need different response curves:

- worker/machine topology changes should be comparatively stable;
- CPU rotation should respond quickly, with a deliberately steeper high-utilization curve;
- network packets may respond rapidly but should travel at a visually readable speed;
- memory distortion should change more slowly than packet activity;
- GPU twist should be responsive without causing discontinuous geometry changes.

When measurements become stale, unavailable, or unsupported, the monitor must represent that explicitly rather than silently substituting fixture/default values.

## 7. Instrument semantics and inspection

The armillary is a compact situational-awareness surface, not a replacement for exact telemetry readouts. Operators should be able to inspect a machine/bundle and recover the factual values driving it, including measurement time and availability where the eventual telemetry API provides them.

The visualization must preserve the GUI's authority boundary:

> **The telemetry record is the fact; the armillary is an interpretation of that fact.**

Accordingly:

- no resource activity should be invented merely to keep the armillary visually lively;
- unsupported GPU/network/etc. channels must not be simulated in production;
- visual normalization and smoothing parameters should be presentation-layer configuration;
- fixture-driven prototype states must remain clearly identified as fixtures;
- exact values and provenance should remain available through conventional accessible UI.

## 8. Rendering architecture

The armillary is a strong candidate for the GPU/Canvas portion of GIWRI's hybrid frontend. The renderer should consume a presentation model derived from factual host/kernel telemetry rather than reaching into execution state directly.

Conceptually:

```text
host / kernel resource observations
            |
            v
   typed telemetry snapshot/stream
            |
            v
 presentation adapter
   - availability / staleness
   - normalization
   - smoothing
   - machine grouping
            |
            v
 armillary renderer
   - machine bundle origins
   - fibers / colour families
   - rotation / distortion
   - packet waves / GPU twist
            |
            +----> DOM inspector / exact values
```

The presentation adapter is the correct place to turn units and ranges into bounded visual channels. The renderer should not infer scheduler semantics, machine relationships, or resource ownership from incidental visual state.

## 9. Prototype parameters worth carrying forward

The following are current design candidates rather than frozen constants:

- machine-origin separation: approximately **15% of armillary radius**;
- one machine: one coherent colour-family neighbourhood;
- more workers on a machine: more fibers and wider colour span within that neighbourhood;
- CPU rotation: nonlinear, with substantially greater rotational speed near full utilization;
- network: a few sharp packet-crests rather than a continuous sinusoidal wobble;
- network propagation: intentionally slower than the earliest packet-wave prototype;
- GPU: coherent family twist/braiding, not merely another traveling wave;
- origin drift: static or presentation-only unless a real synchronization/coordination quantity is defined.

These should be tuned against real telemetry distributions once the data path exists rather than treated as semantic constants.

## 10. Validation cases

Before integration, the monitor should be tested against controlled telemetry fixtures that make visual ambiguity obvious. At minimum:

1. hold total workers at eight and compare `8 × 1 machine`, `4 × 2 machines`, and `2 × 4 machines`;
2. hold worker topology constant while saturating CPU on only one machine;
3. hold CPU constant while increasing memory on only one machine;
4. isolate network activity on one machine and GPU activity on another to verify that packet motion and twisting remain distinguishable;
5. compare one idle and one saturated machine in the same swarm;
6. verify unsupported/stale telemetry does not appear as ordinary zero utilization;
7. verify reduced-motion presentation retains machine identity and exact telemetry legibility without depending on animation.

The critical visual test is that **distribution matters**: equal aggregate load distributed differently across machines should not collapse to the same picture.

## 11. Open implementation questions

The visualization concept is mature enough to preserve, but the resource telemetry subsystem itself should be designed from actual runtime capabilities rather than reverse-engineered from the prototype. Remaining questions include:

- which resource measurements GIWRI can obtain portably for local and remote workers;
- sampling cadence and timestamp/staleness semantics;
- machine identity and lifecycle across remote execution;
- how GPU availability/utilization is represented on machines without compatible devices;
- whether network telemetry can be attributed meaningfully per execution machine and at what granularity;
- normalization against machine capacity versus absolute utilization;
- how many simultaneous machine bundles remain visually useful before aggregation/selection is required;
- reduced-motion and lower-intensity presentation equivalents;
- the exact inspector interaction for selecting an overlapping machine bundle.

Those questions should be resolved in the telemetry/data contract before the armillary is connected to production state.

## 12. Design conclusion

The hyperspace armillary should be treated as a **resource telemetry instrument whose fundamental unit is the machine-local bundle**.

The important distinction is not decorative complexity but compositional legibility: worker parallelism changes the density and chromatic breadth of a bundle; each machine remains spatially and chromatically identifiable; and CPU, memory, network, and GPU measurements independently alter that machine's geometry. A heterogeneous execution swarm should therefore look heterogeneous for factual reasons.

The concept should remain fixture-driven until the corresponding telemetry exists. Once the host/kernel exposes those facts, the renderer can become an unusually information-dense resource monitor without requiring GIWRI to invent any new execution semantics.
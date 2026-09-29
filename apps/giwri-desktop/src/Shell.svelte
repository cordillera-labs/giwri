<script lang="ts">
  import { onMount } from "svelte";
  import App from "./App.svelte";

  type UiIntensity = "subdued" | "ritual" | "deranged";

  const PROFILE_STORAGE_KEY = "giwri.ui-intensity.v1";

  const profiles = [
    {
      id: "subdued" as const,
      label: "Subdued",
      posture: "TECHNICAL / MINIMAL MOTION",
      description:
        "The GIWRI palette with technical language, sparse ornament, and quiet functional motion.",
      sigil: "□",
    },
    {
      id: "ritual" as const,
      label: "Ritual",
      posture: "LORE / 4X INSTRUMENTATION",
      description:
        "The authored default: rich hybrid instruments with restrained state-bound effects.",
      sigil: "◇",
    },
    {
      id: "deranged" as const,
      label: "Deranged",
      posture: "LORE / FULL GPU FIELD",
      description:
        "The same interface brought fully alive through particles, energy, and reactive field behavior.",
      sigil: "✦",
    },
  ];

  let initialized = $state(false);
  let firstRun = $state(true);
  let intensity: UiIntensity = $state<UiIntensity>("ritual");
  let preferencePersistence = $state<"local" | "unavailable">("local");

  const selected = $derived(
    profiles.find((profile) => profile.id === intensity) ?? profiles[1]!,
  );
  const vocabularyPosture = $derived(
    intensity === "subdued" ? "GROUNDED TECHNICAL" : "LORE-FLAVORED",
  );
  const motionPosture = $derived(
    intensity === "deranged"
      ? "FULL FIELD"
      : intensity === "ritual"
        ? "RESTRAINED"
        : "MINIMAL",
  );
  const gpuPosture = $derived(
    intensity === "deranged"
      ? "FULL FIELD"
      : intensity === "ritual"
        ? "INSTRUMENTS ONLY"
        : "STATIC FALLBACK",
  );

  function isUiIntensity(value: string | null): value is UiIntensity {
    return value === "subdued" || value === "ritual" || value === "deranged";
  }

  function persistProfile() {
    try {
      window.localStorage.setItem(PROFILE_STORAGE_KEY, intensity);
      preferencePersistence = "local";
    } catch {
      preferencePersistence = "unavailable";
    }
    firstRun = false;
  }

  onMount(() => {
    try {
      const storedProfile = window.localStorage.getItem(PROFILE_STORAGE_KEY);
      if (isUiIntensity(storedProfile)) {
        intensity = storedProfile;
        firstRun = false;
      }
    } catch {
      preferencePersistence = "unavailable";
    } finally {
      initialized = true;
    }
  });
</script>

{#if !initialized}
  <main
    class="boot-shell"
    aria-label="Loading GIWRI desktop presentation"
  ></main>
{:else if firstRun}
  <main class="intensity-shell" data-intensity={intensity}>
    <div class="ambient-grid" aria-hidden="true"></div>
    <div class="field field-a" aria-hidden="true"></div>
    <div class="field field-b" aria-hidden="true"></div>

    <header class="brand instrument">
      <div class="brand-sigil" aria-hidden="true">△</div>
      <div>
        <strong>GIWRI</strong>
        <span>
          {intensity === "subdued"
            ? "DESKTOP WORKSTATION / PRESENTATION CALIBRATION"
            : "DREAMED ORDER NODE / PRESENTATION CALIBRATION"}
        </span>
      </div>
    </header>

    <aside class="profile-datum instrument" aria-label="Presentation boundary">
      <span class="eyebrow">PRESENTATION BOUNDARY</span>
      <div class="datum-row">
        <span>PROFILE</span><b>{selected.label.toUpperCase()}</b>
      </div>
      <div class="datum-row">
        <span>VOCABULARY</span><b>{vocabularyPosture}</b>
      </div>
      <div class="datum-row">
        <span>MOTION</span><b>{motionPosture}</b>
      </div>
      <div class="datum-row">
        <span>WORKFLOW STATE</span><b>UNCHANGED</b>
      </div>
      <p>
        {intensity === "subdued"
          ? "SAME SYSTEM. DIFFERENT PRESENTATION."
          : "SAME TOOLS. DIFFERENT EXPRESSION."}
      </p>
    </aside>

    <section class="selector" aria-labelledby="intensity-title">
      <span class="eyebrow center">PRESENTATION PROFILE</span>
      <h1 id="intensity-title">
        {intensity === "subdued"
          ? "Calibrate presentation"
          : "Calibrate interface expression"}
      </h1>
      <p class="lede">
        Move the presentation detent and inspect the same GIWRI instrument under
        each rendering posture. This setting changes presentation only.
      </p>

      <div class="calibration-frame">
        <div class="calibration-specimen">
          <div class="specimen-heading">
            <span>LIVE PRESENTATION SPECIMEN</span>
            <b>{selected.label.toUpperCase()}</b>
          </div>

          <div class="specimen-field" aria-hidden="true">
            <span class="specimen-rail rail-a"></span>
            <span class="specimen-rail rail-b"></span>
            <span class="specimen-rail rail-c"></span>
            <span class="specimen-plate plate-a"></span>
            <span class="specimen-plate plate-b"></span>
            <span class="specimen-axis axis-a"></span>
            <span class="specimen-axis axis-b"></span>
            <span class="specimen-locus"><b>{selected.sigil}</b></span>
            <span class="specimen-index index-0">00</span>
            <span class="specimen-index index-1">01</span>
            <span class="specimen-index index-2">02</span>
          </div>

          <div class="specimen-copy">
            <strong>{selected.label}</strong>
            <span>{selected.posture}</span>
            <p>{selected.description}</p>
          </div>
        </div>

        <div
          class="profile-detents"
          role="radiogroup"
          aria-label="Presentation profile"
        >
          {#each profiles as profile, index (profile.id)}
            <button
              type="button"
              role="radio"
              aria-checked={intensity === profile.id}
              class="profile-detent"
              class:selected={intensity === profile.id}
              onclick={() => (intensity = profile.id)}
            >
              <small>0{index}</small>
              <strong>{profile.label}</strong>
              <span>{profile.posture}</span>
              {#if profile.id === "ritual"}<em>DEFAULT</em>{/if}
            </button>
          {/each}
        </div>
      </div>

      <button class="continue" type="button" onclick={persistProfile}>
        <span>Continue</span><b>→</b><small
          >{selected.label.toUpperCase()} PROFILE</small
        >
      </button>
      <span class="fixture-note">
        {preferencePersistence === "local"
          ? "LOCAL PRESENTATION PREFERENCE · NOT WORKFLOW STATE"
          : "PREFERENCE STORAGE UNAVAILABLE · SESSION ONLY"}
      </span>
    </section>

    <aside class="advisory instrument">
      <div class="instrument-heading">
        <span class="eyebrow">STARTUP ADVISORY</span><strong
          >DISPLAY ONLY</strong
        >
      </div>
      <p>
        This profile affects vocabulary, ornament, motion, and rendering
        intensity only. It does not alter {intensity === "subdued"
          ? "workflow"
          : "Ritual"} semantics, available tools, execution authority, or recorded
        history.
      </p>
      <div class="rule"><span>SEMANTICS</span><b>UNCHANGED</b></div>
      <div class="rule"><span>CAPABILITIES</span><b>UNCHANGED</b></div>
      <div class="rule"><span>GPU EFFECTS</span><b>{gpuPosture}</b></div>
      <small
        >GPU presentation is a rendering preference, not evidence that a
        graphics backend is available.</small
      >
    </aside>

    <aside class="profile-readout instrument">
      <span class="eyebrow"
        >{intensity === "subdued" ? "CURRENT PROFILE" : "CURRENT MASK"}</span
      >
      <strong>{selected.label}</strong>
      <p>{selected.posture}</p>
      <span class="maxim">
        {intensity === "subdued"
          ? "SAME SYSTEM. DIFFERENT PRESENTATION."
          : "SAME MIND. DIFFERENT MASK."}
      </span>
    </aside>
  </main>
{:else}
  <div class="profile-host" data-intensity={intensity}>
    <App />
  </div>
{/if}

<style>
  :global(*) {
    box-sizing: border-box;
  }
  :global(html),
  :global(body) {
    margin: 0;
    min-width: 980px;
    min-height: 100vh;
    background: #050709;
  }
  :global(button) {
    font: inherit;
  }

  .boot-shell,
  .profile-host {
    min-height: 100vh;
    background: #050709;
  }

  .profile-host[data-intensity="subdued"] :global(.workstation) {
    --violet: #90859f;
    --gold: #b8b29d;
    --cyan: #8fc7ca;
    background: #070a0c;
  }
  .profile-host[data-intensity="subdued"] :global(.ambient-grid) {
    opacity: 0.07;
  }
  .profile-host[data-intensity="subdued"] :global(.orbit),
  .profile-host[data-intensity="subdued"] :global(.axis-mark),
  .profile-host[data-intensity="subdued"] :global(.selection-sigil) {
    display: none;
  }
  .profile-host[data-intensity="subdued"] :global(.instrument) {
    clip-path: none;
    border-color: rgba(184, 178, 157, 0.24);
    box-shadow: inset 0 0 0 1px rgba(232, 226, 207, 0.018);
  }
  .profile-host[data-intensity="subdued"] :global(.choice),
  .profile-host[data-intensity="subdued"] :global(.enter-workstation) {
    clip-path: none;
    box-shadow: none;
  }
  .profile-host[data-intensity="subdued"] :global(.choice.project),
  .profile-host[data-intensity="subdued"] :global(.choice.ritual) {
    border-color: rgba(143, 199, 202, 0.34);
  }
  .profile-host[data-intensity="subdued"]
    :global(.node.selected .outer-contour),
  .profile-host[data-intensity="subdued"] :global(.outer-contour) {
    filter: none;
  }

  .profile-host[data-intensity="deranged"] :global(.workstation) {
    background:
      radial-gradient(
        circle at 50% 44%,
        rgba(122, 54, 164, 0.17),
        transparent 34%
      ),
      radial-gradient(
        circle at 52% 52%,
        rgba(61, 146, 111, 0.095),
        transparent 29%
      ),
      #040608;
  }
  .profile-host[data-intensity="deranged"] :global(.ambient-grid) {
    opacity: 0.34;
  }
  .profile-host[data-intensity="deranged"] :global(.orbit) {
    border-color: rgba(213, 184, 107, 0.23);
    filter: drop-shadow(0 0 12px rgba(170, 124, 255, 0.1));
  }
  .profile-host[data-intensity="deranged"] :global(.orbit::before) {
    border-color: rgba(170, 124, 255, 0.2);
  }
  .profile-host[data-intensity="deranged"] :global(.orbit::after) {
    border-color: rgba(101, 217, 223, 0.15);
  }
  .profile-host[data-intensity="deranged"] :global(.instrument) {
    border-color: rgba(213, 184, 107, 0.56);
    box-shadow:
      inset 0 0 0 1px rgba(232, 226, 207, 0.035),
      0 16px 40px rgba(0, 0, 0, 0.34),
      0 0 18px rgba(170, 124, 255, 0.035);
  }
  .profile-host[data-intensity="deranged"] :global(.outer-contour) {
    filter: drop-shadow(0 0 6px rgba(180, 240, 74, 0.45));
  }
  .profile-host[data-intensity="deranged"] :global(.edges .value-edge) {
    filter: drop-shadow(0 0 3px rgba(101, 217, 223, 0.32));
  }
  .profile-host[data-intensity="deranged"] :global(.edges .order-only) {
    filter: drop-shadow(0 0 3px rgba(213, 184, 107, 0.25));
  }

  .intensity-shell {
    --ink: #e9e3d0;
    --muted: #77807c;
    --green: #b4f04a;
    --violet: #aa7cff;
    --gold: #d5b86b;
    --cyan: #65d9df;
    position: relative;
    min-height: 100vh;
    overflow: hidden;
    color: var(--ink);
    background:
      radial-gradient(
        circle at 50% 48%,
        rgba(91, 49, 122, 0.1),
        transparent 34%
      ),
      radial-gradient(
        circle at 50% 50%,
        rgba(53, 123, 102, 0.055),
        transparent 23%
      ),
      #050709;
    font-family: "Arial Narrow", "Roboto Condensed", system-ui, sans-serif;
    letter-spacing: 0.045em;
  }
  .intensity-shell[data-intensity="subdued"] {
    background: #06090b;
  }
  .intensity-shell[data-intensity="subdued"] .field {
    opacity: 0.14;
  }
  .intensity-shell[data-intensity="subdued"] .ambient-grid {
    opacity: 0.1;
  }
  .intensity-shell[data-intensity="deranged"] {
    background:
      radial-gradient(
        circle at 50% 48%,
        rgba(116, 50, 162, 0.18),
        transparent 36%
      ),
      radial-gradient(
        circle at 48% 52%,
        rgba(74, 150, 114, 0.09),
        transparent 28%
      ),
      #040608;
  }
  .intensity-shell[data-intensity="deranged"] .field {
    opacity: 0.72;
    filter: drop-shadow(0 0 10px rgba(170, 124, 255, 0.16));
  }

  .ambient-grid {
    position: absolute;
    inset: 0;
    opacity: 0.2;
    pointer-events: none;
    background-image:
      linear-gradient(rgba(232, 226, 207, 0.035) 1px, transparent 1px),
      linear-gradient(90deg, rgba(232, 226, 207, 0.035) 1px, transparent 1px);
    background-size: 48px 48px;
    mask-image: radial-gradient(circle at center, black 10%, transparent 92%);
  }
  .field {
    position: absolute;
    left: 50%;
    top: 48%;
    translate: -50% -50%;
    width: min(78vw, 1100px);
    aspect-ratio: 1.7;
    border: 1px solid rgba(213, 184, 107, 0.16);
    border-radius: 50%;
    transform: rotate(-7deg);
    pointer-events: none;
    opacity: 0.42;
  }
  .field::before,
  .field::after {
    content: "";
    position: absolute;
    inset: 12%;
    border: 1px solid rgba(170, 124, 255, 0.16);
    border-radius: 50%;
    transform: rotate(29deg);
  }
  .field::after {
    inset: 28%;
    border-color: rgba(101, 217, 223, 0.12);
    transform: rotate(-38deg);
  }
  .field-b {
    width: min(56vw, 780px);
    transform: rotate(13deg);
    border-style: dashed;
    border-color: rgba(180, 240, 74, 0.1);
  }

  .instrument {
    background: linear-gradient(
      135deg,
      rgba(18, 21, 23, 0.97),
      rgba(7, 9, 10, 0.95)
    );
    border: 1px solid rgba(213, 184, 107, 0.42);
    box-shadow:
      inset 0 0 0 1px rgba(232, 226, 207, 0.025),
      0 14px 34px rgba(0, 0, 0, 0.28);
    clip-path: polygon(0 0, calc(100% - 14px) 0, 100% 14px, 100% 100%, 0 100%);
  }
  .eyebrow {
    color: var(--cyan);
    font-size: 0.61rem;
    letter-spacing: 0.21em;
    text-transform: uppercase;
  }
  .center {
    color: var(--gold);
  }
  .brand {
    position: absolute;
    z-index: 6;
    top: 24px;
    left: 28px;
    width: 318px;
    min-height: 72px;
    padding: 11px 15px;
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .brand-sigil {
    width: 45px;
    height: 45px;
    display: grid;
    place-items: center;
    border: 1px solid rgba(180, 240, 74, 0.38);
    color: var(--green);
    font-size: 1.45rem;
    transform: rotate(45deg);
  }
  .brand > div:last-child {
    display: grid;
    gap: 2px;
  }
  .brand strong {
    font-family: Georgia, serif;
    font-weight: 400;
    font-size: 1.65rem;
    letter-spacing: 0.23em;
  }
  .brand span {
    color: var(--muted);
    font:
      0.57rem ui-monospace,
      monospace;
    letter-spacing: 0.07em;
  }

  .profile-datum {
    position: absolute;
    z-index: 6;
    left: 28px;
    top: 120px;
    width: 230px;
    padding: 14px;
  }
  .profile-datum > .eyebrow {
    display: block;
    margin-bottom: 10px;
  }
  .datum-row {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 10px;
    padding: 8px 1px;
    border-top: 1px solid rgba(232, 226, 207, 0.08);
    font-size: 0.52rem;
  }
  .datum-row span {
    color: #747e7a;
    letter-spacing: 0.11em;
  }
  .datum-row b {
    color: var(--cyan);
    font-weight: 400;
    font-size: 0.48rem;
    letter-spacing: 0.08em;
    text-align: right;
  }
  .datum-row:last-of-type b {
    color: var(--green);
  }
  .profile-datum > p {
    margin: 10px 1px 0;
    padding-top: 10px;
    border-top: 1px solid rgba(213, 184, 107, 0.15);
    color: var(--cyan);
    font-size: 0.5rem;
    letter-spacing: 0.14em;
    line-height: 1.55;
  }

  .selector {
    position: absolute;
    z-index: 5;
    left: 50%;
    top: 49%;
    translate: -50% -50%;
    width: min(66vw, 980px);
    text-align: center;
    display: grid;
    justify-items: center;
  }
  .selector h1 {
    margin: 9px 0 7px;
    font-family: Georgia, serif;
    font-weight: 400;
    font-size: clamp(2rem, 3.5vw, 3.75rem);
    letter-spacing: 0.01em;
    text-shadow: 0 0 24px rgba(232, 226, 207, 0.08);
  }
  .lede {
    max-width: 720px;
    margin: 0;
    color: #b8a7d7;
    font-family: Georgia, serif;
    font-size: 0.92rem;
    line-height: 1.55;
  }
  .profile-frame {
    width: 100%;
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 0;
    margin-top: 36px;
    border-top: 1px solid rgba(213, 184, 107, 0.26);
    border-bottom: 1px solid rgba(213, 184, 107, 0.26);
    background: rgba(5, 8, 10, 0.52);
  }
  .profile {
    position: relative;
    min-height: 330px;
    padding: 30px 22px 24px;
    border: 0;
    border-left: 1px solid rgba(213, 184, 107, 0.22);
    background: linear-gradient(
      180deg,
      rgba(9, 12, 15, 0.82),
      rgba(5, 7, 9, 0.9)
    );
    color: var(--ink);
    cursor: pointer;
    display: grid;
    justify-items: center;
    align-content: start;
    gap: 8px;
    clip-path: polygon(0 0, calc(100% - 16px) 0, 100% 16px, 100% 100%, 0 100%);
  }
  .profile:last-child {
    border-right: 1px solid rgba(213, 184, 107, 0.22);
  }
  .profile:hover {
    background: linear-gradient(
      180deg,
      rgba(15, 20, 21, 0.94),
      rgba(6, 9, 10, 0.95)
    );
  }
  .profile.selected {
    z-index: 2;
    outline: 1px solid var(--green);
    outline-offset: -6px;
    box-shadow:
      0 0 28px rgba(180, 240, 74, 0.09),
      inset 0 0 24px rgba(180, 240, 74, 0.035);
  }
  .profile:first-child.selected {
    outline-color: var(--cyan);
  }
  .profile:last-child.selected {
    outline-color: var(--violet);
    box-shadow:
      0 0 30px rgba(170, 124, 255, 0.12),
      inset 0 0 24px rgba(170, 124, 255, 0.05);
  }
  .recommendation {
    position: absolute;
    top: -12px;
    left: 18%;
    right: 18%;
    height: 24px;
    display: grid;
    place-items: center;
    background: #07100a;
    border: 1px solid var(--green);
    color: var(--green);
    font-size: 0.53rem;
    letter-spacing: 0.18em;
  }
  .preview {
    position: relative;
    width: 128px;
    height: 128px;
    display: grid;
    place-items: center;
    margin: 8px 0 7px;
  }
  .preview-ring {
    position: absolute;
    inset: 8px;
    border: 1px solid rgba(213, 184, 107, 0.48);
    border-radius: 50%;
  }
  .preview-ring::before,
  .preview-ring::after {
    content: "";
    position: absolute;
    inset: 17px;
    border: 1px solid rgba(170, 124, 255, 0.38);
    border-radius: 50%;
    transform: rotate(32deg) scaleY(0.55);
  }
  .preview-ring::after {
    inset: 31px;
    border-color: rgba(101, 217, 223, 0.38);
    transform: rotate(-32deg) scaleY(0.7);
  }
  .preview-axis {
    position: absolute;
    width: 92px;
    border-top: 1px solid rgba(213, 184, 107, 0.42);
    transform: rotate(60deg);
  }
  .preview b {
    color: var(--green);
    font:
      2.4rem Georgia,
      serif;
    text-shadow: 0 0 12px rgba(180, 240, 74, 0.25);
  }
  .profile:first-child .preview b {
    color: var(--cyan);
    text-shadow: none;
  }
  .profile:first-child .preview-ring::before,
  .profile:first-child .preview-ring::after {
    display: none;
  }
  .profile:last-child .preview b {
    color: var(--violet);
    text-shadow: 0 0 18px rgba(170, 124, 255, 0.45);
  }
  .profile:last-child .preview-ring {
    box-shadow: 0 0 20px rgba(170, 124, 255, 0.16);
  }
  .profile > strong {
    font-family: Georgia, serif;
    font-weight: 400;
    font-size: 1.35rem;
    letter-spacing: 0.02em;
  }
  .profile > small {
    color: var(--cyan);
    font-size: 0.52rem;
    letter-spacing: 0.16em;
  }
  .profile:last-child > small {
    color: var(--green);
  }
  .profile p {
    max-width: 235px;
    margin: 5px 0 0;
    color: #8e9894;
    font:
      0.63rem/1.55 ui-monospace,
      monospace;
    letter-spacing: 0.03em;
  }

  .continue {
    margin-top: 25px;
    min-width: 315px;
    padding: 10px 26px;
    display: grid;
    grid-template-columns: 1fr 24px;
    gap: 2px 12px;
    border: 1px solid rgba(180, 240, 74, 0.62);
    background: rgba(7, 18, 13, 0.94);
    color: var(--green);
    cursor: pointer;
    clip-path: polygon(
      12px 0,
      calc(100% - 12px) 0,
      100% 50%,
      calc(100% - 12px) 100%,
      12px 100%,
      0 50%
    );
    box-shadow: 0 0 20px rgba(180, 240, 74, 0.08);
  }
  .continue span {
    font-family: Georgia, serif;
    font-size: 1rem;
    color: var(--ink);
    justify-self: end;
  }
  .continue b {
    grid-row: 1 / 3;
    grid-column: 2;
    align-self: center;
    font-size: 1.25rem;
  }
  .continue small {
    grid-column: 1;
    justify-self: end;
    font-size: 0.45rem;
    letter-spacing: 0.15em;
  }
  .fixture-note {
    margin-top: 8px;
    color: #5e6865;
    font:
      0.49rem ui-monospace,
      monospace;
    letter-spacing: 0.13em;
  }

  .advisory {
    position: absolute;
    z-index: 6;
    right: 28px;
    top: 120px;
    width: 286px;
    padding: 13px;
  }
  .instrument-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 9px;
    border-bottom: 1px solid rgba(213, 184, 107, 0.18);
  }
  .instrument-heading strong {
    color: var(--gold);
    font-size: 0.55rem;
    letter-spacing: 0.12em;
    font-weight: 500;
  }
  .advisory p {
    color: #99a29f;
    font:
      0.59rem/1.55 ui-monospace,
      monospace;
    letter-spacing: 0.025em;
  }
  .rule {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 1px;
    border-top: 1px solid rgba(232, 226, 207, 0.08);
    font-size: 0.55rem;
  }
  .rule span {
    color: #747e7a;
  }
  .rule b {
    color: var(--green);
    font-weight: 400;
  }
  .advisory > small {
    display: block;
    margin-top: 9px;
    color: #636d69;
    font:
      0.52rem/1.45 ui-monospace,
      monospace;
  }
  .profile-readout {
    position: absolute;
    right: 28px;
    bottom: 28px;
    width: 286px;
    padding: 12px 14px;
    display: grid;
    gap: 5px;
  }
  .profile-readout strong {
    font-family: Georgia, serif;
    font-weight: 400;
    font-size: 1.1rem;
  }
  .profile-readout p {
    margin: 0;
    color: #7b8581;
    font-size: 0.53rem;
    letter-spacing: 0.12em;
  }
  .maxim {
    margin-top: 7px;
    padding-top: 8px;
    border-top: 1px solid rgba(170, 124, 255, 0.18);
    color: #b590ef;
    font-size: 0.5rem;
    letter-spacing: 0.18em;
  }

  @media (max-width: 1180px) {
    .profile-datum {
      width: 195px;
    }
    .advisory,
    .profile-readout {
      width: 235px;
    }
    .selector {
      width: min(60vw, 760px);
    }
    .profile {
      min-height: 300px;
      padding-inline: 14px;
    }
    .profile p {
      font-size: 0.57rem;
    }
  }
</style>

<script lang="ts">
  import { onMount } from "svelte";

  type FieldCapability = "checking" | "webgl2" | "static";

  let visible = $state(false);
  let capability: FieldCapability = $state("checking");

  onMount(() => {
    const readVisibility = () => {
      visible = Boolean(
        document.querySelector('.intensity-shell[data-intensity="deranged"]'),
      );
    };

    const probe = document.createElement("canvas");
    capability = probe.getContext("webgl2") ? "webgl2" : "static";

    const observer = new MutationObserver(readVisibility);
    observer.observe(document.documentElement, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["data-intensity"],
    });
    readVisibility();

    return () => observer.disconnect();
  });
</script>

{#if visible}
  <aside
    class="capability-instrument"
    aria-label="Deranged presentation capability"
  >
    <span class="eyebrow">DISPLAY CAPABILITY</span>
    <div class="capability-row">
      <span>FIELD BACKEND</span>
      <strong class:available={capability === "webgl2"}>
        {capability === "webgl2"
          ? "WEBGL2 AVAILABLE"
          : capability === "static"
            ? "STATIC FALLBACK"
            : "CHECKING"}
      </strong>
    </div>
    <div class="capability-row">
      <span>POWER POSTURE</span><strong>HIGH-PERFORMANCE REQUEST</strong>
    </div>
    <p>
      {capability === "webgl2"
        ? "Animated presentation field enabled for this preview. Hardware acceleration is not inferred from WebGL2 availability."
        : capability === "static"
          ? "The Deranged profile remains selectable; this display will use its static presentation fallback."
          : "Checking this display for the optional WebGL2 presentation field."}
    </p>
  </aside>
{/if}

<style>
  .capability-instrument {
    --ink: #e9e3d0;
    --muted: #77807c;
    --green: #b4f04a;
    --violet: #aa7cff;
    --gold: #d5b86b;
    --cyan: #65d9df;
    position: fixed;
    z-index: 9;
    left: 28px;
    bottom: 28px;
    width: 230px;
    padding: 13px 14px;
    color: var(--ink);
    background: linear-gradient(
      135deg,
      rgba(18, 21, 23, 0.97),
      rgba(7, 9, 10, 0.95)
    );
    border: 1px solid rgba(170, 124, 255, 0.5);
    box-shadow:
      inset 0 0 0 1px rgba(232, 226, 207, 0.025),
      0 0 22px rgba(170, 124, 255, 0.055);
    clip-path: polygon(0 0, calc(100% - 14px) 0, 100% 14px, 100% 100%, 0 100%);
    font-family: "Arial Narrow", "Roboto Condensed", system-ui, sans-serif;
    letter-spacing: 0.045em;
    pointer-events: none;
  }

  .eyebrow {
    display: block;
    margin-bottom: 9px;
    color: var(--violet);
    font-size: 0.56rem;
    letter-spacing: 0.2em;
  }

  .capability-row {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 8px;
    padding: 7px 0;
    border-top: 1px solid rgba(232, 226, 207, 0.08);
    font-size: 0.49rem;
  }

  .capability-row span {
    color: var(--muted);
    letter-spacing: 0.1em;
  }

  .capability-row strong {
    max-width: 118px;
    color: var(--gold);
    font-weight: 400;
    letter-spacing: 0.07em;
    text-align: right;
  }

  .capability-row strong.available {
    color: var(--green);
  }

  p {
    margin: 9px 0 0;
    padding-top: 9px;
    border-top: 1px solid rgba(101, 217, 223, 0.12);
    color: #69736f;
    font:
      0.5rem/1.5 ui-monospace,
      monospace;
    letter-spacing: 0.025em;
  }

  @media (max-width: 1180px) {
    .capability-instrument {
      width: 195px;
    }
    .capability-row {
      grid-template-columns: 1fr;
    }
    .capability-row strong {
      max-width: none;
      text-align: left;
    }
  }
</style>

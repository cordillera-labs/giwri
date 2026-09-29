<script lang="ts">
  let {
    kind = "corner",
  }: {
    kind?: "corner" | "rule";
  } = $props();
</script>

{#if kind === "corner"}
  <svg
    class="frame-motif frame-motif--corner"
    viewBox="0 0 320 92"
    preserveAspectRatio="none"
    aria-hidden="true"
  >
    <g class="motif-machined">
      <path class="motif-primary" d="M18 86V24L30 12H250L264 20H306"></path>
      <path class="motif-secondary" d="M25 86V29L34 20H248L259 27H300"></path>
      <path
        class="motif-terminal"
        d="M306 14V26M300 20H312M12 80H24M18 74V86"
      ></path>
      <rect
        class="motif-locus"
        x="14"
        y="8"
        width="8"
        height="8"
        transform="rotate(45 18 12)"
      ></rect>
    </g>

    <g class="motif-ritual">
      <path
        class="motif-primary"
        d="M18 88V28L34 12H224L238 22H266L278 12H306"
      ></path>
      <path
        class="motif-secondary"
        d="M26 88V34L39 20H220L235 30H262L274 20H298"
      ></path>
      <path
        class="motif-terminal"
        d="M306 6V18M300 12H312M18 72H10V84H18M266 12L278 0L290 12"
      ></path>
      <path
        class="motif-knot"
        d="M8 12H11L18 5L25 12H30M18 5V0M238 22L246 14L254 22"
      ></path>
      <rect
        class="motif-locus"
        x="14"
        y="8"
        width="8"
        height="8"
        transform="rotate(45 18 12)"
      ></rect>
      <rect
        class="motif-locus motif-locus-secondary"
        x="274"
        y="8"
        width="8"
        height="8"
        transform="rotate(45 278 12)"
      ></rect>
    </g>

    <g class="motif-spectral">
      <path d="M13 88V25L31 7H226L240 17H264L276 7H298"></path>
      <path d="M31 88V38L43 25H216L232 35H258"></path>
      <path d="M270 17L282 5L294 17H312"></path>
    </g>
  </svg>
{:else}
  <svg
    class="frame-motif frame-motif--rule"
    viewBox="0 0 320 40"
    preserveAspectRatio="none"
    aria-hidden="true"
  >
    <g class="motif-machined">
      <path class="motif-primary" d="M24 9H302"></path>
      <path class="motif-secondary" d="M30 15H292"></path>
      <path
        class="motif-terminal"
        d="M18 4V20M12 12H24M302 5V13M298 9H306"
      ></path>
      <rect
        class="motif-locus"
        x="14"
        y="8"
        width="8"
        height="8"
        transform="rotate(45 18 12)"
      ></rect>
    </g>

    <g class="motif-ritual">
      <path class="motif-primary" d="M28 9H260L272 21H306"></path>
      <path class="motif-secondary" d="M36 15H254L264 25H294"></path>
      <path
        class="motif-terminal"
        d="M28 3L22 9L28 15M14 9H34M306 13V29M300 21H312"
      ></path>
      <path class="motif-knot" d="M272 21L280 13L288 21"></path>
      <rect
        class="motif-locus"
        x="18"
        y="5"
        width="8"
        height="8"
        transform="rotate(45 22 9)"
      ></rect>
      <rect
        class="motif-locus motif-locus-secondary"
        x="276"
        y="17"
        width="8"
        height="8"
        transform="rotate(45 280 21)"
      ></rect>
    </g>

    <g class="motif-spectral">
      <path d="M24 5H264L276 17H313"></path>
      <path d="M40 20H248L258 30H300"></path>
    </g>
  </svg>
{/if}

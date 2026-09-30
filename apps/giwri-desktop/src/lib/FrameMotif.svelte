<script lang="ts">
  let {
    kind = "corner",
  }: {
    kind?: "corner" | "rule" | "rail";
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
      <path class="motif-terminal" d="M306 14V26M300 20H312M12 80H24M18 74V86"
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
      <path class="motif-primary" d="M18 88V28L34 12H260L272 20H306"></path>
      <path class="motif-secondary" d="M26 88V34L39 20H256L268 27H298"></path>
      <path class="motif-terminal" d="M306 4V24M300 12H312M18 72H10V84H18"
      ></path>
      <path class="motif-knot" d="M8 12H11L18 5L25 12H30M18 5V0"></path>
      <rect
        class="motif-locus"
        x="14"
        y="8"
        width="8"
        height="8"
        transform="rotate(45 18 12)"
      ></rect>
    </g>

    <g class="motif-spectral">
      <path d="M13 88V25L31 7H256L268 15H312"></path>
      <path d="M31 88V38L43 25H252L264 32H300"></path>
    </g>
  </svg>
{:else if kind === "rule"}
  <svg
    class="frame-motif frame-motif--rule"
    viewBox="0 0 320 40"
    preserveAspectRatio="none"
    aria-hidden="true"
  >
    <g class="motif-machined">
      <path class="motif-primary" d="M24 9H302"></path>
      <path class="motif-secondary" d="M30 15H292"></path>
      <path class="motif-terminal" d="M18 4V20M12 12H24M302 5V13M298 9H306"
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
{:else}
  <svg
    class="frame-motif frame-motif--rail"
    viewBox="0 0 320 72"
    preserveAspectRatio="none"
    aria-hidden="true"
  >
    <g class="motif-machined">
      <path class="motif-primary" d="M10 68V20L22 8H304"></path>
      <path class="motif-secondary" d="M18 68V25L28 15H292"></path>
      <path class="motif-terminal" d="M304 2V14M298 8H310"></path>
      <rect
        class="motif-locus"
        x="6"
        y="4"
        width="8"
        height="8"
        transform="rotate(45 10 8)"
      ></rect>
    </g>

    <g class="motif-ritual">
      <path class="motif-primary" d="M10 68V20L22 8H250L260 16H304"></path>
      <path class="motif-secondary" d="M18 68V25L28 15H246L256 23H292"></path>
      <path class="motif-terminal" d="M304 2V18M298 10H310"></path>
      <rect
        class="motif-locus"
        x="6"
        y="4"
        width="8"
        height="8"
        transform="rotate(45 10 8)"
      ></rect>
    </g>

    <g class="motif-spectral">
      <path d="M5 68V17L19 3H252L262 11H312"></path>
      <path d="M23 68V29L32 20H242L252 28H296"></path>
    </g>
  </svg>
{/if}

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
      <path
        class="motif-primary"
        d="M18 88V30C18 18 24 12 36 12H236C250 12 257 17 263 25C269 33 278 35 289 31C298 28 303 20 306 13"
      ></path>
      <path
        class="motif-secondary"
        d="M26 88V34C26 24 31 20 41 20H232C244 20 250 24 255 31C262 41 272 44 283 40C291 37 297 31 300 24"
      ></path>
      <path
        class="motif-terminal"
        d="M299 25C307 26 312 30 312 36C312 42 307 46 301 46C295 46 291 42 291 37C291 33 294 29 299 25ZM18 75C10 76 7 80 8 85C9 90 13 92 18 91C23 90 26 86 25 82C24 78 22 76 18 75Z"
      ></path>
      <path
        class="motif-knot"
        d="M18 12C18 5 25 3 31 6C36 9 36 15 31 18C26 21 21 19 18 15C15 11 13 7 9 7C5 7 3 10 4 14C5 17 8 19 12 18"
      ></path>
      <circle class="motif-locus" cx="18" cy="12" r="2.3"></circle>
    </g>

    <g class="motif-spectral">
      <path
        d="M13 88V31C13 16 22 7 38 7H238C254 7 263 13 269 22C275 31 284 32 295 27"
      ></path>
      <path d="M30 88V37C30 28 35 24 44 24H230"></path>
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
      <path class="motif-primary" d="M34 9H282C293 9 300 13 306 20"></path>
      <path class="motif-secondary" d="M39 15H272C285 15 291 19 296 26"></path>
      <path
        class="motif-terminal"
        d="M33 9C24 4 15 5 10 12C6 18 9 24 15 25C21 26 26 22 27 17C28 13 26 10 22 9C17 8 13 11 13 15M305 20C311 21 314 25 313 29C312 33 308 35 304 34C300 33 298 30 299 27C300 24 302 22 305 20"
      ></path>
      <circle class="motif-locus" cx="33" cy="9" r="2.1"></circle>
    </g>

    <g class="motif-spectral">
      <path d="M29 5H285C298 5 307 10 313 18"></path>
    </g>
  </svg>
{/if}

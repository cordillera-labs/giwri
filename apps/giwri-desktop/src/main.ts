import { mount, unmount } from "svelte";
import Shell from "./Shell.svelte";
import DerangedCapability from "./lib/DerangedCapability.svelte";
import DerangedField from "./lib/DerangedField.svelte";
import { installPresentationTokenRuntime } from "./lib/presentation-tokens";
import "./fonts.css";
import "./presentation-tokens.css";
import "./viewer-registration.css";
import "./viewer-graph-emphasis.css";
import "./viewer-periphery-focus.css";
import "./viewer-handoff.css";
import "./first-run-art-direction.css";
import "./selection-surface-art-direction.css";
import "./selection-resolution-warning.css";
import "./selection-resolution-handoff.css";
import "./subdued-operational-art-direction.css";
import "./workstation-materiality.css";
import "./viewer-workflow-instruments.css";
import "./viewer-schema-handoff.css";
import "./frame-system.css";
import "./prototype-convergence.css";
import "./ritual-operational-art-direction.css";
import "./deranged-operational-art-direction.css";
import "./frame-motifs.css";
import "./components/identity.css";
import "./components/projection.css";
import "./components/camera.css";
import "./components/inspector.css";
import "./components/lenses.css";
import "./components/footer.css";
import "./components/first-run.css";
import "./components/selection.css";
import "./components/rail.css";

const target = document.getElementById("app");
if (!target) {
  throw new Error("#app element not found");
}

// Load every bundled face up front. Faces otherwise load on first use, so a
// surface that first shows a face (Subdued's serif) would lay out in a
// fallback and reflow when it arrives. These are local assets, not network.
for (const face of document.fonts) void face.load();

const disconnectPresentationTokens = installPresentationTokenRuntime(document);
const derangedField = mount(DerangedField, { target: document.body });
const derangedCapability = mount(DerangedCapability, { target: document.body });
const app = mount(Shell, { target });

if (import.meta.hot) {
  import.meta.hot.dispose(() => {
    disconnectPresentationTokens();
    void unmount(derangedField);
    void unmount(derangedCapability);
  });
}

export default app;

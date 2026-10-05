import { mount, unmount } from "svelte";
import Shell from "./Shell.svelte";
import DerangedCapability from "./lib/DerangedCapability.svelte";
import DerangedField from "./lib/DerangedField.svelte";
import { installPresentationTokenRuntime } from "./lib/presentation-tokens";
import "./fonts.css";
import "./presentation-tokens.css";
import "./viewer-registration.css";
import "./viewer-graph-emphasis.css";
import "./viewer-inspector-registration.css";
import "./viewer-inspector-materiality.css";
import "./viewer-inspector-positioning.css";
import "./viewer-periphery-focus.css";
import "./viewer-lens-materiality.css";
import "./viewer-handoff.css";
import "./first-run-art-direction.css";
import "./selection-surface-art-direction.css";
import "./selection-surface-registration.css";
import "./selection-resolution-warning.css";
import "./selection-resolution-handoff.css";
import "./selection-ready-handoff.css";
import "./subdued-operational-art-direction.css";
import "./workstation-materiality.css";
import "./viewer-workflow-instruments.css";
import "./viewer-schema-handoff.css";
import "./frame-system.css";
import "./prototype-convergence.css";
import "./ritual-operational-art-direction.css";
import "./deranged-operational-art-direction.css";
import "./frame-motifs.css";

const target = document.getElementById("app");
if (!target) {
  throw new Error("#app element not found");
}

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

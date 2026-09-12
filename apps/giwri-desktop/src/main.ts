import { mount } from "svelte";
import Shell from "./Shell.svelte";
import { installPresentationTokenRuntime } from "./lib/presentation-tokens";
import "./presentation-tokens.css";
import "./viewer-registration.css";
import "./viewer-inspector-registration.css";
import "./viewer-handoff.css";
import "./first-run-art-direction.css";
import "./selection-surface-art-direction.css";
import "./selection-surface-registration.css";
import "./selection-resolution-warning.css";

const target = document.getElementById("app");
if (!target) {
  throw new Error("#app element not found");
}

const disconnectPresentationTokens = installPresentationTokenRuntime(document);
const app = mount(Shell, { target });

if (import.meta.hot) {
  import.meta.hot.dispose(disconnectPresentationTokens);
}

export default app;

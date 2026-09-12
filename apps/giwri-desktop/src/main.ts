import { mount } from "svelte";
import Shell from "./Shell.svelte";
import { installRitualCameraController } from "./lib/ritual-camera-dom";

const target = document.getElementById("app");
if (!target) {
  throw new Error("#app element not found");
}

const app = mount(Shell, { target });
installRitualCameraController();

export default app;

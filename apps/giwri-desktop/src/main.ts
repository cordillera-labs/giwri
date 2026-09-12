import { mount } from "svelte";
import Shell from "./Shell.svelte";
import "./viewer-registration.css";

const target = document.getElementById("app");
if (!target) {
  throw new Error("#app element not found");
}

const app = mount(Shell, { target });

export default app;

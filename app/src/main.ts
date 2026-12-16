import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import { applyTheme, currentTheme } from "./lib/state.svelte";

applyTheme(currentTheme());

// Disable the native context menu in production builds.
if (!import.meta.env.DEV) document.addEventListener("contextmenu", (e) => e.preventDefault());

export default mount(App, { target: document.getElementById("app")! });

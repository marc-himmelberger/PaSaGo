import { mount } from "svelte";
import "maplibre-gl/dist/maplibre-gl.css";
import App from "./App.svelte";
import Admin from "./Admin.svelte";

// The Platform Admin page is a separate entry at /#admin; participants never see it.
const Root = location.hash === "#admin" ? Admin : App;
mount(Root, { target: document.getElementById("app")! });

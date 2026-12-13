import { mount } from "svelte";
import "maplibre-gl/dist/maplibre-gl.css";
import App from "./App.svelte";
import Admin from "./Admin.svelte";
import Join from "./Join.svelte";

// The Platform Admin page is a separate entry at /#admin; participants never see it.
// A collection's join link is /#join/<token> (PRD FR-8).
const target = document.getElementById("app")!;
const join = location.hash.match(/^#join\/([0-9a-f]+)$/);
if (join) mount(Join, { target, props: { token: join[1] } });
else mount(location.hash === "#admin" ? Admin : App, { target });

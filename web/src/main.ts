import { mount } from "svelte";
import "maplibre-gl/dist/maplibre-gl.css";
import "./app.css";
import App from "./App.svelte";
import Admin from "./Admin.svelte";
import Join from "./Join.svelte";

// The Platform Admin page is a separate entry at /#admin; participants never see it.
// A collection's join link is /#join/<token> (PRD FR-8).
// The demo start page /#demo exists in demo builds only (PRD FR-43).
// The script interface (window.pasagoScript, FR-42) is installed in demo builds only (FR-43).
if (__PASAGO_DEMO__) void import("./demo/scriptInterface").then((m) => m.installScriptInterface());
const target = document.getElementById("app")!;
const join = location.hash.match(/^#join\/([0-9a-f]+)$/);
if (join) mount(Join, { target, props: { token: join[1] } });
else if (__PASAGO_DEMO__ && location.hash === "#demo") {
  void import("./demo/DemoStart.svelte").then(({ default: DemoStart }) => mount(DemoStart, { target }));
} else mount(/^#admin(\/|$)/.test(location.hash) ? Admin : App, { target });

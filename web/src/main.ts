import { mount } from "svelte";
import "maplibre-gl/dist/maplibre-gl.css";
import "./app.css";

// The Platform Admin page is a separate entry at /#admin; participants never see it.
// A collection's join link is /#join/<token> (PRD FR-8).
// The demo start page /#demo exists in demo builds only (PRD FR-43).
// The script interface (window.pasagoScript, FR-42) is installed in demo builds only (FR-43).
if (__PASAGO_DEMO__) void import("./demo/scriptInterface").then((m) => m.installScriptInterface());
const target = document.getElementById("app")!;
const join = location.hash.match(/^#join\/([0-9a-f]+)$/);
// Each page is its own chunk: the join page does not load the admin code (or the QR encoder).
if (join) void import("./Join.svelte").then(({ default: Join }) => mount(Join, { target, props: { token: join[1] } }));
else if (__PASAGO_DEMO__ && /^#demo\/show(\?|$)/.test(location.hash)) {
  void import("./demo/Show.svelte").then(({ default: Show }) => mount(Show, { target }));
} else if (__PASAGO_DEMO__ && /^#demo(\?|$)/.test(location.hash)) {
  void import("./demo/DemoStart.svelte").then(({ default: DemoStart }) => mount(DemoStart, { target }));
} else if (/^#admin(\/|$)/.test(location.hash)) void import("./Admin.svelte").then(({ default: Admin }) => mount(Admin, { target }));
else void import("./App.svelte").then(({ default: App }) => mount(App, { target }));

<script lang="ts">
  // Creates a collection (PRD FR-7): one area layout, one day, one collection point. The day starts as
  // today in Swiss time (from the server), past days are not offered, and the collection point is placed
  // by tapping the map; without a tap it is the middle of the street data.
  import { onMount } from "svelte";
  import maplibregl from "maplibre-gl";
  import Breadcrumb from "./Breadcrumb.svelte";
  import MapFrame from "./MapFrame.svelte";
  import { dayLabel } from "./format";
  import { go, paths } from "./route.svelte";
  import { toast } from "./toast.svelte";
  import type { Api } from "./session.svelte";
  import type { Layout, Municipality } from "./types";

  let { municipality, api }: { municipality: Municipality; api: Api } = $props();

  type LayoutDetail = {
    collection_point: [number, number] | null;
    pieces: { features: { geometry: { coordinates: [number, number][] } }[] };
  };

  let layouts = $state<Layout[]>([]);
  let layoutId = $state("");
  let today = $state("");
  let day = $state("");
  let detail = $state<LayoutDetail | null>(null);
  /** The point the admin tapped; `null`: the default. */
  let tapped = $state<[number, number] | null>(null);
  let busy = $state(false);
  let error = $state("");
  let map: maplibregl.Map | undefined;
  let mapReady = $state(false);
  let marker: maplibregl.Marker | undefined;
  let fittedFor = "";

  const point = $derived(tapped ?? detail?.collection_point ?? null);
  // The server decides (it answers 422 for a past day); this only keeps the form from offering one.
  const isPast = $derived(day !== "" && today !== "" && day < today);
  const canSubmit = $derived(layoutId !== "" && day !== "" && !isPast && !busy);

  async function loadLayouts() {
    const res = await api("GET", `/municipalities/${municipality.id}/layouts`);
    if (res.ok) layouts = await res.json();
    if (layouts.length > 0 && !layoutId) layoutId = String(layouts[layouts.length - 1].id);
    // Names are unique per municipality; list them alphabetically.
    layouts = [...layouts].sort((a, b) => a.name.localeCompare(b.name, "de-CH", { numeric: true, sensitivity: "base" }));
  }

  async function loadToday() {
    const res = await api("GET", "/today");
    if (res.ok) {
      today = (await res.json()).day;
      if (!day) day = today;
    }
  }

  $effect(() => {
    const id = layoutId;
    if (!id) return;
    tapped = null;
    void api("GET", `/layouts/${id}`).then(async (res) => {
      if (res.ok && id === layoutId) detail = await res.json();
    });
  });

  function render() {
    if (!map || !mapReady || !detail) return;
    const source = map.getSource("streets") as maplibregl.GeoJSONSource;
    source.setData({
      type: "FeatureCollection",
      features: detail.pieces.features.map((f) => ({ type: "Feature", properties: {}, geometry: f.geometry })),
    } as never);
    if (fittedFor !== layoutId) {
      fittedFor = layoutId;
      const points = detail.pieces.features.flatMap((f) => f.geometry.coordinates);
      if (points.length > 0) {
        map.fitBounds(
          [
            [Math.min(...points.map((p) => p[0])), Math.min(...points.map((p) => p[1]))],
            [Math.max(...points.map((p) => p[0])), Math.max(...points.map((p) => p[1]))],
          ],
          { padding: 60, animate: false },
        );
      }
    }
    if (point) {
      if (!marker) {
        const el = document.createElement("div");
        el.className = "point-marker";
        el.textContent = "⚑";
        el.setAttribute("aria-label", "Sammelplatz");
        marker = new maplibregl.Marker({ element: el }).setLngLat(point).addTo(map);
      } else marker.setLngLat(point);
    }
  }

  $effect(() => {
    void [detail, point, mapReady];
    render();
  });

  function onMap(m: maplibregl.Map) {
    map = m;
    m.addSource("streets", { type: "geojson", data: { type: "FeatureCollection", features: [] } });
    m.addLayer({
      id: "streets",
      type: "line",
      source: "streets",
      paint: { "line-color": "#5b6773", "line-width": ["interpolate", ["linear"], ["zoom"], 12, 2, 18, 7] },
    });
    m.on("click", (e) => (tapped = [e.lngLat.lng, e.lngLat.lat]));
    mapReady = true;
  }

  async function submit(event: Event) {
    event.preventDefault();
    if (!canSubmit) return;
    busy = true;
    error = "";
    const res = await api("POST", "/collections", {
      layout_id: Number(layoutId),
      day,
      ...(tapped ? { collection_point: tapped } : {}),
    });
    busy = false;
    if (res.ok) {
      const created = await res.json();
      toast.show("Sammlung angelegt. Verteile jetzt den Beitrittslink.");
      return go(paths.collection(created.id));
    }
    const reason = res.status === 422 ? (await res.json().catch(() => ({}))).rejected : "";
    error =
      reason === "day_in_past"
        ? "Dieser Tag liegt in der Vergangenheit. Wähle heute oder einen späteren Tag."
        : "Die Sammlung konnte nicht angelegt werden. Prüfe Gebietsaufteilung und Tag und versuche es noch einmal.";
  }

  onMount(() => {
    void loadLayouts();
    void loadToday();
    return () => marker?.remove();
  });
</script>

<Breadcrumb
  items={[
    { label: "Gemeinden", href: paths.home },
    { label: municipality.name, href: paths.municipality(municipality.id) },
    { label: "Neue Sammlung" },
  ]}
/>

<form class="stack" onsubmit={submit} data-testid="collection-form">
  <h1>Neue Sammlung</h1>

  <section class="card stack">
    <div class="form-row">
      <label class="field">
        <span>Gebietsaufteilung</span>
        <select bind:value={layoutId} data-testid="collection-layout">
          {#each layouts as l (l.id)}<option value={String(l.id)}>{l.name}</option>{/each}
        </select>
      </label>
      <label class="field">
        <span>Tag</span>
        <input type="date" lang="de-CH" bind:value={day} min={today || undefined} data-testid="collection-day" />
      </label>
    </div>
    {#if day && !isPast}
      <p class="hint" data-testid="collection-summary">
        Sammlung am {dayLabel(day)}{#each layouts.filter((l) => String(l.id) === layoutId) as l (l.id)} mit «{l.name}» (Strassendaten-Version {l.version.number}, {l.areas.length} Gebiete){/each}
      </p>
    {/if}
    {#if isPast}
      <p class="notice warn" role="alert" data-testid="past-warning">
        Dieser Tag liegt in der Vergangenheit. Die Sammlung wäre sofort geschlossen. Wähle heute oder einen späteren Tag.
      </p>
    {/if}
  </section>

  <section class="card stack">
    <div>
      <h2>Sammelplatz</h2>
      <p class="muted">Tippe auf die Karte, dorthin wo die Bündel abgeladen werden. Ohne Tippen gilt die Mitte der Strassendaten.</p>
    </div>
    <div class="pickmap">
      <MapFrame
        onmap={onMap}
        canvasProps={{
          "data-testid": "point-map",
          "data-ready": mapReady && detail !== null,
          "data-point": point ? `${point[0].toFixed(6)},${point[1].toFixed(6)}` : "",
          "data-tapped": tapped !== null,
        }}
      />
    </div>
    <p class="small muted" data-testid="point-text">
      {#if !point}Lädt …{:else if tapped}Sammelplatz gesetzt: {tapped[1].toFixed(5)}, {tapped[0].toFixed(5)}{:else}Standard: Mitte der Strassendaten ({point[1].toFixed(5)}, {point[0].toFixed(5)}){/if}
    </p>
  </section>

  {#if error}<p class="notice error" role="alert" data-testid="collection-message">{error}</p>{:else}<p class="sr-only" data-testid="collection-message"></p>{/if}

  <div class="row">
    <button type="submit" class="btn primary" disabled={!canSubmit} data-testid="create-collection">Sammlung anlegen</button>
    <a class="btn" href={paths.municipality(municipality.id)}>Abbrechen</a>
  </div>
</form>

<style>
  .pickmap {
    height: min(26rem, 55dvh);
    display: flex;
    flex-direction: column;
  }
  .pickmap :global(.mapframe) {
    flex: 1;
  }
</style>

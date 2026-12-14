<script lang="ts">
  // Platform Admin (PRD FR-6), reachable at /#admin. All setup functions go through /api/admin,
  // which the server protects with the admin password. Structure:
  // Gemeinden > Gemeinde (Strassendaten, Gebietsaufteilungen, Sammlungen) > Editor / Übersicht; GPS-Diagnose.
  import { onMount } from "svelte";
  import "./admin/admin.css";
  import Breadcrumb from "./admin/Breadcrumb.svelte";
  import CollectionNew from "./admin/CollectionNew.svelte";
  import CollectionOverview from "./admin/CollectionOverview.svelte";
  import Login from "./admin/Login.svelte";
  import Municipalities from "./admin/Municipalities.svelte";
  import MunicipalityPage from "./admin/MunicipalityPage.svelte";
  import Toast from "./admin/Toast.svelte";
  import { paths, router } from "./admin/route.svelte";
  import { session } from "./admin/session.svelte";
  import type { Municipality } from "./admin/types";
  import Diagnostics from "./Diagnostics.svelte";
  import LayoutEditor from "./LayoutEditor.svelte";

  let municipalities = $state<Municipality[]>([]);
  let loaded = $state(false);

  async function refresh() {
    const res = await session.api("GET", "/municipalities");
    if (res.ok) {
      municipalities = await res.json();
      loaded = true;
    }
  }

  const route = $derived(router.current);
  const municipalityOf = (id: number) => municipalities.find((m) => m.id === id);

  $effect(() => {
    if (session.loggedIn) void refresh();
  });

  onMount(() => {
    if (session.password) void session.login(session.password);
    document.documentElement.lang = "de-CH";
  });
</script>

<div class="adm">
  {#if !session.loggedIn}
    {#if !session.checking}<Login />{/if}
  {:else}
    <header class="topbar">
      <a class="brand" href={paths.home}>PaSaGo<small>Plattform-Admin</small></a>
      <a class="btn ghost" href={paths.home} aria-current={route.page === "municipalities" ? "page" : undefined}>Gemeinden</a>
      <a
        class="btn ghost"
        href={paths.diagnostics}
        data-testid="open-diagnostics"
        aria-current={route.page === "diagnostics" ? "page" : undefined}>GPS-Diagnose</a
      >
      <button type="button" class="btn ghost" data-testid="logout" onclick={() => session.logout()}>Abmelden</button>
    </header>

    {#if route.page === "layout"}
      {#key route.layoutId}
        <LayoutEditor
          layoutId={route.layoutId}
          municipalityId={route.municipalityId}
          municipalityName={municipalityOf(route.municipalityId)?.name ?? "Gemeinde"}
          api={session.api}
        />
      {/key}
    {:else}
      <main class="page">
        {#if route.page === "municipalities"}
          <Municipalities {municipalities} {loaded} {refresh} api={session.api} />
        {:else if route.page === "municipality"}
          {@const m = municipalityOf(route.id)}
          {#if m}
            <MunicipalityPage municipality={m} {refresh} api={session.api} />
          {:else if loaded}
            <Breadcrumb items={[{ label: "Gemeinden", href: paths.home }, { label: "Unbekannte Gemeinde" }]} />
            <p class="notice warn">Diese Gemeinde gibt es nicht (mehr). <a href={paths.home}>Zurück zu den Gemeinden</a></p>
          {/if}
        {:else if route.page === "new-collection"}
          {@const m = municipalityOf(route.municipalityId)}
          {#if m}<CollectionNew municipality={m} api={session.api} />{/if}
        {:else if route.page === "collection"}
          {#key route.id}
            <CollectionOverview id={route.id} api={session.api} />
          {/key}
        {:else if route.page === "diagnostics"}
          <Breadcrumb items={[{ label: "Gemeinden", href: paths.home }, { label: "GPS-Diagnose" }]} />
          <Diagnostics />
        {/if}
      </main>
    {/if}
  {/if}
  {#if session.loggedIn}<Toast />{/if}
</div>

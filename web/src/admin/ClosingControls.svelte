<script lang="ts">
  // When a collection closes (PRD FR-9): by itself at the end of its day, or when the Platform Admin
  // says so, now, at the end of another day, or never earlier than wanted. Closed collections stay
  // readable; nothing is deleted. The server decides what is open or closed; this only sends the wish.
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { dateTime } from "./format";
  import { toast } from "./toast.svelte";
  import type { Api } from "./session.svelte";
  import type { Collection } from "./types";

  let {
    collection,
    today,
    api,
    onchange,
  }: { collection: Collection; today: string; api: Api; onchange: (c: Collection) => void } = $props();

  let confirming = $state(false);
  // Each collection has its own date, so two collections never share one.
  let untilDay = $state("");
  // Never a day that is over: the collection's own day while it is not over, else the admin must pick one.
  const ownDay = $derived(collection.day >= today ? collection.day : "");
  const until = $derived(untilDay || (collection.closed ? ownDay : collection.day > today ? collection.day : today));
  const dayIsOver = $derived(until !== "" && until < today);

  async function send(method: string, path: string, body: unknown, failure: string, success: string) {
    const res = await api(method, path, body);
    if (res.status === 400 && (await res.text()).includes("already over")) {
      return toast.show("Dieser Tag ist schon vorbei. Wähle einen Tag, der noch nicht vorbei ist.", true);
    }
    if (!res.ok) return toast.show(failure, true);
    onchange(await res.json());
    toast.show(success);
  }

  const closeNow = () => {
    confirming = false;
    return send(
      "POST",
      `/collections/${collection.id}/close`,
      undefined,
      "Die Sammlung konnte nicht beendet werden. Versuche es noch einmal.",
      "Sammlung beendet",
    );
  };

  const closeAtEndOf = (day: string | null, success: string) =>
    send(
      "PUT",
      `/collections/${collection.id}/closing`,
      { until_day: day },
      "Der Zeitpunkt konnte nicht gesetzt werden. Prüfe das Datum und versuche es noch einmal.",
      success,
    );
</script>

<div class="stack" data-testid="closing">
  <p data-testid="closing-text">
    {#if collection.closed}
      <strong>Geschlossen</strong> seit {collection.closes_at === null ? "–" : dateTime(collection.closes_at)}. Die Teilnehmer können nichts mehr ändern, alle Daten bleiben sichtbar.
    {:else}
      <strong>Offen.</strong> Schliesst {collection.closing_set_by_admin ? "wie von dir festgelegt" : "automatisch"} am {collection.closes_at === null ? "–" : dateTime(collection.closes_at)}.
    {/if}
  </p>

  {#if !collection.closed}
    <div>
      <button type="button" class="btn danger" data-testid="close-now" onclick={() => (confirming = true)}>Jetzt beenden</button>
    </div>
  {/if}

  <div class="form-row">
    <label class="field">
      <span>{collection.closed ? "Wieder öffnen bis zum Ende von" : "Beenden am Ende von"}</span>
      <input type="date" lang="de-CH" min={today} value={until} oninput={(e) => (untilDay = e.currentTarget.value)} data-testid="closing-day" />
    </label>
    {#if collection.closed}
      <button
        type="button"
        class="btn primary"
        data-testid="reopen"
        disabled={until === "" || dayIsOver}
        onclick={() => closeAtEndOf(until, "Sammlung wieder geöffnet")}>Wieder öffnen</button
      >
    {:else}
      <button
        type="button"
        class="btn"
        data-testid="close-at-day"
        onclick={() => closeAtEndOf(until, "Schliessung gesetzt")}>Am Tagesende beenden</button
      >
    {/if}
  </div>

  {#if collection.closed && until === ""}
    <p class="hint" data-testid="reopen-hint">Der Tag dieser Sammlung ist vorbei. Wähle, bis zum Ende welches Tages sie wieder offen sein soll.</p>
  {/if}

  {#if collection.closing_set_by_admin}
    <div>
      <button type="button" class="btn ghost" data-testid="close-default" onclick={() => closeAtEndOf(null, "Schliessung auf das Tagesende der Sammlung zurückgesetzt")}>
        Zurück zum Tagesende der Sammlung
      </button>
    </div>
  {/if}
</div>

<ConfirmDialog
  open={confirming}
  title="Sammlung jetzt beenden?"
  text="Die Teilnehmer sehen danach nur noch die Karte und können nichts mehr markieren. Du kannst die Sammlung später wieder öffnen."
  confirmLabel="Jetzt beenden"
  danger
  onconfirm={closeNow}
  oncancel={() => (confirming = false)}
/>

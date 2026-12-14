<script lang="ts">
  import { session } from "./session.svelte";

  let password = $state("");
  let busy = $state(false);

  async function submit(event: Event) {
    event.preventDefault();
    busy = true;
    await session.login(password);
    busy = false;
  }
</script>

<div class="login">
  <form class="card stack" onsubmit={submit}>
    <div>
      <h1>PaSaGo</h1>
      <p class="muted">Plattform-Admin</p>
    </div>
    {#if session.notice}
      <p class="notice {session.notice === 'Falsches Passwort' ? 'error' : 'warn'}" role="alert" data-testid="message">
        {session.notice}
      </p>
    {/if}
    <label class="field">
      <span>Passwort</span>
      <input
        type="password"
        bind:value={password}
        data-testid="password"
        autocomplete="current-password"
        aria-describedby="login-hint"
      />
      <span class="hint" id="login-hint">Das Passwort hat dir die Person gegeben, die PaSaGo betreibt.</span>
    </label>
    <button type="submit" class="btn primary" disabled={busy || !password}>Anmelden</button>
  </form>
</div>

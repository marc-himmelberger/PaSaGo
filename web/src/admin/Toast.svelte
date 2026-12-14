<script lang="ts">
  import { toast } from "./toast.svelte";
</script>

<div class="toast" class:error={toast.error} role={toast.error ? "alert" : "status"} aria-live="polite" data-testid="message">{toast.text}</div>

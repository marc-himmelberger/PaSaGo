<script lang="ts">
  // Where the Platform Admin is: Gemeinden > Gemeinde > ... The last item is the current page.
  let { items }: { items: { label: string; href?: string }[] } = $props();
</script>

<nav class="crumbs" aria-label="Pfad">
  <ol>
    {#each items as item, i (i)}
      <li>
        {#if item.href && i < items.length - 1}
          <a href={item.href}>{item.label}</a>
        {:else}
          <span aria-current="page">{item.label}</span>
        {/if}
      </li>
    {/each}
  </ol>
</nav>

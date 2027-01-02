<svelte:options runes={true} />

<script lang="ts">
  import Items from "./items/Items.svelte";
  import { usePanel } from "./context.ts";

  const panel = usePanel();
</script>

{#if panel.searchEmpty}
  <p class="hint searchEmpty">No settings match “{panel.search.trim()}”.</p>
{/if}
{#each panel.tabs as tab}
  <section
    class={[
      "settings-tab-pane",
      "tab-pane",
      panel.tabActive(tab.id) && "active",
    ]}
    data-tab={tab.id}
  >
    <Items items={tab.items} tab={tab.id} />
  </section>
{/each}

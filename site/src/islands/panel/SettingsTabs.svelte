<svelte:options runes={true} />

<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { usePanel } from "./context.ts";

  const panel = usePanel();
</script>

<nav class="tab-buttons">
  {#each panel.tabs as tab}
    <button
      class={[
        "settings-tab-button",
        "tab-button",
        panel.tabActive(tab.id) && "active",
      ]}
      data-tab={tab.id}
      hidden={panel.tabHidden(tab)}
      bind:this={panel.tabButtons[tab.id]}
      onclick={() => panel.selectTab(tab.id)}
    >
      <Icon name={tab.icon} /><span>{tab.label}</span>
    </button>
  {/each}
</nav>

<svelte:options runes={true} />

<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { usePanel } from "./context.ts";

  const panel = usePanel();
</script>

<div class="tabColumn">
  <div class="settingsSearch">
    <svg
      class="searchIcon"
      viewBox="0 0 24 24"
      width="14"
      height="14"
      fill="none"
      stroke="currentColor"
      stroke-width="2.4"
      stroke-linecap="round"
      aria-hidden="true"
    >
      <circle cx="10.5" cy="10.5" r="6.5" /><path d="m20 20-4.8-4.8" />
    </svg>
    <input
      id="settingsSearch"
      type="text"
      placeholder="Search"
      aria-label="Search settings"
      autocomplete="off"
      spellcheck="false"
      enterkeyhint="search"
      value={panel.search}
      oninput={(event) => panel.setSearch(event.currentTarget.value)}
      onkeydown={(event) => panel.searchKey(event)}
    />
    {#if panel.search}
      <button
        type="button"
        class="searchClear"
        aria-label="Clear the search"
        title="Clear the search"
        onclick={() => panel.setSearch("")}
      >
        <Icon name="xmark" />
      </button>
    {/if}
  </div>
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
</div>

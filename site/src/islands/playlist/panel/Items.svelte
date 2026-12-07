<script lang="ts">
  import ItemRow from "./ItemRow.svelte";
  import type { PlaylistPanel } from "./playlist-panel.svelte.ts";

  interface Props {
    panel: PlaylistPanel;
  }

  let { panel }: Props = $props();
</script>

{#each panel.rows as row (row.id)}<ItemRow
    {row}
    {panel}
  />{/each}{#if panel.more}<button
    class="playlistMore"
    onclick={() => panel.showMore()}
  >
    {`Show more (${panel.more.left} left)`}
  </button>{/if}

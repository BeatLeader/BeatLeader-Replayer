<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { PlaylistPanel } from "./playlist-panel.svelte.ts";

  interface Props {
    panel: PlaylistPanel;
  }

  let { panel }: Props = $props();
</script>

{#if panel.header}<Icon
    name={panel.header.visibility.icon}
  />{` ${panel.header.visibility.label}`}{/if}

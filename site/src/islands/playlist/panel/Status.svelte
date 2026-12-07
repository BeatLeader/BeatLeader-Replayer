<script lang="ts">
  import type { PlaylistPanel } from "./playlist-panel.svelte.ts";

  interface Props {
    panel: PlaylistPanel;
  }

  let { panel }: Props = $props();
</script>

{panel.status.text}{#if panel.status.link}{" "}<a
    href={panel.status.link.href}
    target="_blank"
  >
    {panel.status.link.text}
  </a>{/if}

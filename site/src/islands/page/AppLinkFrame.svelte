<script lang="ts">
  import type { PageView } from "./page-view.svelte.ts";

  interface Props {
    view: PageView;
  }

  let { view }: Props = $props();
</script>

<iframe
  id="appLinkFrame"
  title="Open in the app"
  style="display: none"
  bind:this={view.appFrame}
></iframe>

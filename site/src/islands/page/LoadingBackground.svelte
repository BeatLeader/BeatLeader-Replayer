<script lang="ts">
  import type { LoadingBackground } from "./loading-background.svelte.ts";

  interface Props {
    background: LoadingBackground;
  }

  let { background }: Props = $props();
</script>

<div id="loadBg" class={{ on: background.on }} aria-hidden="true">
  {#each background.layers as layer}
    <img
      alt=""
      src={layer.src}
      data-env={layer.env}
      class={{ shown: layer.shown }}
    />
  {/each}
</div>

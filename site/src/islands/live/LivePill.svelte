<script lang="ts">
  import type { LiveUi } from "./live-ui.svelte.ts";

  interface Props {
    ui: LiveUi;
    goLive: () => void;
  }

  let { ui, goLive }: Props = $props();
</script>

<button
  type="button"
  id="liveButton"
  class="barButton pill liveButton"
  data-state={ui.pill?.state}
  title={ui.pill?.title}
  onclick={goLive}
>
  <span class="liveDot"></span><span class="liveText">
    {ui.pill ? ui.pill.text : "LIVE"}
  </span>{#if ui.pill?.status}<span class="liveSub">
      {ui.pill.status}
    </span>{/if}{#if ui.pill && ui.pill.viewers !== null}<span
      class="liveViewers"
      title="Watching now"
    >
      {ui.pill.viewers}
    </span>{/if}
</button>

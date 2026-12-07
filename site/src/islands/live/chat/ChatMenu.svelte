<script lang="ts">
  import type { ChatPanel } from "./chat-panel.svelte.ts";

  interface Props {
    panel: ChatPanel;
  }

  // A name's, a message's, a request's or the quiz's reveal menu; a click elsewhere closes it.
  let { panel }: Props = $props();
</script>

<div
  class="lcMenu glass"
  hidden={!panel.menu}
  style:left={panel.menu ? `${panel.menu.left}px` : null}
  style:top={panel.menu ? `${panel.menu.top}px` : null}
  bind:this={panel.menuEl}
>
  {#if panel.menu}
    <div class="lcMenuHead">{panel.menu.head}</div>
    {#each panel.menu.items as item, k (k)}
      <button
        type="button"
        class={item.warn ? "lcMenuItem warn" : "lcMenuItem"}
        onclick={() => panel.pick(item)}
      >
        {item.label}
      </button>
    {/each}
  {/if}
</div>

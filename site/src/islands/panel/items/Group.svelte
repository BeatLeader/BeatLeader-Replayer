<script lang="ts">
  import Items from "./Items.svelte";
  import type { Group } from "../panel.ts";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Group;
    tab: string;
  }

  let { item, tab }: Props = $props();

  const panel = usePanel();
  const view = $derived(panel.group(item, tab));
</script>

<!-- an empty one stays empty: a page script fills it -->
{#if item.items.length}
  <div
    id={view.id}
    class={view.class}
    data-sub={view.sub}
    hidden={view.hidden}
    style={view.style}
  >
    <Items items={item.items} {tab} />
  </div>
{:else}
  <div
    id={view.id}
    class={view.class}
    data-sub={view.sub}
    hidden={view.hidden}
    style={view.style}
  ></div>
{/if}

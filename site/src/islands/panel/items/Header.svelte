<script lang="ts">
  import type { Header } from "../panel.ts";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Header;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  const resettable = $derived(panel.resets.sectionControls(item).length > 0);
</script>

<h3
  id={item.id}
  data-camera={item.camera}
  class={resettable && panel.resets.sectionChanged(item)
    ? "changed"
    : undefined}
>
  {item.header}{#if resettable}<button
      type="button"
      class="sectionReset"
      title={`Reset "${item.header}" to its defaults`}
      onclick={() => panel.resets.resetSection(item)}
    >
      Reset
    </button>{/if}
</h3>

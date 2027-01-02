<script lang="ts">
  import type { Header } from "../panel.ts";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Header;
    tab: string;
  }

  let { item, tab }: Props = $props();

  const panel = usePanel();
  const resettable = $derived(
    panel.resets.sectionControls(item).length > 0 && !panel.searchFilters(tab),
  );
  const className = $derived(
    [
      item.class,
      resettable && panel.resets.sectionChanged(item) && "changed",
      panel.searchFirst(item) && "searchFirst",
    ]
      .filter(Boolean)
      .join(" ") || undefined,
  );
</script>

<h3
  id={item.id}
  data-camera={item.camera}
  class={className}
  hidden={panel.searchHides(item)}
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

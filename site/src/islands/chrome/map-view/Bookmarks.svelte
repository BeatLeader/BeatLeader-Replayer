<script lang="ts">
  import { onMount } from "svelte";
  import type { Bookmarks } from "./bookmarks.svelte.ts";

  interface Props {
    bookmarks: Bookmarks;
    timeline: HTMLElement | null;
  }

  let { bookmarks, timeline }: Props = $props();

  onMount(() => {
    if (!timeline) return;
    const observer = new ResizeObserver(() => bookmarks.layout());
    observer.observe(timeline);
    return () => observer.disconnect();
  });

  // not the timeline's own seek at the pointer
  function press(event: PointerEvent, item: (typeof bookmarks.items)[number]) {
    event.stopPropagation();
    event.preventDefault();
    bookmarks.seek(item);
  }
</script>

<!-- beside the timeline, not in it: hovering a name does not raise the graph from under it -->
<div id="bookmarks" class="bookmarks" hidden={!bookmarks.on}>
  {#each bookmarks.items as item, i (item.bookmark)}
    <button
      type="button"
      tabindex="-1"
      class={["bookmark", item.look.dark && "dark"]}
      data-i={i}
      data-row={item.laid ? String(item.row) : undefined}
      style:--bm={item.look.background}
      style:left={item.laid ? item.x.toFixed(1) + "px" : undefined}
      title={item.title}
      onpointerdown={(event) => press(event, item)}
    >
      <span class="bookmarkTick"></span><span
        class="bookmarkName"
        style:left={item.laid ? item.nameLeft.toFixed(1) + "px" : undefined}
        style:width={item.laid ? item.nameWidth + "px" : undefined}
      >
        {item.bookmark.name || ""}
      </span>
    </button>
  {/each}
</div>

<script lang="ts">
  import { untrack } from "svelte";
  import type { Overlay } from "./overlay.svelte.ts";

  interface Props {
    overlay: Overlay;
  }

  let { overlay }: Props = $props();

  // a patch fades in as it comes, unless its region moves (its glass carries the element's own opacity then)
  function fadeIn(node: HTMLElement, opacity: number | null) {
    const root = document.documentElement.classList;
    if (opacity === null && node.animate && !root.contains("motion-none")) {
      node.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: root.contains("motion-soft") ? 150 : 200,
        easing: "cubic-bezier(0.2, 0.8, 0.2, 1)",
      });
    }
  }
</script>

<!-- the overlay's blur under the glass regions over its mini view (a glass host's own blur is hidden there) -->
<div id="glassPatches" aria-hidden="true">
  {#each overlay.patches as patch (patch.id)}<div
      style:left="{patch.x}px"
      style:top="{patch.y}px"
      style:width="{patch.w}px"
      style:height="{patch.h}px"
      style:border-radius={patch.radius}
      style:opacity={patch.opacity === null ? undefined : String(patch.opacity)}
      style:backdrop-filter={patch.filter}
      style:-webkit-backdrop-filter={patch.filter}
      {@attach (node) =>
        fadeIn(
          node,
          untrack(() => patch.opacity),
        )}
    ></div>{/each}
</div>

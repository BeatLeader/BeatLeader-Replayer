<script lang="ts">
  import { on } from "svelte/events";
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import { RESIZE_DIRECTIONS } from "./mini-view.ts";
  import type { Overlay } from "./overlay.svelte.ts";

  interface Props {
    overlay: Overlay;
    icons: IconPaths;
  }

  let { overlay, icons }: Props = $props();

  setIcons(() => icons);

  // not the stage's click (a user gesture) and double click (expand)
  function contained(node: HTMLElement) {
    const stop = (event: Event) => event.stopPropagation();
    const offs = [on(node, "click", stop), on(node, "dblclick", stop)];
    return () => offs.forEach((off) => off());
  }

  $effect(() => {
    const stage = document.getElementById("stage")!;
    stage.classList.toggle("touched", overlay.touched);
  });
</script>

<!-- the overlay's mini view: its drag handle and expand button, its resize zones (ui.css shows them collapsed) -->
<div id="miniChrome" aria-hidden="true">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    id="miniDrag"
    title="Drag to move"
    onpointerdown={(event) => overlay.dragStart(event)}
    onpointermove={(event) => overlay.dragMove(event)}
    onpointerup={(event) => overlay.dragEnd(event)}
    onpointercancel={(event) => overlay.dragEnd(event)}
  >
    <span class="grip"></span>
  </div>
  <button
    id="miniExpand"
    class="miniButton"
    title="Expand the player"
    onclick={(event) => {
      event.stopPropagation();
      overlay.expand();
    }}
  >
    <Icon name="maximize" />
  </button>
</div>
<div
  id="miniResize"
  aria-hidden="true"
  data-grip={overlay.grip}
  {@attach contained}
>
  {#each RESIZE_DIRECTIONS as direction (direction)}<!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      data-dir={direction}
      title="Drag to resize"
      onpointerdown={(event) => overlay.resizeStart(event, direction)}
      onpointermove={(event) => overlay.resizeMove(event)}
      onpointerup={(event) => overlay.resizeEnd(event)}
      onpointercancel={(event) => overlay.resizeEnd(event)}
    ></div>{/each}
</div>

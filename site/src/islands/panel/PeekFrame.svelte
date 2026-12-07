<script lang="ts">
  import type { CameraPeek } from "./camera-peek.svelte.ts";

  interface Props {
    peek: CameraPeek;
  }

  let { peek }: Props = $props();

  const style = $derived.by(() => {
    const rect = peek.frame;
    return rect
      ? `left: ${rect.left}px; top: ${rect.top}px; width: ${rect.width}px; height: ${rect.height}px`
      : undefined;
  });
</script>

<!-- the side view a camera setting changes, outlined -->
<div id="peekFrame" class={{ shown: !!peek.frame }} {style}></div>

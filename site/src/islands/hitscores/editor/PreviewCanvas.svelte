<script lang="ts">
  import type { PreviewAssets } from "./render2d.ts";
  import { DPR, previewAssets } from "./session.svelte.ts";

  interface Props {
    width: number;
    height: number;
    class: string;
    draw: (canvas: HTMLCanvasElement, assets: PreviewAssets) => void;
  }

  // width, height: CSS pixels (the canvas has the device's); draw: again whenever what it reads changes
  let { width, height, class: className, draw }: Props = $props();

  let canvas = $state<HTMLCanvasElement>();

  $effect(() => {
    const assets = previewAssets();
    if (canvas && assets) draw(canvas, assets);
  });
</script>

<canvas
  bind:this={canvas}
  width={String(width * DPR)}
  height={String(height * DPR)}
  class={className}
></canvas>

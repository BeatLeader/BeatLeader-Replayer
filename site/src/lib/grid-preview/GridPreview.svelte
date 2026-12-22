<script lang="ts">
  import { onDestroy } from "svelte";
  import { canvasPixelRect, type TimelinePreviewTarget } from "./viewport.ts";

  interface Props {
    target: TimelinePreviewTarget | null;
    time: number | null;
    active?: boolean;
    /** Optional horizontal anchor key so position changes re-sync the GPU rect. */
    anchor?: number;
    /** Metres per beat override; 0/omitted uses accurate (njs * spb). */
    beatLength?: number;
    width?: number;
    height?: number;
  }

  let {
    target,
    time,
    active = true,
    anchor = 0,
    beatLength = 0,
    width = 216,
    height = 136,
  }: Props = $props();

  let box: HTMLDivElement | undefined;

  $effect(() => {
    void anchor;
    if (!target || !active || time === null || !box) {
      target?.clearTimelinePreview();
      return;
    }
    const rect = canvasPixelRect(box);
    if (!rect) {
      target.clearTimelinePreview();
      return;
    }
    target.setTimelinePreview(
      time,
      rect[0],
      rect[1],
      rect[2],
      rect[3],
      beatLength,
    );
  });

  onDestroy(() => {
    target?.clearTimelinePreview();
  });
</script>

<div
  bind:this={box}
  class="grid-preview-viewport"
  style:width={`${width}px`}
  style:height={`${height}px`}
></div>

<style>
  .grid-preview-viewport {
    display: block;
    background: transparent;
    pointer-events: none;
  }
</style>

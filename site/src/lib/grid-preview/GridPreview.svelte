<script lang="ts">
  import { onDestroy } from "svelte";
  import {
    ACCURATE_LANE,
    canvasPixelRect,
    type PreviewLane,
    type TimelinePreviewTarget,
  } from "./viewport.ts";

  interface Props {
    target: TimelinePreviewTarget | null;
    time: number | null;
    active?: boolean;
    /** Optional horizontal anchor key so position changes re-sync the GPU rect. */
    anchor?: number;
    lane?: PreviewLane;
    resolution?: number;
    width?: number;
    height?: number;
  }

  let {
    target,
    time,
    active = true,
    anchor = 0,
    lane = ACCURATE_LANE,
    resolution = 1,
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
      lane,
      resolution,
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

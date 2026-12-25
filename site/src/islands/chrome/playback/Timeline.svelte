<script lang="ts">
  import { onMount } from "svelte";
  import { on } from "svelte/events";
  import type { Timeline } from "./timeline.svelte.ts";
  import GridPreview from "../../../lib/grid-preview/GridPreview.svelte";

  interface Props {
    timeline: Timeline;
  }

  let { timeline }: Props = $props();

  let element: HTMLElement;
  let graph: HTMLElement;
  let label: HTMLElement;
  let base: HTMLCanvasElement;
  let played: HTMLCanvasElement;
  let overlay: HTMLCanvasElement;
  let markers: HTMLCanvasElement;

  onMount(() =>
    timeline.attach({
      timeline: element,
      graph,
      label,
      base,
      played,
      overlay,
      markers,
    }),
  );

  const percent = $derived(timeline.percent + "%");
  const hover = $derived(timeline.label);
  const showPreview = $derived(
    !!timeline.previewTarget && timeline.previewShown,
  );
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  id="timeline"
  aria-label="Seek"
  class:active={timeline.active}
  style:--track-w={timeline.trackWidth ? timeline.trackWidth + "px" : undefined}
  bind:this={element}
  onpointerdown={(event) => timeline.pointerDown(event)}
  onpointermove={(event) => timeline.pointerMove(event)}
  onpointerup={(event) => timeline.pointerUp(event)}
  onpointercancel={(event) => timeline.pointerUp(event)}
  onmouseleave={() => timeline.mouseLeave()}
  {@attach (node) =>
    on(node, "wheel", (event) => timeline.wheel(event), { passive: false })}
>
  <div id="timelineGraph" bind:this={graph}>
    <canvas id="timelineCanvas" bind:this={base}></canvas>
    <div id="timelinePlayedClip" style:width={percent}>
      <canvas id="timelinePlayedCanvas" bind:this={played}></canvas>
    </div>
    <canvas id="timelineOverlay" bind:this={overlay}></canvas>
  </div>
  <div id="timelineTrack" title={timeline.bufferedTitle || undefined}>
    <div
      id="timelineBuffered"
      class:done={timeline.bufferedDone}
      style:width={timeline.bufferedWidth || undefined}
    ></div>
    <div id="playhead" style:width={percent}></div>
  </div>
  <div id="timelineKnob" style:left={percent}></div>
  <canvas id="timelineMarkers" bind:this={markers}></canvas>
  <div
    id="timelineHover"
    class:timelineHoverActive={timeline.labelActive}
    class:timelineHoverHasPreview={showPreview}
    style:left={hover ? timeline.labelLeft + "px" : undefined}
    bind:this={label}
  >
    {#if showPreview}
      <div class="timelineHoverPreview">
        <GridPreview
          target={timeline.previewTarget}
          time={timeline.hoverTime}
          active={timeline.labelActive}
          anchor={timeline.labelLeft}
          lane={timeline.previewLane}
          resolution={timeline.previewResolution}
          width={216}
          height={136}
        />
      </div>
    {/if}
    {#if hover}<p class="timelineHoverText"><b>{hover.time}</b>{#if hover.beat}{"  "}<span class="dim">
          beat {hover.beat}
        </span>{/if}{#if hover.noteBeat}{"  "}<span class="dim">
          beat {hover.noteBeat}
        </span>{/if}{#if hover.noteAccuracy}{"  "}{hover.noteAccuracy}%{/if}{#each hover.markers as marker, i (i)}{"\n"}{marker}{/each}{#if hover.extra}{"\n"}{@html hover.extra}{/if}</p>{/if}
  </div>
</div>

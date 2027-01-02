<script lang="ts">
  import { cutTime, flagged, type Cut } from "../../app/anticheat/cuts.ts";
  import CutGlyph from "./CutGlyph.svelte";
  import { clock, gapText } from "./format.ts";
  import type { InspectTool } from "./inspect.svelte.ts";

  interface Props {
    tool: InspectTool;
  }

  let { tool }: Props = $props();

  const ROW = 30;
  const EXTRA = 6;

  let scroller = $state<HTMLElement>();
  let scrolled = $state(0);
  let height = $state(300);

  const first = $derived(Math.max(0, Math.floor(scrolled / ROW) - EXTRA));
  const rows = $derived(
    tool.cuts.slice(first, first + Math.ceil(height / ROW) + 2 * EXTRA),
  );
  const pickedAt = $derived(
    tool.picked
      ? tool.cuts.findIndex((cut) => cut.event === tool.picked!.event)
      : -1,
  );

  // the picked cut's row comes into view, wherever it was picked
  $effect(() => {
    if (pickedAt < 0 || !scroller) return;
    const top = pickedAt * ROW;
    if (top < scroller.scrollTop || top + ROW > scroller.scrollTop + height)
      scroller.scrollTop = top - height / 2 + ROW;
  });

  function tone(cut: Cut): "bad" | "warn" | "" {
    if (flagged(cut)) return "bad";
    return cut.kind === "good" && !cut.flags.length ? "" : "warn";
  }
</script>

<div
  class="inspectList"
  bind:this={scroller}
  bind:clientHeight={height}
  onscroll={() => (scrolled = scroller!.scrollTop)}
>
  <div style:height="{tool.cuts.length * ROW}px">
    <div style:transform="translateY({first * ROW}px)">
      {#each rows as cut (cut.event)}
        <button
          type="button"
          class={[
            "inspectRow",
            tone(cut),
            tool.picked?.event === cut.event && "active",
          ]}
          aria-pressed={tool.picked?.event === cut.event}
          onclick={() =>
            tool.pick(tool.picked?.event === cut.event ? null : cut)}
        >
          <CutGlyph {cut} />
          <span class="inspectTime">{clock(cutTime(cut))}</span>
          <span class="inspectGap">{gapText(cut)}</span>
          {#if cut.blade?.direction != null}<span class="inspectAngle">
              {Math.abs(cut.blade.direction).toFixed(0)}°
            </span>{/if}
        </button>
      {/each}
    </div>
  </div>
  {#if !tool.cuts.length}<p class="inspectEmpty">No such cuts</p>{/if}
</div>

<script lang="ts">
  import TypedValue from "../items/TypedValue.svelte";
  import { usePanel } from "../context.ts";

  const panel = usePanel();
  // src/app/cinema/cinema.ts's, once the island is in
  const cinema = $derived(panel.mounted ? (panel.views.cinema ?? null) : null);

  const STEPS: [number, string, string][] = [
    [-1000, "−1 s", "Starts the video later (-1000 ms)"],
    [-100, "−100", "Starts the video later (-100 ms)"],
    [-20, "−20", "Starts the video later (-20 ms)"],
    [0, "Reset", "The map's own offset"],
    [20, "+20", "Starts the video earlier (+20 ms)"],
    [100, "+100", "Starts the video earlier (+100 ms)"],
    [1000, "+1 s", "Starts the video earlier (+1000 ms)"],
  ];
</script>

<div
  class="row cinemaOffsetRow"
  title="Shift this map's video: + starts it earlier, - later."
>
  <span class="rowLabel">Video offset</span>
  <span id="cinemaOffsetNote" class="rowValue">{cinema?.view.offsetNote}</span>
  <TypedValue
    id="cinemaOffsetTyped"
    label="Video offset"
    value={String(cinema?.view.offsetMs ?? 0)}
    unit=" ms"
    step={1}
    enter={(ms) => cinema?.setTotalOffset(ms)}
  />
</div>
<div class="segmented cinemaOffset" role="group" aria-label="Video offset">
  {#each STEPS as [delta, text, title] (delta)}
    <button
      type="button"
      data-offset={delta}
      {title}
      onclick={() => cinema?.adjustOffset(delta)}
    >
      {text}
    </button>
  {/each}
</div>

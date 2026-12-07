<script lang="ts">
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
  <output id="cinemaOffsetValue" class="rowValue">
    {cinema?.view.offset ?? "0 ms"}
  </output>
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

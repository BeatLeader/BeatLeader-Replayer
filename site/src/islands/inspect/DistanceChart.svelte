<script lang="ts">
  import { clock, millimetres } from "./format.ts";

  interface Props {
    // [seconds, left, right, head] in millimetres
    distances: Float32Array;
    duration: number;
    time: number;
    onseek: (time: number) => void;
  }

  let { distances, duration, time, onseek }: Props = $props();

  const WIDTH = 300;
  const HEIGHT = 84;
  // a gap this long in the points is a gap in the line
  const BREAK = 3;
  const SERIES = [
    { name: "Left", key: "left", at: 1 },
    { name: "Right", key: "right", at: 2 },
    { name: "Head", key: "head", at: 3 },
  ];

  const count = $derived(distances.length / 4);
  const end = $derived(
    Math.max(duration, count ? distances[(count - 1) * 4] : 0) || 1,
  );
  const highest = $derived.by(() => {
    let most = 1;
    for (let i = 0; i < count; i++)
      for (let k = 1; k < 4; k++) most = Math.max(most, distances[i * 4 + k]);
    const power = 10 ** Math.floor(Math.log10(most));
    return [1, 2, 5, 10].map((n) => n * power).find((n) => n >= most)!;
  });

  const x = (seconds: number) => (seconds / end) * WIDTH;
  const y = (value: number) => HEIGHT - (value / highest) * HEIGHT;

  function line(at: number): string {
    const step =
      count > 1 ? (distances[(count - 1) * 4] - distances[0]) / count : 0;
    let path = "";
    for (let i = 0; i < count; i++) {
      const seconds = distances[i * 4];
      const near = i > 0 && seconds - distances[(i - 1) * 4] <= step * BREAK;
      path += `${near ? "L" : "M"}${x(seconds).toFixed(1)} ${y(distances[i * 4 + at]).toFixed(1)}`;
    }
    return path;
  }

  let hovered = $state<number | null>(null);
  const shown = $derived.by(() => {
    if (!count) return null;
    const wanted = hovered ?? time;
    let best = 0;
    for (let i = 1; i < count; i++)
      if (
        Math.abs(distances[i * 4] - wanted) <
        Math.abs(distances[best * 4] - wanted)
      )
        best = i;
    return best;
  });

  function secondsAt(event: MouseEvent): number {
    const box = (event.currentTarget as Element).getBoundingClientRect();
    const along = (event.clientX - box.left) / Math.max(1, box.width);
    return Math.max(0, Math.min(1, along)) * end;
  }
</script>

<div class="inspectChart">
  <p class="inspectChartTitle">Saber tips and head apart</p>
  <p class="inspectLegend">
    {#each SERIES as series (series.key)}
      <span>
        <i class={series.key}></i>{series.name}
        <b>
          {shown === null ? "" : millimetres(distances[shown * 4 + series.at])}
        </b>
      </span>
    {/each}
  </p>
  <!-- the timeline seeks by keyboard; this is a second way with the pointer -->
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
  <svg
    viewBox="0 0 {WIDTH} {HEIGHT}"
    preserveAspectRatio="none"
    role="img"
    aria-label="Distance between the two recordings over the song"
    onpointermove={(event) => (hovered = secondsAt(event))}
    onpointerleave={() => (hovered = null)}
    onclick={(event) => onseek(secondsAt(event))}
  >
    <path class="grid" d="M0 {HEIGHT / 2}H{WIDTH}M0 .5H{WIDTH}" />
    {#each SERIES as series (series.key)}
      <path class="line {series.key}" d={line(series.at)} />
    {/each}
    <path class="now" d="M{x(time)} 0V{HEIGHT}" />
    {#if hovered !== null}<path
        class="cursor"
        d="M{x(hovered)} 0V{HEIGHT}"
      />{/if}
  </svg>
  <p class="inspectScale">
    <span>{clock(hovered ?? time)}</span>
    <span>Top of the chart: {millimetres(highest)}</span>
  </p>
</div>

<script lang="ts">
  import * as hsv from "../../../app/hud/hsv-config.ts";
  import {
    cellValue,
    colorAt,
    formatValue,
    listSpec,
    moveThreshold,
    regionAt,
    regions,
    splitRegion,
    type HsvItem,
    type Region,
    type View,
  } from "../../../app/hud/hsv-edit.ts";
  import { DPR, clamp01, css, type EditSession } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
    key: string;
    list: HsvItem[];
    values: number[] | null;
    view: View;
    selected: number;
    onselect: (index: number) => void;
    onchange: (next: HsvItem[]) => void;
  }

  // The list's regions over the value range: the replay's values as a histogram, a start dragged (or keyed), a split by
  // double-click.
  let {
    session,
    key,
    list,
    values,
    view,
    selected,
    onselect,
    onchange,
  }: Props = $props();

  const REGION_TINTS = [
    "#44527a",
    "#5a4a7a",
    "#3f6e5e",
    "#76643f",
    "#764252",
    "#3f6a76",
  ];
  // a label fits a width (% of a bar of about 420 px) of about 6 px a character
  const PERCENT_PER_CHAR = 1.5;
  // a tick at most every this many % of the bar
  const TICK_SPACING = 7;
  // shift + an arrow key moves a boundary this many steps
  const SHIFT_STEPS = 5;

  const spec = $derived(listSpec(key));
  const readOnly = $derived(session.readOnly);
  const format = (value: number) => formatValue(key, value);
  const percentOf = (value: number) =>
    clamp01((value - view.min) / view.step / view.cells) * 100;
  const count = (from: number, to: number) =>
    values
      ? values.filter((value) => value >= from && value < to).length
      : null;
  const labelFor = (texts: string[], width: number) =>
    texts.find((text) => width > text.length * PERCENT_PER_CHAR + 2) ?? null;
  const colorOf = (value: number) => colorAt(list, value);

  let bar = $state<HTMLDivElement>();
  let histogram = $state<HTMLCanvasElement>();
  let tip = $state<{ text: string; left: number } | null>(null);
  // a boundary while it is dragged: its region and the list it would make
  let drag = $state<{ index: number; next: HsvItem[] } | null>(null);

  const listRegions = $derived(regions(list, spec.max));
  const low = $derived(listRegions.length ? listRegions[0].from : Infinity);
  const uncovered = $derived.by(() => {
    if (low <= view.min) return null;
    return { width: percentOf(low), cuts: count(-Infinity, low) };
  });
  const segments = $derived(
    listRegions.flatMap((region, index) => {
      if (region.to <= view.min) return [];
      const item = list[region.index];
      let background: string;
      if (spec.colored) {
        const color = css(colorOf(region.from));
        background =
          item.fade && region.index > 0
            ? `linear-gradient(90deg, ${color}, ${css(hsv.readColor(list[region.index - 1].color))})`
            : color;
      } else background = REGION_TINTS[index % REGION_TINTS.length];
      const left = percentOf(region.from);
      const width = percentOf(region.to) - left;
      const cuts = count(region.from, region.to);
      const from = region.from < view.min ? "◂" : format(region.from);
      const above =
        region.index > 0 ? Number(list[region.index - 1].threshold) : 0;
      const upTo =
        region.index > 0
          ? ` to ${spec.step >= 1 ? format(above - 1) : "below " + format(above)}`
          : "";
      return [
        {
          region,
          style: `left:${left}%;width:${width}%;background:${background}`,
          title: `${format(region.from)} and up${upTo}${cuts !== null ? `: ${cuts} cut${cuts === 1 ? "" : "s"}` : ""}`,
          label: labelFor(
            cuts !== null ? [`${from} · ${cuts}`, String(cuts)] : [from],
            width,
          ),
        },
      ];
    }),
  );
  // the boundaries: each region's start in view
  const handles = $derived(
    listRegions.filter(
      (region) => region.from >= view.min && region.from <= view.max,
    ),
  );
  // the range's ends and each boundary in view
  const ticks = $derived.by(() => {
    const out: { value: number; left: number; first: boolean }[] = [];
    let last = -Infinity;
    const all: [number, boolean][] = [
      [view.min, true],
      ...listRegions
        .filter((region) => region.from > view.min && region.from <= view.max)
        .map((region): [number, boolean] => [region.from, false]),
    ];
    for (const [value, first] of all) {
      const left = percentOf(value);
      if (left - last < TICK_SPACING || left > 100 - TICK_SPACING) continue;
      out.push({ value, left, first });
      last = left;
    }
    return out;
  });

  function handleAt(region: Region): number {
    return drag && drag.index === region.index
      ? Number(drag.next[region.index].threshold)
      : region.from;
  }

  function fraction(event: { clientX: number }) {
    const rect = bar!.getBoundingClientRect();
    return clamp01((event.clientX - rect.left) / Math.max(1, rect.width));
  }
  // the cell under the pointer
  const cellAt = (event: { clientX: number }) =>
    cellValue(
      view,
      Math.min(view.cells - 1, Math.floor(fraction(event) * view.cells)),
    );
  // the nearest cell edge (a boundary's value)
  const edgeAt = (event: { clientX: number }) =>
    cellValue(
      view,
      Math.min(view.cells - 1, Math.round(fraction(event) * view.cells)),
    );

  function hover(event: PointerEvent) {
    if (event.buttons) return;
    const value = cellAt(event);
    const index = regionAt(list, value);
    const cuts = values
      ? values.filter((cut) =>
          spec.step >= 1
            ? Math.round(cut) === value
            : cut >= value && cut < value + spec.step,
        ).length
      : null;
    tip = {
      text: `${format(value)}${cuts !== null ? ` · ${cuts} cut${cuts === 1 ? "" : "s"}` : ""}${index < 0 ? " · no region" : ""}`,
      left: percentOf(value + view.step / 2),
    };
  }

  function split(event: MouseEvent, region: Region) {
    event.stopPropagation();
    const value = cellAt(event);
    if (value > region.from && value < region.to)
      onchange(splitRegion(list, region.index, value));
  }

  function arrowKey(event: KeyboardEvent, region: Region) {
    const direction =
      event.key === "ArrowLeft" || event.key === "ArrowDown"
        ? -1
        : event.key === "ArrowRight" || event.key === "ArrowUp"
          ? 1
          : 0;
    if (!direction) return;
    event.preventDefault();
    const next = moveThreshold(
      list,
      region.index,
      region.from + direction * spec.step * (event.shiftKey ? SHIFT_STEPS : 1),
      spec.step,
    );
    if (next[region.index].threshold === list[region.index].threshold) return;
    onchange(next);
  }

  function grab(event: PointerEvent, region: Region) {
    event.preventDefault();
    event.stopPropagation();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = { index: region.index, next: list };
  }

  function pull(event: PointerEvent, region: Region) {
    if (!drag || drag.index !== region.index) return;
    const next = moveThreshold(list, region.index, edgeAt(event), spec.step);
    drag = { index: region.index, next };
    const threshold = Number(next[region.index].threshold);
    tip = { text: format(threshold), left: percentOf(threshold) };
  }

  function drop(region: Region) {
    if (!drag || drag.index !== region.index) return;
    const next = drag.next;
    drag = null;
    tip = null;
    if (
      next !== list &&
      next[region.index].threshold !== list[region.index].threshold
    )
      onchange(next);
  }

  function drawHistogram(canvas: HTMLCanvasElement) {
    const width = (canvas.width = Math.max(
      100,
      Math.round((canvas.clientWidth || 400) * DPR),
    ));
    const height = canvas.height;
    const context = canvas.getContext("2d")!;
    context.clearRect(0, 0, width, height);
    if (!values || !values.length) return;
    const counts = new Array<number>(view.cells).fill(0);
    for (const value of values) {
      if (value < view.min) continue;
      counts[
        Math.min(
          view.cells - 1,
          Math.floor((value - view.min) / view.step + 1e-9),
        )
      ]++;
    }
    const top = Math.max(1, ...counts);
    const barWidth = width / view.cells;
    for (let cell = 0; cell < view.cells; cell++) {
      if (!counts[cell]) continue;
      const barHeight = Math.max(
        2 * DPR,
        Math.sqrt(counts[cell] / top) * (height - 2),
      );
      context.fillStyle = spec.colored
        ? css(colorOf(cellValue(view, cell)))
        : "rgba(255,255,255,0.75)";
      context.fillRect(
        cell * barWidth + (barWidth > 3 ? 0.5 : 0),
        height - barHeight,
        Math.max(1, barWidth - (barWidth > 3 ? 1 : 0)),
        barHeight,
      );
    }
  }

  $effect(() => {
    if (histogram) drawHistogram(histogram);
  });
</script>

<div class="hsvBarWrap">
  <canvas
    class="hsvHist"
    width="400"
    height={String(30 * DPR)}
    bind:this={histogram}
    onpointermove={hover}
    onpointerleave={() => (tip = null)}
  ></canvas>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="hsvBar"
    bind:this={bar}
    onpointermove={hover}
    onpointerleave={() => (tip = null)}
  >
    {#if uncovered}
      {@const label = labelFor(
        uncovered.cuts !== null
          ? [`none · ${uncovered.cuts}`, String(uncovered.cuts)]
          : ["none"],
        uncovered.width,
      )}
      <div
        class="hsvRegion uncovered"
        style={`left:0%;width:${uncovered.width}%`}
        title={spec.colored
          ? "No region: the score in white"
          : "No region: the part shows nothing"}
      >
        {#if label}<span class="hsvRegionLabel">{label}</span>{/if}
      </div>
    {/if}
    {#each segments as segment (segment.region.index)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class={["hsvRegion", segment.region.index === selected && "selected"]}
        data-index={String(segment.region.index)}
        style={segment.style}
        title={segment.title}
        onclick={(event) => {
          event.stopPropagation();
          onselect(segment.region.index);
        }}
        ondblclick={readOnly
          ? undefined
          : (event) => split(event, segment.region)}
      >
        {#if segment.label}<span class="hsvRegionLabel">
            {segment.label}
          </span>{/if}
      </div>
    {/each}
    {#if !readOnly}
      {#each handles as region (region.index)}
        <div
          class="hsvHandle"
          style={`left:${percentOf(handleAt(region))}%`}
          title={`${format(region.from)}: drag to move (or the arrow keys)`}
          role="slider"
          tabindex="0"
          aria-label={`Region start ${format(region.from)}`}
          aria-valuemin={spec.min}
          aria-valuemax={spec.max}
          aria-valuenow={region.from}
          onkeydown={(event) => arrowKey(event, region)}
          onpointerdown={(event) => grab(event, region)}
          onpointermove={(event) => pull(event, region)}
          onpointerup={() => drop(region)}
          onpointercancel={() => drop(region)}
        ></div>
      {/each}
    {/if}
  </div>
  <div
    class="hsvTip"
    hidden={!tip}
    style={tip ? `left:${tip.left}%` : undefined}
  >
    {tip?.text ?? ""}
  </div>
  <div class="hsvScale">
    {#each ticks as tick}<span
        class={tick.first ? "first" : ""}
        style={`left:${tick.left}%`}
      >
        {format(tick.value)}
      </span>{/each}<span class="last" style="left:100%">
      {format(view.max)}
    </span>
  </div>
  {#if !readOnly}
    <p class="hint">
      Drag a white boundary to move it, double-click inside a region to split it
      there, click a region to edit it below.
    </p>
  {/if}
</div>

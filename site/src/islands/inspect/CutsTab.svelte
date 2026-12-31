<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type {
    CutFilter,
    CutOrder,
    CutReport,
  } from "../../app/anticheat/cuts.ts";
  import CutDetail from "./CutDetail.svelte";
  import CutList from "./CutList.svelte";
  import { millimetres } from "./format.ts";
  import type { InspectTool } from "./inspect.svelte.ts";

  interface Props {
    tool: InspectTool;
  }

  let { tool }: Props = $props();

  const report = $derived(tool.report);

  const filters = $derived.by((): [CutFilter, string, number][] => {
    if (!report) return [];
    const kinds = (kind: string) =>
      report.cuts.filter((cut) => cut.kind === kind).length;
    const all: [CutFilter, string, number][] = [
      ["all", "All", report.cuts.length],
      ["outside", "Outside", report.counts.outside],
      ["direction", "Direction", report.counts.direction],
      ["slow", "Slow", report.counts.slow],
      ["saber", "Wrong saber", report.counts.saber],
      ["unmatched", "No frame", report.counts.unmatched],
      ["bad", "Bad cuts", kinds("bad") + kinds("bomb")],
      ["miss", "Misses", kinds("miss")],
    ];
    return all.filter(([filter, , count]) => filter === "all" || count > 0);
  });

  const ORDERS: [CutOrder, string][] = [
    ["time", "In song order"],
    ["gap", "Furthest outside first"],
    ["direction", "Furthest off the arrow first"],
    ["speed", "Slowest first"],
    ["distance", "Furthest from the center first"],
  ];

  const HANDS: [0 | 1 | null, string][] = [
    [null, "Both"],
    [0, "Left"],
    [1, "Right"],
  ];

  function verdict({ measured, counts, otherSabers, otherPlaces }: CutReport) {
    if (otherSabers)
      return "The game didn't cut with the sabers in this recording. ScoreSaber and TournamentAssistant record the hands, so those cuts can't be measured.";
    if (otherPlaces)
      return "The notes didn't move the way the map says, so the cuts can't be measured.";
    if (!measured) return "This recording holds no cuts to measure.";
    if (measured === 1)
      return `The cut was ${counts.outside ? "outside" : "inside"} the hitbox`;
    return counts.outside
      ? `${counts.outside} of ${measured} cuts outside the hitbox`
      : `${measured} cuts measured, all inside the hitbox`;
  }

  function placement({
    placement: { heightShift, turn, contradicted },
  }: CutReport) {
    const notes: string[] = [];
    if (Math.abs(heightShift) >= 5)
      notes.push(
        `Notes shown ${millimetres(Math.abs(heightShift))} ${heightShift > 0 ? "higher" : "lower"} than the recording's player height puts them: the cuts were made there.`,
      );
    if (turn === "upright")
      notes.push("The notes didn't tilt towards the player (a mod).");
    else if (turn === "own")
      notes.push("The notes kept their own tilt (a mod).");
    if (contradicted > 0)
      notes.push(
        `The angles in this file don't fit its swings: ${contradicted} good ${contradicted === 1 ? "cut" : "cuts"} would only be outside the hitbox if they were right. The swings' own angles are shown.`,
      );
    return notes.join(" ");
  }
</script>

{#if tool.error}
  <p class="inspectNote bad">Couldn't check the cuts: {tool.error}</p>
{:else if !report}
  <p class="inspectNote">Checking the cuts…</p>
{:else}
  <p class={["inspectNote", report.counts.outside > 0 && "bad"]}>
    {verdict(report)}
  </p>
  {#if tool.scene.placeNotes && placement(report)}<p class="inspectNote dim">
      {placement(report)}
    </p>{/if}
  {#if filters.length > 1}<div
      class="inspectFilters"
      role="group"
      aria-label="Cuts"
    >
      {#each filters as [filter, label, count] (filter)}
        <button
          type="button"
          class:active={tool.filter === filter}
          aria-pressed={tool.filter === filter}
          onclick={() => (tool.filter = filter)}
        >
          {label}
          <span>{count}</span>
        </button>
      {/each}
    </div>
  {/if}
  <div class="inspectSort">
    <span class="segmented renderChoice" role="group" aria-label="Saber">
      {#each HANDS as [hand, label] (label)}<button
          type="button"
          class={[tool.hand === hand && "active"]}
          aria-pressed={tool.hand === hand}
          onclick={() => (tool.hand = hand)}
        >
          {label}
        </button>{/each}
    </span>
    <select
      class="settingSelect"
      aria-label="Order"
      value={tool.order}
      onchange={(event) => (tool.order = event.currentTarget.value as CutOrder)}
    >
      {#each ORDERS as [order, label] (order)}
        <option value={order}>{label}</option>
      {/each}
    </select>
  </div>
  <CutList {tool} />
  {#if tool.picked}<CutDetail cut={tool.picked} {report} />{/if}
  <div class="inspectSteps">
    <button
      type="button"
      class="settingButton"
      title="Previous flagged cut (Page Up)"
      onclick={() => tool.step(-1)}
    >
      <Icon name="backward-step" />Previous
    </button>
    <button
      type="button"
      class="settingButton"
      title="Next flagged cut (Page Down)"
      onclick={() => tool.step(1)}
    >
      Next<Icon name="forward-step" />
    </button>
    {#if tool.picked}<button
        type="button"
        class="settingButton"
        title="Look at the cut from the side, flat"
        onclick={() => tool.follow("cut")}
      >
        <Icon name="maximize" />Close up
      </button>{/if}
  </div>
{/if}

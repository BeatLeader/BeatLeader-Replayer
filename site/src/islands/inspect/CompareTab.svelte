<script lang="ts">
  import DistanceChart from "./DistanceChart.svelte";
  import { degrees, millimetres } from "./format.ts";
  import type { InspectTool } from "./inspect.svelte.ts";

  interface Props {
    tool: InspectTool;
  }

  let { tool }: Props = $props();

  const inspected = $derived(tool.inspected);
  let charted = $state(0);
  const ghost = $derived(tool.ghosts[charted] ?? tool.ghosts[0]);
  const now = $derived(
    ghost && tool.motion?.ghosts[tool.ghosts.indexOf(ghost)],
  );
</script>

{#if inspected}
  <div class="inspectScroll">
    <p class="inspectNote">{inspected.summary}</p>
    <ul class="inspectRecordings">
      {#each inspected.recordings as recording, i (i)}
        {@const index = tool.ghosts.findIndex((other) => other.recording === i)}
        <li>
          <span
            class="inspectSwatch"
            style:background={i === tool.playing
              ? "transparent"
              : recording.color}
          ></span>
          <span class="inspectRecording">
            <b>{recording.name}</b>
            <span>{recording.detail}</span>
          </span>
          {#if i === tool.playing}
            <span class="inspectPlaying">Playing</span>
          {:else if index >= 0}
            <label class="inspectOffset" title="Seconds added to its time">
              <input
                type="number"
                step="0.01"
                value={tool.ghosts[index].offset}
                aria-label="Time offset in seconds"
                onchange={(event) =>
                  tool.setGhost(index, {
                    offset: event.currentTarget.valueAsNumber || 0,
                  })}
              />s
            </label>
            <button
              type="button"
              class="settingButton"
              onclick={() => tool.playRecording(i)}
            >
              Play
            </button>
            <label class="switch" title="Show it beside the play">
              <input
                type="checkbox"
                aria-label="Show {recording.name}"
                checked={tool.ghosts[index].shown}
                onchange={(event) =>
                  tool.setGhost(index, { shown: event.currentTarget.checked })}
              /><span class="slider"></span>
            </label>
          {/if}
        </li>
      {/each}
    </ul>
    {#if ghost}
      {#if tool.ghosts.length > 1}
        <select
          class="settingSelect"
          aria-label="Recording on the chart"
          value={charted}
          onchange={(event) => (charted = Number(event.currentTarget.value))}
        >
          {#each tool.ghosts as other, i (other.recording)}
            <option value={i}>
              {inspected.recordings[other.recording].name}
            </option>
          {/each}
        </select>
      {/if}
      <DistanceChart
        distances={ghost.distances}
        duration={tool.duration}
        time={tool.time}
        onseek={(time) => tool.seek(time)}
      />
      {#if now}
        <dl class="inspectNow">
          <div>
            <dt></dt>
            <dd>Left</dd>
            <dd>Right</dd>
          </div>
          <div>
            <dt>Tips apart</dt>
            {#each now.tips as value, i (i)}<dd>{millimetres(value)}</dd>{/each}
          </div>
          <div>
            <dt>Hilts apart</dt>
            {#each now.hilts as value, i (i)}<dd>
                {millimetres(value)}
              </dd>{/each}
          </div>
          <div>
            <dt>Blades turned</dt>
            {#each now.angles as value, i (i)}<dd>{degrees(value)}</dd>{/each}
          </div>
        </dl>
      {/if}
    {/if}
    {#if inspected.facts.length}
      <dl class="inspectFacts">
        {#each inspected.facts as [label, value] (label)}
          <div>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        {/each}
      </dl>
    {/if}
  </div>
{/if}

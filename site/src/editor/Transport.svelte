<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { EditorState } from "./state/state.svelte.ts";
  import { SNAPS } from "./state/model.ts";
  import type { StemId } from "./analysis/types.ts";
  import type { Panes } from "./panes.svelte.ts";

  let { state: s, panes }: { state: EditorState; panes: Panes } = $props();

  const clock = (t: number) => {
    const m = Math.floor(t / 60);
    const sec = t - m * 60;
    return `${m}:${sec.toFixed(3).padStart(6, "0")}`;
  };
  const beat = $derived(s.beat);
  const KEYS = [
    "Space: play / pause",
    "← →: step by the snap (Shift: move the selection)",
    "↑ ↓: a beat · Page Up / Down: 4 beats · Home: the start",
    "Wheel: scroll · Ctrl+wheel: zoom · Shift+wheel: scroll the lanes",
    "[ ]: snap · , .: previous / next sound",
    "Ctrl+Z / Ctrl+Y: undo / redo · Ctrl+C / Ctrl+V: copy / paste · Delete",
    "Notes: 1–7 tools · W A S D Q E Z C X directions · M mirror",
    "Lights: I key · Alt+I delete keys · J / K previous / next key · Ctrl+Shift+V paste onto the lane",
    "F1–F5: modes · Tab: 3D edit · T: timeline · N: side panel",
  ].join("\n");
  let beatInput = $state("");
</script>

<div class="transport">
  <button
    class="barButton playButton"
    class:play={!s.playing}
    class:pause={s.playing}
    onclick={() => s.togglePlay()}
    title="Play / pause (Space)"
    aria-label={s.playing ? "Pause" : "Play"}
  >
    <span class="bar bar-1"></span>
    <span class="bar bar-2"></span>
    <span class="bar bar-3"></span>
  </button>
  <span class="clock">
    <span class="time">{clock(s.time)}</span> · beat
    <input
      class="settingField"
      type="number"
      step="any"
      data-scrub-step={1 / s.snap}
      value={beatInput || beat.toFixed(3)}
      onfocus={() => (beatInput = beat.toFixed(3))}
      oninput={(e) => {
        const input = e.target as HTMLInputElement;
        if (document.activeElement === input) beatInput = input.value;
      }}
      onchange={(e) => s.seekBeat(+(e.target as HTMLInputElement).value)}
      onblur={() => (beatInput = "")}
      title="The cursor's beat: type one to go there, or drag sideways"
    />
    · {s.bpmAt(beat).toFixed(2)} BPM
  </span>
  <label>
    Snap
    <select
      class="settingSelect"
      bind:value={s.snap}
      title="Grid snap: [ and ] change it"
    >
      {#each SNAPS as n (n)}
        <option value={n}>1/{n} beat</option>
      {/each}
    </select>
  </label>
  <label>
    Zoom
    <input
      class="settingRange"
      type="range"
      min="20"
      max="400"
      step="5"
      bind:value={s.pxPerBeat}
      title="Pixels per beat (Ctrl+wheel)"
    />
  </label>
  <label>
    Speed
    <select
      class="settingSelect"
      value={s.rate}
      onchange={(e) => s.setRate(+(e.target as HTMLSelectElement).value)}
    >
      {#each [0.25, 0.5, 0.75, 1] as r (r)}
        <option value={r}>{r * 100}%</option>
      {/each}
    </select>
  </label>
  <label>
    Song
    <select
      class="settingSelect"
      bind:value={s.songView}
      title="The song above the lanes: a spectrogram (low sounds at the bottom) or the waveform"
    >
      <option value="spectrogram">spectrogram</option>
      <option value="waveform">waveform</option>
    </select>
    {#if s.songView === "spectrogram" && s.song.analysis?.stems.length}
      <select
        class="settingSelect"
        value={s.songSource}
        onchange={(e) =>
          (s.songSource = (e.target as HTMLSelectElement).value as
            "mix" | StemId)}
        title="The spectrogram of the whole song or of one separated part"
      >
        <option value="mix">whole song</option>
        {#each s.song.analysis.stems as stem (stem.id)}
          <option value={stem.id}>{stem.id}</option>
        {/each}
      </select>
    {/if}
  </label>
  {#if s.song.analysis?.stems.length}
    <label>
      Listen
      <select
        class="settingSelect"
        value={s.song.listen}
        onchange={(e) =>
          (s.song.listen = (e.target as HTMLSelectElement).value as
            "mix" | StemId)}
        title="Play the whole song or only one separated part of it"
      >
        <option value="mix">whole song</option>
        {#each s.song.analysis.stems as stem (stem.id)}
          <option value={stem.id}>{stem.id} only</option>
        {/each}
      </select>
    </label>
  {/if}
  <span class="end">
    <span
      class="barButton"
      role="img"
      aria-label="Keyboard shortcuts"
      title={KEYS}
    >
      <Icon name="keyboard" />
    </span>
    <button
      class="barButton"
      aria-pressed={panes.timelineOpen}
      onclick={() => panes.toggleTimeline()}
      title={`${panes.timelineOpen ? "Hide" : "Show"} the timeline (T)`}
      aria-label="Timeline"
    >
      <Icon name="film" />
    </button>
  </span>
</div>

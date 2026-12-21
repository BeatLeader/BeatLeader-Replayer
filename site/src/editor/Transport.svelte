<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import VolumeControl from "../islands/chrome/playback/VolumeControl.svelte";
  import type { EditorState } from "./state/state.svelte.ts";
  import type { StemId } from "./analysis/types.ts";
  import type { Panes } from "./panes.svelte.ts";
  import { beatFraction, parseBeat } from "./beat-text.ts";
  import { SHORTCUT_GROUPS } from "./shortcuts.ts";
  import { view3dOf } from "./view3d/view3d.svelte.ts";
  import CameraMenu from "./view3d/CameraMenu.svelte";

  let { state: s, panes }: { state: EditorState; panes: Panes } = $props();

  const clock = (t: number) => {
    const m = Math.floor(t / 60);
    const sec = t - m * 60;
    return `${m}:${sec.toFixed(3).padStart(6, "0")}`;
  };
  const beat = $derived(s.beat);
  const shownFraction = $derived(s.playing ? "—" : beatFraction(s.beat));
  const chromeUi = $derived(s.preview.api.chromeUi());
  const v = $derived(view3dOf(s));
  let menu = $state<"camera" | "keys" | null>(null);

  onMount(() => {
    const close = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      const host =
        menu === "camera" ? "#editorCameraControl" : "#editorKeysControl";
      if (menu && !target?.closest(host)) menu = null;
    };
    document.addEventListener("click", close);
    return () => document.removeEventListener("click", close);
  });

  let typed = $state<string | null>(null);
  let cancelled = false;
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
    <span class="beatReadout">
      <input
        class="settingField beatInput"
        type="text"
        inputmode="decimal"
        value={typed ?? beat.toFixed(2)}
        onfocus={() => {
          cancelled = false;
          typed = beat.toFixed(2);
        }}
        oninput={(e) => (typed = e.currentTarget.value)}
        onchange={(e) => {
          const parsed = cancelled ? null : parseBeat(e.currentTarget.value);
          if (parsed !== null) s.seekBeat(parsed);
          typed = null;
        }}
        onkeydown={(e) => {
          if (e.key !== "Escape") return;
          cancelled = true;
          typed = null;
          e.currentTarget.blur();
        }}
        onblur={() => (typed = null)}
        title="The cursor's beat: type one to go there, like 85.5 or 85 2/5"
      />
      <span class="beatPrecision" title="The fraction past the whole beat">
        ({shownFraction})
      </span>
    </span>
    · {s.bpmAt(beat).toFixed(2)} BPM
  </span>
  <div class="snapSlots" role="group" aria-label="Snap precision slots">
    {#each [0, 1] as const as slot (slot)}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="snapBox"
        class:active={s.activeSnapSlot === slot}
        onclick={() => s.selectSnapSlot(slot)}
        title={`Snap slot ${slot + 1} (press X to switch, Ctrl+wheel ×2/÷2, Ctrl+Shift+wheel ±1)`}
      >
        <span class="snapPrefix">1/</span><input
          class="snapDenom"
          type="number"
          min="1"
          max="64"
          step="1"
          value={s.snapSlots[slot]}
          aria-label={`Snap slot ${slot + 1} denominator`}
          onfocus={(e) => {
            s.selectSnapSlot(slot);
            (e.currentTarget as HTMLInputElement).select();
          }}
          onchange={(e) => {
            const input = e.currentTarget as HTMLInputElement;
            const n = parseInt(input.value, 10);
            if (Number.isFinite(n)) s.setSnapSlot(slot, n);
            input.value = String(s.snapSlots[slot]);
          }}
          onkeydown={(e) => {
            const input = e.currentTarget as HTMLInputElement;
            if (e.key === "Enter") input.blur();
            else if (e.key === "Escape") {
              input.value = String(s.snapSlots[slot]);
              input.blur();
            }
          }}
        />
      </div>
    {/each}
  </div>
  <button
    class="settingButton"
    class:on={s.snapAfterPlay}
    onclick={() => s.setSnapAfterPlay(!s.snapAfterPlay)}
    title="Snap cursor back to the grid after pausing playback"
  >
    Snap on pause
  </button>
  <label>
    Zoom
    <input
      class="settingRange"
      type="range"
      min="20"
      max="400"
      step="5"
      bind:value={s.pxPerBeat}
      title="Pixels per beat (Ctrl+wheel on the timeline)"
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
  {#if s.song.analysis?.stems.length}
    <button
      class="settingButton"
      class:on={panes.stemMarksOpen}
      onclick={() => panes.toggleStemMarks()}
      title="Show or hide the stem marks section in the timeline"
    >
      Stem marks
    </button>
  {/if}
  <span class="end">
    <button
      class="settingButton"
      onclick={() => s.openNewBookmark()}
      title="Add a bookmark at the current beat"
    >
      Bookmark
    </button>
    <div
      id="editorCameraControl"
      class="popoverHost"
      class:open={menu === "camera"}
    >
      <button
        class="barButton"
        title="Camera presets & advanced settings"
        aria-label="Camera"
        onclick={(e) => {
          e.stopPropagation();
          menu = menu === "camera" ? null : "camera";
        }}
      >
        <Icon name="video" />
      </button>
      <div class="popover cameraPopover">
        <CameraMenu {v} />
      </div>
    </div>
    {#if chromeUi}
      <VolumeControl ui={chromeUi} keys={false} />
    {/if}
    <div
      id="editorKeysControl"
      class="popoverHost"
      class:open={menu === "keys"}
    >
      <button
        class="barButton"
        aria-label="Keyboard shortcuts"
        title="Keyboard shortcuts"
        onclick={(e) => {
          e.stopPropagation();
          menu = menu === "keys" ? null : "keys";
        }}
      >
        <Icon name="keyboard" />
      </button>
      <div class="popover shortcutsPopover">
        <div class="popoverTitle">Shortcuts</div>
        <div class="shortcutsGrid">
          {#each SHORTCUT_GROUPS as group (group.title)}
            <div class="shortcutsGroup">
              <div class="shortcutsHeading">{group.title}</div>
              {#each group.items as [keys, action] (keys)}
                <div class="shortcutRow">
                  <span class="kbd">{keys}</span>
                  <span class="shortcutAction">{action}</span>
                </div>
              {/each}
            </div>
          {/each}
        </div>
      </div>
    </div>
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

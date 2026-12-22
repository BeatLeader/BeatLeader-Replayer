<script lang="ts">
  import type { PreviewNotes } from "../../app/page/editor-view.ts";
  import type { Panes } from "../panes.svelte.ts";
  import { songViewToggles as sv } from "../sound/songview.svelte.ts";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { LaneMode, TrackUnit, View3D } from "./view3d.svelte.ts";

  let { state: s, v, panes }: { state: EditorState; v: View3D; panes: Panes } =
    $props();

  const LANE_MODES: [LaneMode, string, string][] = [
    [
      "animated",
      "Animated",
      "Show objects following the game's spawn animation",
    ],
    [
      "static",
      "Static lane",
      "Show objects on a static lane instead of following spawn animation",
    ],
    [
      "auto",
      "Auto",
      "Use static lane while paused, and switch to animated while playing",
    ],
  ];

  const NOTE_MODES: [PreviewNotes, string][] = [
    ["cut", "Cut"],
    ["pass", "Pass by"],
    ["walls", "Walls only"],
    ["zen", "Hidden"],
  ];

  const UNITS: [TrackUnit, string][] = [
    ["beat", "m/beat"],
    ["second", "m/s"],
  ];

  type AudioMode = "spectrogram" | "relief" | "waveform";
  const AUDIO_MODES: [AudioMode, string, string][] = [
    ["spectrogram", "Spectrogram", "Flat 2D spectrogram (2D & 3D)"],
    ["relief", "3D spectrogram", "3D height-field spectrogram (2D: spectrogram)"],
    ["waveform", "Waveform", "Audio waveform (2D & 3D)"],
  ];

  const audioMode = $derived<AudioMode>(
    s.songView === "waveform"
      ? "waveform"
      : sv.relief
        ? "relief"
        : "spectrogram",
  );

  function setAudioMode(mode: AudioMode) {
    if (mode === "waveform") {
      s.songView = "waveform";
      sv.set("relief", false);
    } else if (mode === "relief") {
      s.songView = "spectrogram";
      sv.set("relief", true);
    } else {
      s.songView = "spectrogram";
      sv.set("relief", false);
    }
    sv.set("spectrogram", true);
  }
</script>

<div class="popoverTitle">Preferences</div>

<div class="prefsSection">
  <div class="prefsHeading">Lane</div>
  <div class="segmented" role="group" aria-label="Lane mode">
    {#each LANE_MODES as [mode, label, title] (mode)}
      <button
        type="button"
        class:active={v.laneMode === mode}
        onclick={() => v.setLaneMode(mode)}
        {title}
      >
        {label}
      </button>
    {/each}
  </div>
  {#if v.laneMode !== "animated"}
    <div class="prefsRow">
      <button
        type="button"
        class="settingButton"
        class:on={v.trackRealistic}
        onclick={() =>
          v.setLaneMode(v.laneMode, v.trackScale, !v.trackRealistic)}
        title="Automatically match the lane speed to the map's NJS"
      >
        Accurate
      </button>
      <input
        class="settingField prefsScale"
        type="number"
        min="0.1"
        max={v.trackUnit === "second" ? 100 : 40}
        step={v.trackUnit === "second" ? 1 : 0.5}
        value={v.trackScale}
        aria-label={v.trackUnit === "second"
          ? "Metres per second"
          : "Metres per beat"}
        onchange={(e) => {
          const input = e.currentTarget as HTMLInputElement;
          if (input.value !== "" && !input.validity.badInput)
            v.setLaneMode(v.laneMode, +input.value, false);
        }}
      />
      <div class="segmented" role="group" aria-label="Static lane speed unit">
        {#each UNITS as [unit, label] (unit)}
          <button
            type="button"
            class:active={v.trackUnit === unit}
            onclick={() => v.setTrackUnit(unit)}
          >
            {label}
          </button>
        {/each}
      </div>
    </div>
  {/if}
</div>

<div class="prefsSection">
  <div class="prefsHeading">3D View</div>
  <div class="prefsRow">
    <span class="prefsLabel">Notes</span>
    <div class="segmented" role="group" aria-label="Notes in the view">
      {#each NOTE_MODES as [choice, label] (choice)}
        <button
          type="button"
          class:active={s.previewNotes === choice}
          onclick={() => s.setPreviewNotes(choice)}
        >
          {label}
        </button>
      {/each}
    </div>
  </div>
  <div class="prefsToggleGrid">
    <button
      type="button"
      class="settingButton"
      class:on={v.wireframeWalls}
      onclick={() => v.setWireframeWalls(!v.wireframeWalls)}
      title="Render walls as wireframe outlines with a transparent color fill"
    >
      Wireframe walls
    </button>
    <button
      type="button"
      class="settingButton"
      class:on={v.transparentPassedNotes}
      onclick={() => v.setTransparentPassedNotes(!v.transparentPassedNotes)}
      title="Make notes that have passed the cursor beat semi-transparent"
    >
      Transparent passed
    </button>
    <button
      type="button"
      class="settingButton"
      class:on={v.dotAngleTick}
      onclick={() => v.setDotAngleTick(!v.dotAngleTick)}
      title="Show the angle tick mark on top of dot notes in 3D edit mode"
    >
      Show dot note mark
    </button>
    <button
      type="button"
      class="settingButton"
      class:on={sv.grid}
      onclick={() => sv.toggle("grid")}
      title="Beat lines at the snap in 3D"
    >
      Grid
    </button>
    <button
      type="button"
      class="settingButton"
      class:on={sv.channels}
      onclick={() => sv.toggle("channels")}
      title="Sound channels' hits as lines right of the lanes in 3D"
    >
      3D stems
    </button>
    <button
      type="button"
      class="settingButton"
      class:on={sv.spectrogram}
      onclick={() => sv.toggle("spectrogram")}
      title="Show or hide the 3D spectrogram / waveform strip left of the lanes"
    >
      3D audio strip
    </button>
  </div>
</div>

<div class="prefsSection">
  <div class="prefsHeading">Playback & Timeline</div>
  <div class="prefsRow">
    <span class="prefsLabel">Arrow keys</span>
    <div class="segmented" role="group" aria-label="Arrow keys seek mode">
      <button
        type="button"
        class:active={v.arrowSeekMode === "snap"}
        onclick={() => v.setArrowSeekMode("snap")}
        title="Step by snap precision when paused, and by seconds while playing or in Quick Preview"
      >
        Snap when paused
      </button>
      <button
        type="button"
        class:active={v.arrowSeekMode === "seconds"}
        onclick={() => v.setArrowSeekMode("seconds")}
        title="Always seek by the configured seconds skip amount"
      >
        Seconds
      </button>
    </div>
  </div>
  <div class="segmented" role="group" aria-label="Audio display mode">
    {#each AUDIO_MODES as [mode, label, title] (mode)}
      <button
        type="button"
        class:active={audioMode === mode}
        onclick={() => setAudioMode(mode)}
        {title}
      >
        {label}
      </button>
    {/each}
  </div>
  <div class="prefsToggleGrid">
    <button
      type="button"
      class="settingButton"
      class:on={s.snapAfterPlay}
      onclick={() => s.setSnapAfterPlay(!s.snapAfterPlay)}
      title="Snap cursor back to the grid after pausing playback"
    >
      Snap on pause
    </button>
    <button
      type="button"
      class="settingButton"
      class:on={s.relativeStep}
      onclick={() => s.setRelativeStep(!s.relativeStep)}
      title="Move cursor by the snap step without snapping to beat lines (e.g. 1/3 + 1/1 = 1 1/3)"
    >
      Free step
    </button>
    <button
      type="button"
      class="settingButton"
      class:on={panes.stemMarksOpen}
      onclick={() => panes.toggleStemMarks()}
      title="Show or hide stem marks in the 2D timeline"
    >
      2D stems
    </button>
  </div>
</div>

<div class="prefsSection">
  <div class="prefsHeading">Other</div>
  <div class="prefsToggleGrid">
    <button
      type="button"
      class="settingButton"
      class:on={v.showHints}
      onclick={() => v.setShowHints(!v.showHints)}
      title="Show or hide the contextual action hints in the bottom-left corner of the 3D view"
    >
      Action hints
    </button>
  </div>
</div>

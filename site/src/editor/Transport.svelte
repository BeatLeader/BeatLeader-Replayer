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
  import PreferencesMenu from "./view3d/PreferencesMenu.svelte";
  import SelectionMenu from "./view3d/SelectionMenu.svelte";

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
  let menu = $state<"selection" | "prefs" | "camera" | "keys" | null>(null);

  function toggleMenu(next: Exclude<typeof menu, null>) {
    if (chromeUi?.popover) chromeUi.togglePopover(chromeUi.popover);
    if (chromeUi?.settingsOpen) chromeUi.toggleSettings(false);
    menu = menu === next ? null : next;
  }

  $effect(() => {
    if (chromeUi?.popover || chromeUi?.settingsOpen) menu = null;
  });

  onMount(() => {
    const close = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      const host =
        menu === "selection"
          ? "#editorSelectionControl"
          : menu === "prefs"
            ? "#editorPrefsControl"
            : menu === "camera"
              ? "#editorCameraControl"
              : "#editorKeysControl";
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
    <span
      class="speedBox"
      title="Playback speed % (+ / - for ±10%, or type any number)"
    >
      <input
        class="speedInput"
        type="number"
        min="5"
        max="400"
        step="10"
        value={Math.round(s.rate * 1000) / 10}
        aria-label="Playback speed percent"
        onfocus={(e) => (e.currentTarget as HTMLInputElement).select()}
        onchange={(e) => {
          const input = e.currentTarget as HTMLInputElement;
          const n = parseFloat(input.value);
          if (Number.isFinite(n)) s.setRate(n / 100);
          input.value = String(Math.round(s.rate * 1000) / 10);
        }}
        onkeydown={(e) => {
          const input = e.currentTarget as HTMLInputElement;
          if (e.key === "Enter") input.blur();
          else if (e.key === "Escape") {
            input.value = String(Math.round(s.rate * 1000) / 10);
            input.blur();
          }
        }}
      /><span class="speedSuffix">%</span>
    </span>
  </label>
  {#if s.song.analysis?.stems.length}
    <label>
      Song
      <select
        class="settingSelect"
        value={s.songSource}
        onchange={(e) =>
          (s.songSource = (e.target as HTMLSelectElement).value as
            "mix" | StemId)}
        title="The spectrogram or waveform of the whole song or of one separated part"
      >
        <option value="mix">whole song</option>
        {#each s.song.analysis.stems as stem (stem.id)}
          <option value={stem.id}>{stem.id}</option>
        {/each}
      </select>
    </label>
  {/if}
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
    <button
      class="settingButton"
      class:on={!v.on}
      onclick={() => v.toggle()}
      title="Quick preview (Tab): the normal preview, without the 3D tools"
    >
      Quick preview <span class="kbd">Tab</span>
    </button>
    <button
      class="settingButton"
      onclick={() => s.openNewBookmark()}
      title="Add a bookmark at the current beat (B)"
    >
      Bookmark <span class="kbd">B</span>
    </button>
    <div
      id="editorSelectionControl"
      class="popoverHost"
      class:open={menu === "selection"}
    >
      <button
        class="barButton"
        title="Selection settings"
        aria-label="Selection settings"
        onclick={(e) => {
          e.stopPropagation();
          toggleMenu("selection");
        }}
      >
        <Icon name="arrow-pointer" />
      </button>
      <div class="popover selectionPopover">
        <SelectionMenu {v} />
      </div>
    </div>
    <div
      id="editorPrefsControl"
      class="popoverHost"
      class:open={menu === "prefs"}
    >
      <button
        class="barButton"
        title="Editor preferences"
        aria-label="Editor preferences"
        onclick={(e) => {
          e.stopPropagation();
          toggleMenu("prefs");
        }}
      >
        <Icon name="sliders-h" />
      </button>
      <div class="popover prefsPopover">
        <PreferencesMenu state={s} {v} {panes} />
      </div>
    </div>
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
          toggleMenu("camera");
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
          toggleMenu("keys");
        }}
      >
        <Icon name="keyboard" />
      </button>
      <div class="popover shortcutsPopover">
        <div class="popoverTitle">Shortcuts</div>
        <div class="shortcutsGrid">
          {#each [0, 1] as const as col (col)}
            <div class="shortcutsColumn">
              {#each SHORTCUT_GROUPS.filter((g) => g.column === col) as group (group.title)}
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
    {#if chromeUi}
      <button
        class="barButton"
        class:active={chromeUi.settingsOpen}
        onclick={(e) => {
          e.stopPropagation();
          menu = null;
          chromeUi.toggleSettings();
        }}
        title="Replay settings"
        aria-label="Replay settings"
      >
        <Icon name="gear" />
      </button>
    {/if}
  </span>
</div>

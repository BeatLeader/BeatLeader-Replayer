<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import VolumeControl from "../islands/chrome/playback/VolumeControl.svelte";
  import type { EditorState } from "./state/state.svelte.ts";
  import { SNAPS } from "./state/model.ts";
  import type { StemId } from "./analysis/types.ts";
  import type { Panes } from "./panes.svelte.ts";
  import { view3dOf, VIEWS } from "./view3d/view3d.svelte.ts";
  import type { CameraFields, ViewName } from "./view3d/camera.ts";

  let { state: s, panes }: { state: EditorState; panes: Panes } = $props();

  const clock = (t: number) => {
    const m = Math.floor(t / 60);
    const sec = t - m * 60;
    return `${m}:${sec.toFixed(3).padStart(6, "0")}`;
  };
  const DENOMS = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64];
  const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);
  function formatOptimalFraction(b: number): string {
    if (!Number.isFinite(b) || b <= 0) return "1/1";
    const whole = Math.floor(b + 1e-4);
    const frac = b - whole;
    if (Math.abs(frac) < 1e-3) return "1/1";
    for (const d of DENOMS) {
      const k = Math.round(frac * d);
      if (Math.abs(frac - k / d) < 2e-3) {
        if (k === 0 || k === d) return "1/1";
        const g = gcd(k, d);
        return `${k / g}/${d / g}`;
      }
    }
    return "—";
  }
  function parseBeatInput(raw: string): number | null {
    const t = raw.trim();
    if (!t) return null;
    // Matches: "123 + 3/4", "123 3/4", "123 (3/4)", "123.5 (1/2)"
    const mixed = t.match(
      /^(\d+(?:\.\d+)?)\s*(?:\+|\s|\()\s*(\d+)\s*\/\s*(\d+)\s*\)?$/,
    );
    if (mixed) {
      const whole = parseFloat(mixed[1]);
      const num = parseInt(mixed[2], 10);
      const den = parseInt(mixed[3], 10);
      if (den > 0) return Math.floor(whole) + num / den;
    }
    // Matches standalone fraction: "3/4"
    const fracOnly = t.match(/^(\d+)\s*\/\s*(\d+)$/);
    if (fracOnly) {
      const num = parseInt(fracOnly[1], 10);
      const den = parseInt(fracOnly[2], 10);
      if (den > 0) return num / den;
    }
    const n = Number(t);
    return Number.isFinite(n) ? n : null;
  }
  const beat = $derived(s.beat);
  let shownFraction = $state("1/1");
  $effect(() => {
    if (!s.playing) shownFraction = formatOptimalFraction(s.beat);
  });
  const chromeUi = $derived(s.preview.api.chromeUi?.() ?? null);
  const v = $derived(view3dOf(s));
  let cameraMenuOpen = $state(false);
  let cameraAdvanced = $state(false);
  let keysMenuOpen = $state(false);

  const CAMERA_FIELDS: [keyof CameraFields, string, number][] = [
    ["x", "x", 0.1],
    ["y", "y", 0.1],
    ["z", "z", 0.1],
    ["yaw", "yaw °", 5],
    ["pitch", "pitch °", 5],
    ["fov", "fov °", 5],
  ];
  const round = (n: number) => Math.round(n * 100) / 100;

  function setCameraField(key: keyof CameraFields, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    if (input.value === "" || input.validity.badInput) return;
    v.setFields({ [key]: +input.value });
  }

  onMount(() => {
    const close = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (cameraMenuOpen && !target?.closest("#editorCameraControl")) {
        cameraMenuOpen = false;
      }
      if (keysMenuOpen && !target?.closest("#editorKeysControl")) {
        keysMenuOpen = false;
      }
    };
    document.addEventListener("click", close);
    return () => document.removeEventListener("click", close);
  });

  const SHORTCUT_GROUPS: { title: string; items: [string, string][] }[] = [
    {
      title: "Playback & Timeline",
      items: [
        ["Space (tap)", "Play / pause"],
        ["Space (hold)", "Play & return"],
        ["Wheel / ← →", "Step by snap"],
        ["↑ ↓ / PgUp PgDn", "±1 beat / ±4 beats"],
        ["Home", "Jump to start"],
        [", / .", "Prev / next sound"],
        ["Ctrl+Wheel (3D) / [ ]", "Snap precision"],
        ["Ctrl+Wheel (bar)", "Timeline zoom"],
      ],
    },
    {
      title: "3D Camera",
      items: [
        ["Tab", "Quick preview"],
        ["RMB + Drag", "Look"],
        ["RMB + WASD", "Fly"],
        ["RMB + Space / E", "Fly up"],
        ["RMB + Ctrl / Q", "Fly down"],
        ["MMB / Alt+Drag", "Orbit (+Shift pan)"],
        ["Alt + Wheel", "Dolly zoom"],
      ],
    },
    {
      title: "Tools & Objects",
      items: [
        ["0–7", "Select, Red, Blue, Bomb, Wall, Del, Arc, Chain"],
        ["Shift (hold)", "Temp Select tool"],
        ["WASD (pairs)", "Note direction / diagonals"],
        ["F", "Dot / 45° tilt"],
        ["MMB (note)", "Swap note color"],
        ["Alt + WASD/F/Wheel", "Rotate note"],
        ["Alt + Drag (note)", "Snap & move on grid"],
        ["Ctrl + Wheel (wall)", "Wall height (+Shift top)"],
        ["Alt + Wheel (wall)", "Wall length"],
      ],
    },
    {
      title: "Selection & UI",
      items: [
        ["Ctrl + Arrows", "Move selection"],
        ["M", "Mirror selection"],
        ["Del / Backspace", "Delete selection"],
        ["Ctrl+A / Esc", "Clear selection / cancel"],
        ["Ctrl+C / Ctrl+V", "Copy / paste"],
        ["Ctrl+Z / Ctrl+Y", "Undo / redo"],
        ["Ctrl+S", "Download map"],
        ["F1–F5", "Editor modes"],
        ["T / N", "Timeline / side panel"],
      ],
    },
  ];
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
    <span class="beatReadout">
      <input
        class="settingField beatInput"
        type="text"
        inputmode="decimal"
        data-scrub-step={1 / s.snap}
        value={beatInput || beat.toFixed(2)}
        onfocus={() => (beatInput = beat.toFixed(2))}
        oninput={(e) => {
          const input = e.target as HTMLInputElement;
          if (document.activeElement === input) beatInput = input.value;
        }}
        onchange={(e) => {
          const parsed = parseBeatInput((e.target as HTMLInputElement).value);
          if (parsed !== null) s.seekBeat(parsed);
          beatInput = "";
        }}
        onkeydown={(e) => {
          if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
          else if (e.key === "Escape") {
            beatInput = "";
            (e.currentTarget as HTMLInputElement).blur();
          }
        }}
        onblur={() => (beatInput = "")}
        title="Type a beat number (e.g. 123.5) or fraction (e.g. 123 3/4, 123 + 1/2), or drag sideways"
      />
      <span
        class="beatPrecision"
        title="Optimal fraction since the last whole beat (selectable)"
      >
        ({shownFraction})
      </span>
    </span>
    · {s.bpmAt(beat).toFixed(2)} BPM
  </span>
  <label>
    Snap
    <select
      class="settingSelect"
      bind:value={s.snap}
      title="Grid snap: Ctrl+wheel or [ and ] change it"
    >
      {#each SNAPS as n (n)}
        <option value={n}>1/{n} beat</option>
      {/each}
    </select>
  </label>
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
      title="Pixels per beat (Ctrl+wheel on timeline)"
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
    <div
      id="editorCameraControl"
      class="popoverHost"
      class:open={cameraMenuOpen}
    >
      <button
        class="barButton"
        title="Camera presets & advanced settings"
        aria-label="Camera"
        onclick={(e) => {
          e.stopPropagation();
          cameraMenuOpen = !cameraMenuOpen;
          if (cameraMenuOpen) keysMenuOpen = false;
        }}
      >
        <Icon name="video" />
      </button>
      <div class="popover cameraPopover">
        <div class="popoverTitle">
          Camera
          <button
            type="button"
            class="settingButton cameraAdvToggle"
            class:on={cameraAdvanced}
            onclick={() => (cameraAdvanced = !cameraAdvanced)}
          >
            Advanced
          </button>
        </div>
        <div class="cameraPresets">
          {#each Object.entries(VIEWS) as [name, view] (name)}
            <button
              type="button"
              class="settingButton"
              onclick={() => {
                if (!v.on) v.toggle(true);
                v.view(name as ViewName);
              }}
              title={`${view.label} camera preset`}
            >
              {view.label}
            </button>
          {/each}
        </div>
        {#if cameraAdvanced}
          <div class="cameraAdvancedGrid">
            {#each CAMERA_FIELDS as [key, label, step] (key)}
              <label>
                <span>{label}</span>
                <input
                  class="settingField"
                  type="number"
                  {step}
                  value={round(v.fields[key])}
                  oninput={(e) => setCameraField(key, e)}
                  onchange={(e) => setCameraField(key, e)}
                />
              </label>
            {/each}
          </div>
        {/if}
      </div>
    </div>
    {#if chromeUi}
      <VolumeControl ui={chromeUi} />
    {/if}
    <div
      id="editorKeysControl"
      class="popoverHost"
      class:open={keysMenuOpen}
    >
      <button
        class="barButton"
        aria-label="Keyboard shortcuts"
        title="Keyboard shortcuts"
        onclick={(e) => {
          e.stopPropagation();
          keysMenuOpen = !keysMenuOpen;
          if (keysMenuOpen) cameraMenuOpen = false;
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

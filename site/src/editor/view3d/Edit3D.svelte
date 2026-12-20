<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { PreviewNotes } from "../../app/page/editor-view.ts";
  import type { EditorState } from "../state/state.svelte.ts";
  import { view3dOf, VIEWS } from "./view3d.svelte.ts";
  import type { CameraFields, ViewName } from "./camera.ts";
  import SongViewBar from "./SongViewBar.svelte";

  let { state: s }: { state: EditorState } = $props();
  const v = $derived(view3dOf(s));
  let canvas: HTMLCanvasElement;

  onMount(() => v.attach(canvas.parentElement!, canvas));

  $effect(() => {
    if (!s.editor) untrack(() => v.toggle(false));
  });
  $effect(() => {
    if (s.mode === "environment" && s.editor) untrack(() => v.toggle(true));
  });
  $effect(() => {
    void s.mode;
    untrack(() => {
      v.notes.leave();
      v.env.leave();
      v.lights.leave();
      v.hint = "";
    });
  });

  const CAMERA_FIELDS: [keyof CameraFields, string, number][] = [
    ["x", "x", 0.1],
    ["y", "y", 0.1],
    ["z", "z", 0.1],
    ["yaw", "yaw °", 5],
    ["pitch", "pitch °", 5],
    ["fov", "fov °", 5],
  ];
  const round = (n: number) => Math.round(n * 100) / 100;

  function setField(key: keyof CameraFields, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    if (input.value === "" || input.validity.badInput) return;
    v.setFields({ [key]: +input.value });
  }
</script>

<canvas class="edit3d-overlay" bind:this={canvas} hidden={!v.on}></canvas>
{#if s.editor}
  <div class="edit3d-bar">
    <button
      class="settingButton"
      class:on={v.on}
      onclick={() => v.toggle()}
      title="3D edit (Tab): an editor camera and tools in the view. Right-drag + WASD flies, middle-drag or Alt+drag orbits, Ctrl+wheel zooms, F frames the selection. Notes: place on the grid (drag for the direction, across cells for a wall's width), click or drag objects to select and move them (Alt+drag: in time), right-click deletes, the wheel steps the cursor"
    >
      3D edit <span class="kbd">Tab</span>
    </button>
    {#if v.on}
      <span class="sep"></span>
      {#each Object.entries(VIEWS) as [name, view] (name)}
        <button
          class="settingButton"
          onclick={() => v.view(name as ViewName)}
          title={`The ${view.label.toLowerCase()} view`}
        >
          {view.label}
        </button>
      {/each}
      <span class="sep"></span>
      <button
        class="settingButton"
        class:on={v.cameraOpen}
        onclick={() => (v.cameraOpen = !v.cameraOpen)}
        title="The camera's values. Right-drag looks, with WASD / QE flying (Shift: faster); middle-drag or Alt+drag orbits, Shift+middle-drag pans; Ctrl+wheel zooms; the wheel steps the cursor"
      >
        Camera
      </button>
      <button
        class="settingButton"
        onclick={() => v.frameFocus()}
        title="Frame the selection (F)"
      >
        Frame <span class="kbd">F</span>
      </button>
      <button
        class="settingButton"
        class:on={v.track}
        onclick={() => v.setTrack(!v.track)}
        title="Notes, walls, arcs and chains laid out by beat, without their jumps, the cursor's beat on the grid. Off: as the game shows them"
      >
        By beat
      </button>
      {#if v.track}
        <label title="Metres per beat">
          m/beat
          <input
            class="settingField edit3d-scale"
            type="number"
            min="0.1"
            max="20"
            step="0.5"
            value={v.trackScale}
            onchange={(e) => {
              const input = e.currentTarget as HTMLInputElement;
              if (input.value !== "" && !input.validity.badInput)
                v.setTrack(true, +input.value);
            }}
          />
        </label>
      {/if}
    {/if}
    <SongViewBar state={s} />
    <span class="sep"></span>
    <select
      class="settingSelect"
      value={s.previewNotes}
      onchange={(e) =>
        s.setPreviewNotes(
          (e.target as HTMLSelectElement).value as PreviewNotes,
        )}
      title="The notes in the view: cut as a perfect player would, flying by, or hidden"
      aria-label="Notes in the view"
    >
      <option value="cut">Notes cut</option>
      <option value="pass">Notes pass by</option>
      <option value="zen">Notes hidden</option>
    </select>
  </div>
  {#if v.on && v.cameraOpen}
    <div class="edit3d-camera">
      {#each CAMERA_FIELDS as [key, label, step] (key)}
        <label>
          {label}
          <input
            class="settingField"
            type="number"
            {step}
            value={round(v.fields[key])}
            onchange={(e) => setField(key, e)}
          />
        </label>
      {/each}
    </div>
  {/if}
  {#if v.on && v.hint}
    <div class="edit3d-hint">{v.hint}</div>
  {/if}
{/if}

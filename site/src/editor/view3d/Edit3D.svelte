<script lang="ts">
  import { untrack } from "svelte";
  import type { PreviewNotes } from "../../app/page/editor-view.ts";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Tool } from "../state/model.ts";
  import { view3dOf, type LaneMode } from "./view3d.svelte.ts";
  import OrthoBackResize from "./OrthoBackResize.svelte";
  import SongViewBar from "./SongViewBar.svelte";

  let { state: s }: { state: EditorState } = $props();
  const v = $derived(view3dOf(s));
  let canvas: HTMLCanvasElement;

  const NOTE_TOOLS: [Tool, string, string, string][] = [
    [
      "select",
      "Select",
      "0",
      "Click selects (Shift adds); hold Shift to select with any tool",
    ],
    [
      "red",
      "Red note",
      "1",
      "Click a grid cell to place a red note; drag sets its direction",
    ],
    [
      "blue",
      "Blue note",
      "2",
      "Click a grid cell to place a blue note; drag sets its direction",
    ],
    ["bomb", "Bomb", "3", "Click a grid cell to place a bomb"],
    [
      "wall",
      "Wall",
      "4",
      "Click the start cell, then the end cell; over a wall, Ctrl+wheel sets its height and Alt+wheel its length",
    ],
    ["delete", "Delete", "5", "Click an object in 3D to delete it"],
    ["arc", "Arc", "6", "Drag from a head note to a tail note or grid cell"],
    ["chain", "Chain", "7", "Drag from a head note to a later grid cell"],
  ];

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

  $effect(() => {
    const view = v;
    if (!canvas) return;
    return untrack(() => view.attach(canvas.parentElement!, canvas));
  });

  $effect(() => {
    if (!s.editor) untrack(() => v.toggle(false));
  });
  $effect(() => {
    if ((s.mode === "notes" || s.mode === "environment") && s.editor)
      untrack(() => v.toggle(true));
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
</script>

<canvas class="edit3d-overlay" bind:this={canvas} hidden={!v.on}></canvas>
{#if s.editor}
  {#if s.mode === "notes"}
    <div class="edit3d-tools">
      <div class="segmented">
        {#each NOTE_TOOLS as [tool, label, key, help] (tool)}
          {@const active = v.shiftHeld ? tool === "select" : s.tool === tool}
          <button
            class:active
            onclick={() => {
              s.tool = tool;
              s.pendingHead = null;
            }}
            title={`${label} (${key}): ${help}`}
          >
            {#if tool === "red"}<span
                class="swatch"
                style="background:var(--red)"
              ></span>{/if}
            {#if tool === "blue"}<span
                class="swatch"
                style="background:var(--blue)"
              ></span>{/if}
            {label} <span class="kbd">{key}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}
  <div class="edit3d-bar">
    <button
      class="settingButton"
      class:on={!v.on}
      onclick={() => v.toggle()}
      title="Quick preview (Tab): the normal preview, without the 3D tools"
    >
      Quick preview <span class="kbd">Tab</span>
    </button>
    {#if v.on}
      <span class="sep"></span>
      <span class="segmented" role="group" aria-label="Lane mode">
        {#each LANE_MODES as [mode, label, title] (mode)}
          <button
            class:active={v.laneMode === mode}
            onclick={() => v.setLaneMode(mode)}
            {title}
          >
            {label}
          </button>
        {/each}
      </span>
      {#if v.laneMode !== "animated"}
        <button
          class="settingButton"
          class:on={v.trackRealistic}
          onclick={() =>
            v.setLaneMode(v.laneMode, v.trackScale, !v.trackRealistic)}
          title="Automatically set m/beat so the lane speed matches the map's NJS"
        >
          Realistic
        </button>
        <label title="Metres per beat">
          m/beat
          <input
            class="settingField edit3d-scale"
            type="number"
            min="0.1"
            max="40"
            step="0.5"
            value={v.trackScale}
            onchange={(e) => {
              const input = e.currentTarget as HTMLInputElement;
              if (input.value !== "" && !input.validity.badInput)
                v.setLaneMode(v.laneMode, +input.value, false);
            }}
          />
        </label>
      {/if}
      <button
        class="settingButton"
        class:on={v.wireframeWalls}
        onclick={() => v.setWireframeWalls(!v.wireframeWalls)}
        title="Render walls as wireframe outlines with a transparent color fill"
      >
        Wireframe walls
      </button>
      <button
        class="settingButton"
        class:on={v.transparentPassedNotes}
        onclick={() => v.setTransparentPassedNotes(!v.transparentPassedNotes)}
        title="Make notes that have passed the cursor beat semi-transparent"
      >
        Transparent passed
      </button>
      <button
        class="settingButton"
        class:on={v.boxSelectActiveOnly}
        onclick={() => v.setBoxSelectActiveOnly(!v.boxSelectActiveOnly)}
        title="Box select (Ctrl+click ×2): when on, only select objects of the active tool's object group; when off, select all objects"
      >
        Box: {v.boxSelectActiveOnly ? "active group" : "all objects"}
      </button>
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
  {#if v.on && v.hint}
    <div class="edit3d-hint">{v.hint}</div>
  {/if}
  {#if v.orthoBackOn}
    <OrthoBackResize {v} />
  {/if}
{/if}

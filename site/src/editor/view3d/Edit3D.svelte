<script lang="ts">
  import { untrack } from "svelte";
  import type { PreviewNotes } from "../../app/page/editor-view.ts";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Tool } from "../state/model.ts";
  import { ROWS } from "../labels.ts";
  import { view3dOf, type LaneMode } from "./view3d.svelte.ts";
  import SongViewBar from "./SongViewBar.svelte";

  let { state: s }: { state: EditorState } = $props();
  const v = $derived(view3dOf(s));
  let canvas: HTMLCanvasElement;

  const NOTE_TOOLS: [Tool, string, string, string][] = [
    ["select", "Select", "0", "Click notes in 3D to select (or hold Shift)"],
    ["red", "Red note", "1", "Click on the 3D grid to place a red note"],
    ["blue", "Blue note", "2", "Click on the 3D grid to place a blue note"],
    ["bomb", "Bomb", "3", "Click on the 3D grid to place a bomb"],
    [
      "wall",
      "Wall",
      "4",
      "Click 1 sets start cell/beat, click 2 sets end cell/beat; Ctrl+scroll height, Alt+scroll length",
    ],
    ["delete", "Delete", "5", "Click an object in 3D to delete it"],
    ["arc", "Arc", "6", "Drag from a head note to a tail note or grid cell"],
    ["chain", "Chain", "7", "Drag from a head note to a later grid cell"],
  ];

  const WALL_SHAPES: ["full" | "crouch" | "custom", string, string][] = [
    ["full", "Full", "Full height: the player dodges sideways"],
    ["crouch", "Overhead", "Over the head: the player ducks"],
    ["custom", "Custom", "Your own row and height"],
  ];

  const LANE_MODES: [LaneMode, string, string][] = [
    ["animated", "Animated", "Show objects following the game's spawn animation"],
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
  let orthoNear = $state(false);
  let orthoResizing = $state(false);

  $effect(() => {
    const host = canvas?.parentElement;
    if (!host || !v.orthoBackOn) {
      orthoNear = false;
      return;
    }
    const onMove = (e: PointerEvent) => {
      const r = host.getBoundingClientRect();
      const boxW = r.width * v.orthoBackScale;
      const boxH = boxW / 1.333;
      const left = r.right - boxW;
      const top = r.bottom - boxH;
      const pad = 44;
      orthoNear = e.clientX >= left - pad && e.clientY >= top - pad;
    };
    const onLeave = () => {
      orthoNear = false;
    };
    host.addEventListener("pointermove", onMove);
    host.addEventListener("pointerleave", onLeave);
    return () => {
      host.removeEventListener("pointermove", onMove);
      host.removeEventListener("pointerleave", onLeave);
    };
  });

  function startOrthoResize(e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    const host = (e.currentTarget as HTMLElement).closest(".view");
    if (!host) return;
    orthoResizing = true;
    const rect = host.getBoundingClientRect();
    const onMove = (ev: PointerEvent) => {
      const wFromRight = rect.right - ev.clientX;
      const hFromBottom = rect.bottom - ev.clientY;
      const w = Math.max(wFromRight, hFromBottom * 1.333);
      v.setOrthoBackScale(w / Math.max(1, rect.width));
    };
    const onUp = () => {
      orthoResizing = false;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }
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
            {#if tool === "red"}<span class="swatch" style="background:var(--red)"
              ></span>{/if}
            {#if tool === "blue"}<span class="swatch" style="background:var(--blue)"
              ></span>{/if}
            {label} <span class="kbd">{key}</span>
          </button>
        {/each}
      </div>
      {#if s.tool === "wall" && !v.shiftHeld}
        <div class="edit3d-wall-opts">
          <span class="segmented">
            {#each WALL_SHAPES as [shape, label, help] (shape)}
              <button
                class:active={s.wallShape === shape}
                onclick={() => (s.wallShape = shape)}
                title={help}
              >
                {label}
              </button>
            {/each}
          </span>
          {#if s.wallShape === "custom"}
            <label>
              Row
              <select class="settingSelect" bind:value={s.wallY}>
                {#each ROWS as name, i (i)}
                  <option value={i}>{name}</option>
                {/each}
              </select>
            </label>
            <label>
              Height
              <input
                class="settingField edit3d-scale"
                type="number"
                min="1"
                max="5"
                step="1"
                bind:value={s.wallH}
              />
            </label>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
  <div class="edit3d-bar">
    <button
      class="settingButton"
      class:on={!v.on}
      onclick={() => v.toggle()}
      title="Quick preview (Tab): toggle between the normal preview camera and the 3D editor camera/tools"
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
    <div
      class="ortho-resize-frame"
      class:visible={orthoNear || orthoResizing}
      style:width={`${v.orthoBackScale * 100}%`}
    >
      <div
        class="ortho-resize-handle"
        role="slider"
        tabindex="-1"
        aria-label="Resize orthographic view"
        aria-valuenow={Math.round(v.orthoBackScale * 100)}
        title="Drag to resize orthographic view"
        onpointerdown={startOrthoResize}
      ></div>
    </div>
  {/if}
{/if}

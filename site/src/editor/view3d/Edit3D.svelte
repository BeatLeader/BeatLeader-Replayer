<script lang="ts">
  import { untrack } from "svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Tool } from "../state/model.ts";
  import { syncSongView } from "../sound/songview.svelte.ts";
  import { view3dOf } from "./view3d.svelte.ts";
  import OrthoBackResize from "./OrthoBackResize.svelte";

  let { state: s }: { state: EditorState } = $props();
  const v = $derived(view3dOf(s));
  let canvas: HTMLCanvasElement;

  syncSongView(() => s);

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
  {#if v.on && v.showHints && v.hint}
    <div class="edit3d-hint">{v.hint}</div>
  {/if}
  {#if v.orthoBackOn}
    <OrthoBackResize {v} />
  {/if}
{/if}

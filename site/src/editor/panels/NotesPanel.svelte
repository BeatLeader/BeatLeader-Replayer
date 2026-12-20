<script lang="ts">
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Kind, Obj, Tool } from "../state/model.ts";
  import { selKey } from "../state/model.ts";
  import Icon from "#lib/Icon.svelte";
  import Inspector from "./Inspector.svelte";
  import { DIRECTION_PAD, ROWS } from "../labels.ts";
  import SelectionTable from "./SelectionTable.svelte";
  import SoundsPanel from "../sound/SoundsPanel.svelte";

  let { state: s }: { state: EditorState } = $props();

  const TOOLS: [Tool, string, string, string][] = [
    ["red", "Red note", "1", "click a lane or a grid cell"],
    ["blue", "Blue note", "2", "click a lane or a grid cell"],
    ["bomb", "Bomb", "3", "click a lane or a grid cell"],
    [
      "wall",
      "Wall",
      "4",
      "drag in the timeline: across beats for the length, across lanes for the width",
    ],
    [
      "arc",
      "Arc",
      "5",
      "click the head note, then the tail note; in 3D, drag from one to the other (the wheel moves the cursor)",
    ],
    [
      "chain",
      "Chain",
      "6",
      "click the head note, then where it ends; in 3D, drag to a grid cell at a later beat",
    ],
    [
      "select",
      "Select",
      "7",
      "click, Shift+click adds, drag a box for several",
    ],
  ];
  const WALL_SHAPES: ["full" | "crouch" | "custom", string, string][] = [
    ["full", "Full", "Full height: the player dodges sideways"],
    ["crouch", "Overhead", "Over the head: the player ducks"],
    ["custom", "Custom", "Your own row and height"],
  ];
  const ROT = [180, 0, 90, 270, 135, 225, 45, 315];
  const ARROW =
    "0,9 8.1,-0.45 3.06,-0.45 3.06,-9 -3.06,-9 -3.06,-0.45 -8.1,-0.45";

  const cursor = $derived(s.snapBeat(s.beat));
  const at = (list: Obj[]) => list.filter((o) => Math.abs(o.b - cursor) < 1e-3);
  const notesHere = $derived(at(s.lists.note));
  const bombsHere = $derived(at(s.lists.bomb));
  const toolColor = $derived(
    s.tool === "red" ? 0 : s.tool === "blue" ? 1 : null,
  );
  const suggested = $derived(
    toolColor === null ? null : s.suggestedDirection(toolColor, cursor),
  );
  const ghosts = $derived(
    [0, 1]
      .map((c) =>
        s.lists.note
          .filter((n) => n.c === c && n.b < cursor - 1e-3 && n.b >= cursor - 4)
          .pop(),
      )
      .filter((n): n is Obj => !!n),
  );

  function cellClick(x: number, y: number, e: MouseEvent) {
    const here = [
      ...notesHere
        .filter((n) => n.x === x && n.y === y)
        .map((o) => selKey("note", o.id)),
      ...bombsHere
        .filter((n) => n.x === x && n.y === y)
        .map((o) => selKey("bomb", o.id)),
    ];
    if (e.button === 2) {
      if (!here.length) return;
      s.edit(
        "Delete",
        (ed) =>
          here.forEach((k) => {
            const [kind, id] = k.split(":");
            ed.remove(kind, +id);
          }),
        ["note", "bomb"],
      );
      return;
    }
    if (here.length && s.tool !== "wall") {
      s.selection = e.shiftKey
        ? new Set([...s.selection, ...here])
        : new Set(here);
      return;
    }
    s.placeAt(cursor, x, y);
  }

  const selectedOne = $derived.by(() => {
    if (s.selection.size !== 1) return null;
    const [kind, id] = [...s.selection][0].split(":");
    const obj = s.find(kind as Kind, +id);
    return obj ? { kind: kind as Kind, obj } : null;
  });
</script>

<h2>Tool</h2>
<div class="segmented tools wrap">
  {#each TOOLS as [tool, label, key, help] (tool)}
    <button
      class:active={s.tool === tool}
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
{#if s.tool === "wall"}
  <div class="ed-row">
    <span class="label">Shape</span>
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
  </div>
  {#if s.wallShape === "custom"}
    <div class="ed-row">
      <label for="wall-y">From row</label>
      <select class="settingSelect" id="wall-y" bind:value={s.wallY}>
        {#each ROWS as name, i (i)}
          <option value={i}>{name}</option>
        {/each}
      </select>
      <label for="wall-h" class="inline">Height</label>
      <input
        class="settingField short"
        id="wall-h"
        type="number"
        min="1"
        max="5"
        step="1"
        title="In rows: 1 to 5 (the top row is 3)"
        bind:value={s.wallH}
      />
    </div>
  {/if}
{/if}

{#snippet noteIcon(n: Obj)}
  {#if n.d >= 0 && n.d < 8}
    <polygon
      points={ARROW}
      fill={n.c === 0 ? "var(--red)" : "var(--blue)"}
      transform={`rotate(${ROT[n.d] - (n.a || 0)})`}
    />
  {:else}
    <circle r="5.4" fill={n.c === 0 ? "var(--red)" : "var(--blue)"} />
  {/if}
{/snippet}

<h2
  title="The grid is the player's view at the cursor; faded notes are each color's previous note"
>
  Direction and grid <span class="ed-hint">at beat {+cursor.toFixed(3)}</span>
</h2>
<div class="pad-grid">
  <div class="pad">
    {#each DIRECTION_PAD as [d, glyph, key] (d)}
      <button
        class="settingButton"
        class:on={s.direction === d}
        class:suggested={s.autoDirection && suggested === d}
        onclick={() => s.setDirection(d)}
        title={`${glyph} (${key})${s.autoDirection && suggested === d ? " · suggested by the swing flow" : ""}`}
      >
        {glyph}
      </button>
    {/each}
  </div>
  <div class="grid4x3" role="group" oncontextmenu={(e) => e.preventDefault()}>
    {#each [2, 1, 0] as y (y)}
      {#each [0, 1, 2, 3] as x (x)}
        {@const note = notesHere.find((n) => n.x === x && n.y === y)}
        {@const bomb = bombsHere.find((n) => n.x === x && n.y === y)}
        {@const ghost = ghosts.find((n) => n.x === x && n.y === y)}
        <button
          class="cell"
          title={`Column ${x + 1}, row ${y + 1}: click places ${s.tool}, right-click deletes`}
          onmousedown={(e) => cellClick(x, y, e)}
          style:outline={note && s.selection.has(selKey("note", note.id))
            ? "2px solid #ffe066"
            : ""}
        >
          {#if note}
            <svg viewBox="-10 -10 20 20">{@render noteIcon(note)}</svg>
          {:else if bomb}
            <svg viewBox="-10 -10 20 20">
              <circle r="7" fill="#2b2b33" stroke="#aab" />
            </svg>
          {:else if ghost}
            <svg viewBox="-10 -10 20 20" opacity="0.3">
              {@render noteIcon(ghost)}
            </svg>
          {/if}
        </button>
      {/each}
    {/each}
  </div>
</div>
<label
  title="New notes point opposite to the previous note of their color (the dashed button); a direction key then changes the note just placed. Off: a direction key sets the next note's direction. Selected notes always take the key's direction"
>
  <span class="switch">
    <input type="checkbox" bind:checked={s.autoDirection} /><span class="slider"
    ></span>
  </span> Follow the swing flow
</label>

<h2 title="Shift+←/→ moves the selection by one snap step">Selection</h2>
{#if s.selection.size === 0}
  <p class="ed-hint">Nothing selected.</p>
{:else}
  <div class="ed-row">
    <span>{s.selection.size} selected</span>
    <button
      class="settingButton iconButton"
      onclick={() => s.copySelected()}
      title="Copy (Ctrl+C)"
      aria-label="Copy"
    >
      <Icon name="copy" />
    </button>
    <button
      class="settingButton"
      onclick={() => s.paste()}
      title="Paste at the cursor (Ctrl+V)"
    >
      Paste
    </button>
    <button
      class="settingButton"
      onclick={() => s.mirrorSelected()}
      title="Mirror left ↔ right, swapping colors (M)"
    >
      Mirror
    </button>
    <button
      class="settingButton iconButton"
      onclick={() => s.removeSelected()}
      title="Delete"
      aria-label="Delete"
    >
      <Icon name="trash-can" />
    </button>
  </div>
{/if}
{#if selectedOne}
  <Inspector state={s} kind={selectedOne.kind} obj={selectedOne.obj} />
{:else if s.selection.size > 1}
  <SelectionTable state={s} />
{/if}

<SoundsPanel state={s} />

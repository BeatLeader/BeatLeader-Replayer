<script lang="ts">
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Kind } from "../state/model.ts";
  import Icon from "#lib/Icon.svelte";
  import Inspector from "./Inspector.svelte";
  import SelectionTable from "./SelectionTable.svelte";
  import SoundsPanel from "../sound/SoundsPanel.svelte";

  let { state: s }: { state: EditorState } = $props();

  const selectedOne = $derived.by(() => {
    if (s.selection.size !== 1) return null;
    const [kind, id] = [...s.selection][0].split(":");
    const obj = s.find(kind as Kind, +id);
    return obj ? { kind: kind as Kind, obj } : null;
  });
</script>

<h2>Placement</h2>
<label
  title="New notes point opposite to the previous note of their color; a direction key then changes the note just placed. Off: a direction key sets the next note's direction. Selected notes always take the key's direction"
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

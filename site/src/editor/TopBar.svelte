<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { EditorState } from "./state/state.svelte.ts";
  import type { Mode } from "./state/model.ts";
  import type { Panes } from "./panes.svelte.ts";
  import { difficultyName } from "./labels.ts";

  let { state: s, panes }: { state: EditorState; panes: Panes } = $props();
  const MODES: [Mode, string, string][] = [
    ["notes", "Notes", "F1"],
    ["lights", "Lights", "F2"],
    ["timing", "Timing", "F3"],
    ["info", "Map info", "F4"],
    ["environment", "Environment", "F5"],
  ];
  const current = $derived(s.diffs.find((d) => d.current));

  function pick(e: Event) {
    const [characteristic, difficulty] = (
      e.target as HTMLSelectElement
    ).value.split("/");
    s.selectDifficulty(characteristic, difficulty);
  }

  function home(e: MouseEvent) {
    if (e.button || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
    e.preventDefault();
    s.home();
  }
</script>

<header class="topbar">
  <a class="barButton" href="./" title="Home: the start page" onclick={home}>
    <Icon name="home" />
  </a>
  {#if s.editor}
    <button
      class="settingButton"
      onclick={() => s.leave()}
      title="Back to the map's preview, edits kept"
    >
      <Icon name="circle-play" /> Preview
    </button>
    <span class="title" title={s.title}>{s.title}</span>
    <select
      class="settingSelect"
      value={current ? `${current.characteristic}/${current.difficulty}` : ""}
      onchange={pick}
      title="Difficulty"
    >
      {#each s.choices as d (d.characteristic + d.difficulty)}
        <option value={`${d.characteristic}/${d.difficulty}`}>
          {difficultyName(d.characteristic, d.difficulty)}{d.loaded
            ? ""
            : " (downloads)"}
        </option>
      {/each}
    </select>
    <nav class="segmented" aria-label="Mode">
      {#each MODES as [mode, label, key] (mode)}
        <button
          class:active={s.mode === mode}
          aria-pressed={s.mode === mode}
          onclick={() => (s.mode = mode)}
          title={`${label} (${key})`}
        >
          {label}
        </button>
      {/each}
    </nav>
    <span class="group">
      <button
        class="barButton"
        onclick={() => s.undo()}
        disabled={!s.history.undo}
        title={`Undo${s.history.undo ? ` ${s.history.undo}` : ""} (Ctrl+Z)`}
        aria-label="Undo"
      >
        <Icon name="rotate-right" class="flip" />
      </button>
      <button
        class="barButton"
        onclick={() => s.redo()}
        disabled={!s.history.redo}
        title={`Redo${s.history.redo ? ` ${s.history.redo}` : ""} (Ctrl+Y)`}
        aria-label="Redo"
      >
        <Icon name="rotate-right" />
      </button>
    </span>
    {#if s.autosave.available}
      <button
        class="settingButton autosave"
        class:attention={s.autosave.attention}
        aria-pressed={s.autosave.on}
        onclick={() => s.autosave.click()}
        title={s.autosave.title}
      >
        <Icon name={s.autosave.on ? "circle-check" : "circle"} /> Auto-save
      </button>
    {/if}
    <button
      class="settingButton primary"
      onclick={() => s.download()}
      title="Download the map as a zip (Ctrl+S)"
    >
      <Icon name="file-export" /> Save zip
    </button>
    <button
      class="settingButton"
      onclick={() => s.close()}
      title="Close this map and open another"
    >
      <Icon name="folder-open" /> Open…
    </button>
  {:else}
    <strong>Map Editor</strong>
  {/if}
  <span class="status" title={s.status}>{s.busy ? "⏳ " : ""}{s.status}</span>
  <span class="betaTag">BETA</span>
  {#if s.editor}
    <button
      class="barButton"
      aria-pressed={panes.sideOpen}
      onclick={() => panes.toggleSide()}
      title={`${panes.sideOpen ? "Hide" : "Show"} the side panel (N)`}
      aria-label="Side panel"
    >
      <Icon name="sliders-h" />
    </button>
  {/if}
</header>

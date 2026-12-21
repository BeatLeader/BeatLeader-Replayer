<script lang="ts">
  import type { EditorState } from "./state/state.svelte.ts";

  let { state: s }: { state: EditorState } = $props();

  const PRESETS = [
    "#3aa0ff",
    "#ff4a5c",
    "#ff9f43",
    "#feca57",
    "#2ed573",
    "#1dd1a1",
    "#a55eea",
    "#ffffff",
  ];

  let nameInput = $state<HTMLInputElement | null>(null);
  let name = $state("");
  let beatText = $state("0");
  let color = $state("#3aa0ff");

  $effect(() => {
    const d = s.bookmarkDialog;
    if (!d) return;
    name = d.n;
    beatText = String(d.b);
    color = d.color;
    queueMicrotask(() => {
      nameInput?.focus();
      nameInput?.select();
    });
  });

  function close() {
    s.bookmarkDialog = null;
  }

  function submit(e?: Event) {
    e?.preventDefault();
    const d = s.bookmarkDialog;
    if (!d) return;
    const b = parseFloat(beatText);
    if (!Number.isFinite(b) || b < 0) return;
    s.saveBookmark(d.index, b, name, color);
  }
</script>

{#if s.bookmarkDialog}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="bookmarkBackdrop"
    onclick={(e) => {
      if (e.target === e.currentTarget) close();
    }}
  >
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <form
      class="bookmarkDialog"
      onsubmit={submit}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          close();
        }
      }}
    >
      <div class="bookmarkTitle">
        {s.bookmarkDialog.index === null ? "Add bookmark" : "Edit bookmark"}
      </div>
      <label class="bookmarkField">
        <span>Name</span>
        <input
          bind:this={nameInput}
          class="settingField"
          type="text"
          bind:value={name}
          placeholder="e.g. Drop, Chorus, Build-up"
        />
      </label>
      <label class="bookmarkField">
        <span>Beat</span>
        <input
          class="settingField"
          type="number"
          min="0"
          step="any"
          bind:value={beatText}
        />
      </label>
      <div class="bookmarkField">
        <span>Color</span>
        <div class="bookmarkColors">
          <input
            class="bookmarkColorInput"
            type="color"
            bind:value={color}
            aria-label="Bookmark color"
          />
          <div class="bookmarkSwatches">
            {#each PRESETS as hex (hex)}
              <button
                type="button"
                class="bookmarkSwatch"
                class:active={color.toLowerCase() === hex}
                style:background={hex}
                onclick={() => (color = hex)}
                aria-label={`Color ${hex}`}
              ></button>
            {/each}
          </div>
        </div>
      </div>
      <div class="bookmarkActions">
        {#if s.bookmarkDialog.index !== null}
          {@const idx = s.bookmarkDialog.index}
          <button
            type="button"
            class="settingButton bookmarkDanger"
            onclick={() => s.deleteBookmark(idx)}
          >
            Delete
          </button>
          <button
            type="button"
            class="settingButton"
            onclick={() => {
              const b = parseFloat(beatText);
              if (Number.isFinite(b) && b >= 0) s.seekBeat(b);
              close();
            }}
          >
            Jump
          </button>
        {/if}
        <span class="bookmarkSpacer"></span>
        <button type="button" class="settingButton" onclick={close}>
          Cancel
        </button>
        <button type="submit" class="settingButton on">
          {s.bookmarkDialog.index === null ? "Add" : "Save"}
        </button>
      </div>
    </form>
  </div>
{/if}

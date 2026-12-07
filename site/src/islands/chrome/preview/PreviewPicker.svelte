<script lang="ts">
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import {
    DIFFICULTY_COLORS,
    difficultyName,
  } from "../../../app/chrome/difficulties.ts";
  import { normalizeDifficulty } from "../../../app/load/query.ts";
  import ModeIcon from "./ModeIcon.svelte";
  import type { PreviewUi } from "./preview.svelte.ts";

  interface Props {
    preview: PreviewUi;
    icons: IconPaths;
  }

  let { preview, icons }: Props = $props();

  setIcons(() => icons);

  const columnOf = (difficulty: string): string =>
    normalizeDifficulty(difficulty) || difficulty;
</script>

<!-- One grid for every characteristic, a column per difficulty, so each difficulty sits in the same column in every row.
     No flex layout inside a <button>. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_interactive_supports_focus -->
<div
  id="previewPicker"
  class="previewPicker"
  role="dialog"
  aria-label="Difficulty"
  hidden={!preview.pickerOpen}
  style:width={preview.pickerWidth ? preview.pickerWidth + "px" : undefined}
  style:left={preview.pickerWidth ? preview.pickerLeft + "px" : undefined}
  bind:this={preview.picker}
  onkeydown={(event) => {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    preview.escape();
  }}
>
  {#if preview.sets}
    <div class="previewPickerTitle">Difficulty</div>
    {#each preview.sets as set (set.characteristic)}
      <div class="previewSet" role="group" aria-label={set.characteristic}>
        <div class="previewSetName">
          <ModeIcon file={preview.icon(set.characteristic)} /><span>
            {set.characteristic}
          </span>
        </div>
        <div
          class="previewDiffs"
          style="grid-template-columns: repeat({preview.columns
            .length}, minmax(0, 1fr))"
        >
          {#each set.difficulties as d (d.difficulty)}
            {@const on = preview.isPicked(set.characteristic, d.difficulty)}
            <button
              type="button"
              class="previewDiff"
              class:on
              style="--diff: {DIFFICULTY_COLORS[columnOf(d.difficulty)] ||
                '#888'}; grid-column: {preview.columns.indexOf(
                columnOf(d.difficulty),
              ) + 1}"
              data-mode={set.characteristic}
              data-difficulty={d.difficulty}
              aria-pressed={on}
              title={d.label
                ? `${difficultyName(d.difficulty)}: ${d.label}`
                : undefined}
              onclick={() => preview.choose(set.characteristic, d.difficulty)}
            >
              <span class="previewDiffName">
                {difficultyName(d.difficulty)}
              </span>{#if d.label}<small>{d.label}</small>{/if}
            </button>
          {/each}
        </div>
      </div>
    {/each}
  {/if}
</div>

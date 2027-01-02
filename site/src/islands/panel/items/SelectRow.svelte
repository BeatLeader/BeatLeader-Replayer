<script lang="ts">
  import type { Select } from "../panel.ts";
  import Row from "./Row.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Select;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  let select = $state<HTMLSelectElement>();
  // the one without options, the color presets: src/app/settings/colors.ts's, once the island is in
  const colors = $derived(panel.mounted ? (panel.views.colors ?? null) : null);
</script>

<!-- the one without options is the color presets': their options load when it is first used -->
{#snippet control()}
  {#if item.options.length}
    <select
      id={item.select}
      class="settingSelect"
      data-step-skip={item.stepSkip}
      bind:this={select}
      {@attach panel.selectValue(item.select)}
    >
      {#each panel.selectOptions(item) as [value, text]}
        <option {value} selected={value === panel.initial(item.select)}>
          {panel.optionText(item.select, value, text)}
        </option>
      {/each}
    </select>
  {:else}
    <select
      id={item.select}
      class="settingSelect"
      data-step-skip={item.stepSkip}
      bind:this={select}
      onpointerdown={() => colors?.loadPresets()}
      onfocus={() => colors?.loadPresets()}
      onkeydown={() => colors?.loadPresets()}
      onchange={(event) => colors?.usePreset(event.currentTarget.value)}
    >
      {#if colors}
        {#each colors.view.presets as [value, text, title] (value)}
          <option
            {value}
            title={title || undefined}
            selected={value === colors.view.preset}
          >
            {text}
          </option>
        {/each}
      {/if}
    </select>
  {/if}
{/snippet}

<Row {item}>
  {#if item.stepper}
    <span class="selectStepper" {@attach panel.stepperWheel(() => select)}>
      <button
        type="button"
        class="stepButton"
        data-step="-1"
        data-for={item.select}
        title={item.stepper[0]}
        aria-label={item.stepper[0]}
        onclick={() => panel.step(select, -1)}
      >
        ‹
      </button>
      {@render control()}
      <button
        type="button"
        class="stepButton"
        data-step="1"
        data-for={item.select}
        title={item.stepper[1]}
        aria-label={item.stepper[1]}
        onclick={() => panel.step(select, 1)}
      >
        ›
      </button>
    </span>
  {:else}
    {@render control()}
  {/if}
</Row>

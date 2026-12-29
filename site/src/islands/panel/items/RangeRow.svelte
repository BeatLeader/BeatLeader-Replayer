<script lang="ts">
  import type { Range } from "../panel.ts";
  import Row from "./Row.svelte";
  import TypedValue from "./TypedValue.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Range;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  // "80°" of 80
  const unit = $derived(item.output.slice(String(item.value).length));
</script>

<Row {item} kind="range">
  <input
    id={item.range}
    class="settingRange"
    type="range"
    min={item.min}
    max={item.max}
    step={item.step}
    value={panel.mounted ? panel.text(item.range) : item.value}
  />
  {#if item.typed}
    <TypedValue
      id="{item.range}Typed"
      label={item.label}
      value={panel.mounted ? panel.text(item.range) : String(item.value)}
      {unit}
      min={item.min}
      max={item.max}
      step={item.step}
      enter={(value) => panel.enter(item.range, value)}
    />
  {:else}
    <output id="{item.range}Label" class="rowValue">
      {panel.rangeText(item.range, item.output)}
    </output>
  {/if}
</Row>

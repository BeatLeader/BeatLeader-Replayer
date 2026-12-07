<script lang="ts">
  import type { Range } from "../panel.ts";
  import Row from "./Row.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Range;
  }

  let { item }: Props = $props();

  const panel = usePanel();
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
  <output id="{item.range}Label" class="rowValue">
    {panel.rangeText(item.range, item.output)}
  </output>
</Row>

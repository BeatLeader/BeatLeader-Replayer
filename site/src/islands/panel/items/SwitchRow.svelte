<script lang="ts">
  import type { Switch } from "../panel.ts";
  import Row from "./Row.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Switch;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  const row = $derived(panel.row(item));
</script>

<Row {item}>
  <label class="switch">
    <input
      type="checkbox"
      id={item.switch}
      checked={panel.mounted ? !!panel.value(item.switch) : undefined}
      aria-labelledby={panel.mounted ? row.labelId : undefined}
    /><span class="slider"></span>
  </label>
</Row>

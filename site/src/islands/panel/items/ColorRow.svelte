<script lang="ts">
  import type { Color } from "../panel.ts";
  import Row from "./Row.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Color;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  // the colour is src/app/settings/colors.ts's (it writes the setting), once the island is in
  const colors = $derived(panel.mounted ? (panel.views.colors ?? null) : null);
</script>

<Row {item} kind="color">
  <input
    type="color"
    id={item.color}
    value={colors ? panel.text(item.color) : panel.initial(item.color)}
    oninput={(event) => colors?.input(item.color, event.currentTarget.value)}
  />
</Row>

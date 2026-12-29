<script lang="ts">
  import Row from "../items/Row.svelte";
  import TypedValue from "../items/TypedValue.svelte";
  import { PLACE_ROWS, placeId } from "../model.ts";
  import { usePanel } from "../context.ts";

  const panel = usePanel();
  // src/app/settings/camera.ts's, once the island is in
  const camera = $derived(panel.mounted ? (panel.views.camera ?? null) : null);
  const view = $derived(camera?.view);
</script>

{#each PLACE_ROWS as row (row.part)}
  {@const value = String(view ? view.place[row.part] : row.value)}
  <Row item={row} kind="range">
    <input
      id={placeId(row)}
      class="settingRange"
      type="range"
      min={row.min}
      max={row.max}
      step={row.step}
      {value}
      disabled={view?.active}
      oninput={(event) =>
        camera?.move(row.part, event.currentTarget.valueAsNumber)}
    />
    <TypedValue
      id="{placeId(row)}Typed"
      label={row.label}
      {value}
      unit={row.unit}
      min={row.unit === "°" ? row.min : undefined}
      max={row.unit === "°" ? row.max : undefined}
      step={row.step}
      disabled={view?.active}
      enter={(value) => camera?.move(row.part, value)}
    />
  </Row>
{/each}

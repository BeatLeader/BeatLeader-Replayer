<script lang="ts">
  import type { Special } from "../panel.ts";
  import Row from "../items/Row.svelte";
  import TypedValue from "../items/TypedValue.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Extract<Special, { special: "jumpDistance" }>;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  const [row] = $derived(panel.specialRows(item));
  // src/app/settings/note-jump.ts's, once the island is in
  const jump = $derived(panel.mounted ? (panel.views.jump ?? null) : null);
  const view = $derived(jump?.view);
</script>

<Row item={row} kind="range">
  <span class="jdSlider">
    <input
      id="jd"
      class="settingRange"
      type="range"
      min="5"
      max="50"
      step="0.2"
      value={view?.value}
      oninput={(event) => jump?.slide(event.currentTarget.valueAsNumber, false)}
      onchange={(event) => jump?.slide(event.currentTarget.valueAsNumber, true)}
    />
    <span class="jdMarks">
      <span
        id="jdTick"
        class="jdTick"
        title="The map's default jump distance (click to use it)"
        style:left={view?.defaultAt != null ? view.defaultAt + "%" : undefined}
      >
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <span id="jdPoint" class="jdPoint" onclick={() => jump?.pickDefault()}>
          {view?.defaultText ?? "0"}
        </span>
      </span>
      <span
        id="vnjsjdTick"
        class="jdTick vnjs"
        title="The jump distance with the map's speed changes."
        style:display={view?.speedAt != null ? undefined : "none"}
        style:left={view?.speedAt != null ? view.speedAt + "%" : undefined}
      >
        <span id="vnjsjdPoint" class="jdPoint">{view?.speedText ?? "0"}</span>
      </span>
    </span>
  </span>
  <TypedValue
    id="jdTyped"
    label={row.label}
    value={view?.label ?? "-"}
    unit=""
    min={5}
    max={50}
    step={0.01}
    enter={(value) => jump?.enter(value)}
  />
</Row>

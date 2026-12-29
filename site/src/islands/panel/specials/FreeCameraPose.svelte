<script lang="ts">
  import Row from "../items/Row.svelte";
  import TypedValue from "../items/TypedValue.svelte";
  import {
    displayedPoseValue,
    FREE_CAMERA_POSE_ROWS,
    type FreeCameraPoseRow,
    poseFromDisplayed,
  } from "../free-camera-pose.ts";
  import { usePanel } from "../context.ts";

  const panel = usePanel();
  const camera = $derived(panel.mounted ? (panel.views.camera ?? null) : null);
  const view = $derived(camera?.view);

  const displayed = ({ part, defaultValue }: FreeCameraPoseRow) =>
    String(view ? displayedPoseValue(part, view.freePose[part]) : defaultValue);
  const enter = ({ part }: FreeCameraPoseRow, value: number) =>
    camera?.setPose(poseFromDisplayed(part, value));
</script>

{#each FREE_CAMERA_POSE_ROWS as row (row.inputId)}
  {@const value = displayed(row)}
  {@const isAngle = row.unit === "°"}
  <Row item={row} kind="range">
    <input
      id={row.inputId}
      class="settingRange"
      type="range"
      min={row.sliderMin}
      max={row.sliderMax}
      step={row.step}
      {value}
      disabled={view?.active}
      oninput={(event) => enter(row, event.currentTarget.valueAsNumber)}
    />
    <TypedValue
      id="{row.inputId}Typed"
      label={row.label}
      {value}
      unit={row.unit}
      min={isAngle ? row.sliderMin : undefined}
      max={isAngle ? row.sliderMax : undefined}
      step={row.step}
      disabled={view?.active}
      enter={(value) => enter(row, value)}
    />
  </Row>
{/each}

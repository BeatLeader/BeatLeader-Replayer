<script lang="ts">
  import { usePanel } from "../context.ts";

  const panel = usePanel();
  // src/app/settings/camera.ts's, once the island is in
  const camera = $derived(panel.mounted ? (panel.views.camera ?? null) : null);
  const view = $derived(camera?.view);
</script>

<div class="buttonRow">
  <button
    id="cameraToLeft"
    class="settingButton"
    title="Left camera (Shift+Q)"
    onclick={() => camera?.preset("left")}
  >
    &lt; Left
  </button>
  <button
    id="cameraToCenter"
    class="settingButton"
    title="Center camera, the default (Shift+R)"
    onclick={() => camera?.preset("center")}
  >
    Center
  </button>
  <button
    id="cameraToRight"
    class="settingButton"
    title="Right camera (Shift+E)"
    onclick={() => camera?.preset("right")}
  >
    Right &gt;
  </button>
</div>
<div class="buttonRow">
  <button
    id="cameraSave"
    class="settingButton"
    title="Save the camera's position, angle and field of view."
    disabled={view?.active}
    onclick={() => camera?.save()}
  >
    Save
  </button>
  <button
    id="cameraRestore"
    class="settingButton"
    title="Go back to the saved camera."
    disabled={view ? view.active || !view.saved : undefined}
    onclick={() => camera?.restore()}
  >
    Restore
  </button>
</div>

<script lang="ts">
  import { usePanel } from "../context.ts";

  const panel = usePanel();
  // src/app/settings/camera.ts's, once the island is in
  const camera = $derived(panel.mounted ? (panel.views.camera ?? null) : null);
  const active = $derived(camera ? camera.view.active : false);
  const preview = $derived(camera ? camera.view.preview : false);
</script>

<div class="segmented" id="cameraMode">
  <button
    data-mode="free"
    class={{ active: !active }}
    onclick={() => camera?.mode(false)}
  >
    Free camera
  </button>
  <button
    data-mode="pov"
    class={{ active }}
    title={camera
      ? preview
        ? "The player's eyes: the stand-in player's head (0, 1.7 m) looking down the track (shift+f)"
        : "First person view (shift+f)"
      : undefined}
    onclick={() => camera?.mode(true)}
  >
    {preview ? "Player" : "First person"}
  </button>
</div>

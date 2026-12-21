<script lang="ts">
  import { VIEWS, type View3D } from "./view3d.svelte.ts";
  import type { CameraFields, ViewName } from "./camera.ts";

  let { v }: { v: View3D } = $props();

  const CAMERA_FIELDS: [keyof CameraFields, string, number][] = [
    ["x", "x", 0.1],
    ["y", "y", 0.1],
    ["z", "z", 0.1],
    ["yaw", "yaw °", 5],
    ["pitch", "pitch °", 5],
    ["fov", "fov °", 5],
  ];
  const round = (n: number) => Math.round(n * 100) / 100;
  let advanced = $state(false);

  function setField(key: keyof CameraFields, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    if (input.value === "" || input.validity.badInput) return;
    v.setFields({ [key]: +input.value });
  }
</script>

<div class="popoverTitle">
  Camera
  <button
    type="button"
    class="settingButton cameraAdvToggle"
    class:on={advanced}
    onclick={() => (advanced = !advanced)}
  >
    Advanced
  </button>
</div>
<div class="cameraPresets">
  {#each Object.entries(VIEWS) as [name, view] (name)}
    <button
      type="button"
      class="settingButton"
      onclick={() => {
        if (!v.on) v.toggle(true);
        v.view(name as ViewName);
      }}
      title={`${view.label} camera preset`}
    >
      {view.label}
    </button>
  {/each}
</div>
{#if advanced}
  <div class="cameraAdvancedGrid">
    {#each CAMERA_FIELDS as [key, label, step] (key)}
      <label>
        <span>{label}</span>
        <input
          class="settingField"
          type="number"
          {step}
          value={round(v.fields[key])}
          oninput={(e) => setField(key, e)}
          onchange={(e) => setField(key, e)}
        />
      </label>
    {/each}
  </div>
{/if}

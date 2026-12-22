<script lang="ts">
  import { VIEWS, type View3D } from "./view3d.svelte.ts";
  import type { CameraFields, ViewName } from "./camera.ts";

  let { v }: { v: View3D } = $props();

  const CAMERA_FIELDS: [keyof CameraFields, string][] = [
    ["x", "x"],
    ["y", "y"],
    ["z", "z"],
    ["yaw", "yaw °"],
    ["pitch", "pitch °"],
    ["fov", "fov °"],
  ];
  const round = (n: number) => Math.round(n * 100) / 100;
  let advanced = $state(false);
  let editing = $state<keyof CameraFields | null>(null);
  let draft = $state("");
  let before = 0;

  function applyDraft(key: keyof CameraFields, raw: string) {
    draft = raw;
    const trimmed = raw.trim();
    if (!trimmed || trimmed === "-" || trimmed === "." || trimmed === "-.")
      return;
    const n = Number(trimmed);
    if (Number.isFinite(n)) v.setFields({ [key]: n });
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
    {#each CAMERA_FIELDS as [key, label] (key)}
      <label>
        <span>{label}</span>
        <input
          class="settingField"
          type="text"
          inputmode="decimal"
          value={editing === key ? draft : String(round(v.fields[key]))}
          onfocus={(e) => {
            editing = key;
            before = v.fields[key];
            draft = String(round(v.fields[key]));
            (e.currentTarget as HTMLInputElement).select();
          }}
          oninput={(e) =>
            applyDraft(key, (e.currentTarget as HTMLInputElement).value)}
          onkeydown={(e) => {
            const input = e.currentTarget as HTMLInputElement;
            if (e.key === "Enter") {
              input.blur();
            } else if (e.key === "Escape") {
              v.setFields({ [key]: before });
              editing = null;
              input.blur();
            }
          }}
          onblur={() => {
            if (editing === key) editing = null;
          }}
        />
      </label>
    {/each}
  </div>
{/if}

<script lang="ts">
  import type { View3D } from "./view3d.svelte.ts";

  let { v }: { v: View3D } = $props();
</script>

<div class="popoverTitle">Selection</div>
<div class="selectionOptions">
  <div class="selectionField">
    <span class="prefsHeading">Box select</span>
    <div
      class="segmented"
      role="group"
      aria-label="Box select scope"
      title="Box select (Ctrl+click ×2): select all objects or only the active tool's object group"
    >
      <button
        type="button"
        class:active={!v.boxSelectActiveOnly}
        onclick={() => v.setBoxSelectActiveOnly(false)}
      >
        All objects
      </button>
      <button
        type="button"
        class:active={v.boxSelectActiveOnly}
        onclick={() => v.setBoxSelectActiveOnly(true)}
      >
        Active group
      </button>
    </div>
  </div>
  <button
    type="button"
    class="settingButton"
    class:on={v.preferOpaqueNotes}
    onclick={() => v.setPreferOpaqueNotes(!v.preferOpaqueNotes)}
    title="Raycast selection prioritizes non-transparent objects over passed transparent ones (does not affect box select)"
  >
    Prioritize opaque objects
  </button>
  <button
    type="button"
    class="settingButton"
    class:on={v.preferNonWalls}
    onclick={() => v.setPreferNonWalls(!v.preferNonWalls)}
    title="Raycast selection prioritizes notes, bombs, arcs, and chains over walls unless in wall mode (does not affect box select)"
  >
    Prioritize non-walls
  </button>
</div>

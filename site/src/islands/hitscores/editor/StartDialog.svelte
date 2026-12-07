<script lang="ts">
  import type { HitScoreConfigs } from "../../../app/hud/hit-score-configs.svelte.ts";
  import { startPoints } from "../../../app/hud/hsv-edit.ts";

  interface Props {
    configs: HitScoreConfigs;
  }

  // A new config: its name and what it starts from.
  let { configs }: Props = $props();

  const points = $derived.by(() => {
    const sel = configs.selected;
    return startPoints(
      sel && sel.json && sel.kind === "hsv"
        ? { name: sel.name, json: sel.json }
        : null,
    );
  });
  let picked = $state<string | null>(null);
  const pick = $derived(picked ?? points[0].id);
  let name = $state("My config");

  function create() {
    const p = points.find((x) => x.id === pick) ?? points[0];
    configs.create(name, p.json, p.name);
  }
</script>

<div class="hsvStart">
  <h4>A new config</h4>
  <div class="hsvRow">
    <span class="hsvCell">Name</span><input
      type="text"
      class="hsvText"
      maxlength="64"
      aria-label="Name"
      bind:value={name}
      onkeydown={(e) => e.key === "Enter" && create()}
    />
  </div>
  <span class="hsvCell">Start from</span>
  <div class="hsvModes">
    {#each points as p (p.id)}
      <button
        class={["hsvMode", p.id === pick && "selected"]}
        onclick={() => (picked = p.id)}
      >
        <span class="hsvModeName">{p.name}</span><span class="hsvModeDesc">
          {p.note}
        </span>
      </button>
    {/each}
  </div>
  <div class="buttonRow">
    <button class="settingButton" onclick={create}>Create</button>
    <button class="settingButton" onclick={() => (configs.creating = false)}>
      Cancel
    </button>
  </div>
</div>

<script lang="ts">
  import * as hsv from "../../../app/hud/hsv-config.ts";
  import { applyFix, explain } from "../../../app/hud/hsv-edit.ts";
  import type { EditSession } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
  }

  let { session }: Props = $props();

  const loaded = $derived(hsv.loadConfig(session.json));
  const problems = $derived(loaded.config ? explain(session.json) : []);
  // HSV's own words: its warnings, else its state
  const own = $derived(
    loaded.config
      ? loaded.warnings.length
        ? loaded.warnings
        : [hsv.stateDescription(loaded.state, loaded.config)]
      : [loaded.error || ""],
  );
</script>

{#if loaded.usable && !problems.length}
  <div class="hsvProblems ok" role="status">
    <span>✓ Ready: HitScoreVisualizer takes this config as it is.</span>
  </div>
{:else}
  <div class="hsvProblems" role="status">
    {#if !loaded.config}
      <div class="hsvProblem">
        <span>
          HitScoreVisualizer can’t read this config: {loaded.error ||
            hsv.stateDescription(loaded.state, null)}. Fix it under Advanced.
        </span>
      </div>
    {/if}
    {#each problems as problem, k}
      <div class="hsvProblem">
        <span>{problem.message}</span>{#if !session.readOnly}<button
            class="settingButton"
            onclick={() => session.replace(applyFix(session.json, k))}
          >
            {problem.label}
          </button>{/if}
      </div>
    {/each}
    {#if loaded.config && !problems.length}
      <div class="hsvProblem">
        <span>{hsv.stateDescription(loaded.state, loaded.config)}</span>
      </div>
    {/if}
    <details class="hsvRules">
      <summary>What HitScoreVisualizer says</summary>
      {#each own as words}<div>{words}</div>{/each}
    </details>
  </div>
{/if}

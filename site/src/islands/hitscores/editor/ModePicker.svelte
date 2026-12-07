<script lang="ts">
  import * as hsv from "../../../app/hud/hsv-config.ts";
  import {
    MODES,
    SAMPLE_CUTS,
    sampleDetails,
  } from "../../../app/hud/hsv-edit.ts";
  import { drawText, type PreviewAssets } from "./render2d.ts";
  import PreviewCanvas from "./PreviewCanvas.svelte";
  import {
    BG,
    DPR,
    opaque,
    scoreOpts,
    type EditSession,
  } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
  }

  let { session }: Props = $props();

  const current = $derived(
    String(session.json.displayMode || "None").toLowerCase(),
  );

  function draw(
    canvas: HTMLCanvasElement,
    assets: PreviewAssets,
    name: string,
  ) {
    const loaded = hsv.loadConfig({ ...session.json, displayMode: name });
    if (!loaded.config) return;
    const judgment = hsv.judge(loaded.config, sampleDetails(SAMPLE_CUTS[2]));
    drawText(
      canvas,
      assets,
      judgment.text,
      opaque(judgment.color),
      scoreOpts(session.italics),
      {
        maxScale: 200 * DPR,
        pad: 3 * DPR,
        background: BG,
      },
    );
  }

  function pick(name: string) {
    session.json.displayMode = name;
    session.commit();
  }
</script>

<div class="hsvSection">
  <h4>What a hit score shows</h4>
  <div class="hsvModes">
    {#each MODES as mode}
      <button
        class={["hsvMode", current === mode.name.toLowerCase() && "selected"]}
        disabled={session.readOnly}
        title={`HitScoreVisualizer: ${mode.name}`}
        onclick={() => pick(mode.name)}
      >
        <PreviewCanvas
          width={112}
          height={44}
          class="hsvModeCanvas"
          draw={(canvas, a) => draw(canvas, a, mode.name)}
        /><span class="hsvModeName">{mode.label}</span><span
          class="hsvModeDesc"
        >
          {mode.description}
        </span>
      </button>
    {/each}
  </div>
</div>

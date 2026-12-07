<script lang="ts">
  import * as hsv from "../../../app/hud/hsv-config.ts";
  import {
    SAMPLE_CUTS,
    sampleDetails,
    type CutDetails,
  } from "../../../app/hud/hsv-edit.ts";
  import { drawSprite, drawText, type PreviewAssets } from "./render2d.ts";
  import PreviewCanvas from "./PreviewCanvas.svelte";
  import {
    BG,
    DPR,
    HSV_TEXT,
    opaque,
    scoreOpts,
    type EditSession,
  } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
  }

  let { session }: Props = $props();

  type Cell = number | "head" | "link" | "bad" | "miss";
  const CELLS: [Cell, string][] = [
    ...SAMPLE_CUTS.map((s, i): [Cell, string] => [i, s.label]),
    ["head", "chain head"],
    ["link", "chain link"],
    ["bad", "bad cut"],
    ["miss", "miss"],
  ];

  const config = $derived(hsv.loadConfig(session.json).config);

  function draw(canvas: HTMLCanvasElement, a: PreviewAssets, key: Cell) {
    const fit = { maxScale: 240 * DPR, pad: 4 * DPR, background: BG };
    if (!config) {
      drawText(
        canvas,
        a,
        "?",
        [0.5, 0.5, 0.5, 1],
        scoreOpts(session.italics),
        fit,
      );
      return;
    }
    if (key === "bad" || key === "miss") {
      const display = hsv.pickDisplay(config, key, true, 0, 0);
      if (display)
        drawText(
          canvas,
          a,
          display.text || "",
          opaque(display.color),
          HSV_TEXT,
          {
            ...fit,
            maxScale: 120 * DPR,
          },
        );
      else
        drawSprite(canvas, a, key === "bad" ? "bad" : "missed", {
          background: BG,
        });
      return;
    }
    let details: CutDetails;
    if (key === "head")
      details = sampleDetails(
        { before: 70, center: 15, after: 0 },
        "chainHead",
      );
    else if (key === "link")
      details = sampleDetails({ before: 0, center: 0, after: 0 }, "chainLink");
    else {
      const sample = SAMPLE_CUTS[key];
      details = sampleDetails(
        sample,
        "normal",
        0.06 + (115 - sample.before - sample.center - sample.after) * 0.008,
      );
    }
    const judgment = hsv.judge(config, details);
    drawText(
      canvas,
      a,
      judgment.text,
      opaque(judgment.color),
      scoreOpts(session.italics),
      fit,
    );
  }
</script>

<div class="hsvStrip">
  {#each CELLS as [key, label]}
    <div class="hsvStripCell">
      <PreviewCanvas
        width={88}
        height={56}
        class="hsvStripCanvas"
        draw={(canvas, a) => draw(canvas, a, key)}
      /><span>{label}</span>
    </div>
  {/each}
</div>

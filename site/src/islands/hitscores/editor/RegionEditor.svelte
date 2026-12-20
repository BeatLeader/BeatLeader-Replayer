<script lang="ts">
  import * as hsv from "../../../app/hud/hsv-config.ts";
  import {
    formatValue,
    fromHex,
    listSpec,
    moveThreshold,
    regionNumbers,
    regions,
    removeRegion,
    sampleAt,
    splitRegion,
    timeDependencePreview,
    toHex,
    tokenSetFor,
    type HsvItem,
  } from "../../../app/hud/hsv-edit.ts";
  import { drawText, type PreviewAssets } from "./render2d.ts";
  import OpacityControl from "./OpacityControl.svelte";
  import {
    BG,
    DPR,
    css,
    fourth,
    opaque,
    scoreOpts,
    type EditSession,
  } from "./session.svelte.ts";
  import TextBuilder from "./TextBuilder.svelte";

  interface Props {
    session: EditSession;
    key: string;
    index: number;
  }

  // The selected region: where it starts, its colour and fade (the score lists), its text.
  let { session, key, index }: Props = $props();

  const spec = $derived(listSpec(key));
  const readOnly = $derived(session.readOnly);
  const list = $derived(session.json[key] as HsvItem[]);
  const item = $derived(list[index]);
  const numbers = $derived(regionNumbers(key, list, index));
  const from = $derived(
    regions(list, spec.max).find((r) => r.index === index)?.from ?? spec.min,
  );
  const at = $derived(Math.max(spec.min, Math.min(spec.max, from)));
  const above = $derived(
    index > 0 ? hsv.readColor(list[index - 1].color) : null,
  );
  const ctx = $derived(
    spec.ctx || (spec.colored ? tokenSetFor(session.json) : "plain"),
  );

  function set(next: HsvItem[]) {
    session.json[key] = next;
    session.commit();
  }

  function remove() {
    session.view.regions[key] = Math.max(0, index - 1);
    set(removeRegion(list, index));
  }

  function preview(canvas: HTMLCanvasElement, text: string, a: PreviewAssets) {
    const fit = { maxScale: 300 * DPR, pad: 6 * DPR, background: BG };
    if (spec.colored) {
      const config = hsv.loadConfig({
        ...session.json,
        [key]: list.map((region, regionIndex) =>
          regionIndex === index ? { ...region, text } : region,
        ),
      }).config;
      if (!config) return;
      const judgment = hsv.judge(config, sampleAt(at, spec.gameplay));
      drawText(
        canvas,
        a,
        judgment.text,
        opaque(judgment.color),
        scoreOpts(session.italics),
        fit,
      );
    } else {
      drawText(
        canvas,
        a,
        spec.ctx === "td" ? timeDependencePreview(text, session.json) : text,
        [1, 1, 1, 1],
        scoreOpts(session.italics),
        fit,
      );
    }
  }
</script>

<div class="hsvRegionEdit">
  <div class="hsvRow">
    <span class="hsvCell">
      {index === 0 ? "Top region: from" : "Region from"}
    </span><input
      type="number"
      class="settingField"
      step={spec.step >= 1 ? "1" : "0.01"}
      value={item.threshold}
      disabled={readOnly}
      aria-label="Where the region starts"
      onchange={(event) => {
        const threshold = Number(event.currentTarget.value);
        if (Number.isFinite(threshold))
          set(moveThreshold(list, index, threshold, spec.step));
      }}
    /><span class="hsvCell">{numbers.upper}</span>{#if !readOnly}<button
        class="settingButton"
        disabled={!numbers.canSplit}
        title="Split this region in two at its middle"
        onclick={() => set(splitRegion(list, index, numbers.middle))}
      >
        Split
      </button>{/if}{#if !readOnly && list.length > (spec.colored ? 1 : 0)}<button
        class="settingButton"
        title="Remove this region: the one below takes its values"
        onclick={remove}
      >
        Remove
      </button>{/if}
  </div>
  {#if spec.colored}
    <div class="hsvRow">
      <span class="hsvCell">Color</span><input
        type="color"
        value={toHex(hsv.readColor(item.color))}
        disabled={readOnly}
        aria-label="Color"
        oninput={(e) => {
          item.color = [...fromHex(e.currentTarget.value), fourth(item)];
          session.commit();
        }}
      /><OpacityControl {session} {item} /><label
        class="hsvFade"
        title={above
          ? "From this color at the region’s start to the color of the region above at its end"
          : "The top region has nothing above it to fade into"}
      >
        <input
          type="checkbox"
          checked={!!item.fade}
          disabled={readOnly || !above}
          onchange={(e) => {
            item.fade = e.currentTarget.checked;
            session.commit();
          }}
        />{above ? " fade into " : " fade (not the top region)"}{#if above}<span
            class="hsvSwatch"
            style={`background:${css(above)}`}
          ></span>{/if}
      </label>
    </div>
  {/if}
  {#if spec.colored && ctx === "plain"}
    <p class="hint">
      In this display mode the text shows as written: the score’s parts are
      filled in only with “Your format”.
    </p>
  {/if}
  <TextBuilder
    {session}
    selection={`${key}:${index}`}
    text={item.text ?? ""}
    {ctx}
    onchange={(text) => {
      item.text = text;
      session.commit();
    }}
    caption={spec.colored ? `Its text, at ${formatValue(key, at)}` : "Its text"}
    {preview}
  />
</div>
